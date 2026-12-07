//! The frozen flat-curve rule and its one combined verdict over three tiers.

/// The combined gate verdict format name.
const GATE_FORMAT: &str = "mneme.first-journey-gate";

/// The combined gate verdict format version.
const GATE_VERSION: u32 = 1;

/// The flat-curve thresholds the three tiers must meet together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScalingRule {
    /// The required tiers, in order: baseline, middle, scaled.
    pub tiers: [u64; 3],
    /// `p50(scaled) <= max_p50_multiple * p50(baseline)` for every operation.
    pub max_p50_multiple: u64,
    pub save_p95_limit_ns: u64,
    pub save_p95_tiers: [u64; 2],
    /// The file system every tier must be measured on for a save tail or a
    /// p50 ratio to qualify.
    pub qualifying_filesystem: &'static str,
    /// Every timed call must start below this one-minute load, in hundredths.
    pub max_load1_centis: u64,
}

/// The #169 rule, frozen before any 100,000-note measurement.
pub const FROZEN_RULE: ScalingRule = ScalingRule {
    tiers: [1_000, 10_000, 100_000],
    max_p50_multiple: 2,
    save_p95_limit_ns: 50_000_000,
    save_p95_tiers: [10_000, 100_000],
    qualifying_filesystem: "zfs",
    max_load1_centis: 400,
};

/// Whether one check passed, failed, or met its threshold under conditions
/// that do not qualify.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Pass,
    Fail,
    /// Within the threshold, but not a qualifying result (for example a save
    /// tail measured off ZFS, a p50 ratio across hosts, or a build of unknown
    /// or dirty source). The gate does not pass on it.
    Diagnostic,
}

/// One check of the gate.
///
/// `observed` and `limit` are integers: nanoseconds for `p50_ratio` (the
/// scaled p50 against twice the baseline p50) and `save_p95`, hundredths of a
/// load for `admission` (the peak against an exclusive limit).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleOutcome {
    pub rule: String,
    pub operation: Option<String>,
    pub notes: Option<u64>,
    pub observed: Option<u64>,
    pub limit: Option<u64>,
    pub status: RuleStatus,
    pub detail: String,
}

/// The one combined verdict over all three tiers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateVerdict {
    pub format: String,
    pub version: u32,
    pub tiers: [u64; 3],
    pub outcomes: Vec<RuleOutcome>,
    /// Every check passed.
    pub passed: bool,
}

/// One tier's report as the gate received it.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum TierInput<'a> {
    Missing,
    Unreadable(&'a str),
    Report(&'a super::schema::MeasureReport),
}

fn outcome(
    rule: &str,
    operation: Option<&str>,
    notes: Option<u64>,
    status: RuleStatus,
    detail: String,
) -> RuleOutcome {
    RuleOutcome {
        rule: rule.to_owned(),
        operation: operation.map(str::to_owned),
        notes,
        observed: None,
        limit: None,
        status,
        detail,
    }
}

impl ScalingRule {
    /// Every reason `report` is not a well-formed `notes`-note tier: its
    /// format, the syntax of its identity fields, its operations and their
    /// raw calls, the target note of every call, which must be the one the
    /// driver's deterministic sequence names for `notes` notes at that
    /// position, the snapshot count of every call, which must be the unknown
    /// marker, and every summary field, which must equal the value derived
    /// from those calls.
    pub fn validate(
        &self,
        report: &super::schema::MeasureReport,
        notes: u64,
    ) -> std::result::Result<(), Vec<String>> {
        let mut problems = self.header_problems(report, notes);
        problems.extend(self.call_problems(report, notes));
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems)
        }
    }

    /// The report's format, tier, seed binding, admission load and identity
    /// syntax.
    fn header_problems(&self, report: &super::schema::MeasureReport, notes: u64) -> Vec<String> {
        let (format_name, version) = (super::schema::REPORT_FORMAT, super::schema::REPORT_VERSION);
        let is_format = report.format == format_name && report.version == version;
        let format = (!is_format).then(|| {
            format!(
                "report {} version {} is not {format_name} version {version}",
                report.format, report.version
            )
        });
        let is_tier = report.notes == notes && report.seed.note_count == notes;
        let tier = (!is_tier).then(|| {
            format!(
                "report has {} notes and binds {}; this tier needs {notes}",
                report.notes, report.seed.note_count
            )
        });
        let is_bound =
            (report.seed.sha256()).is_ok_and(|digest| digest == report.seed_binding_sha256);
        let binding =
            (!is_bound).then(|| "seed_binding_sha256 does not match the seed binding".to_owned());
        let load = (report.admission_load1_centis != self.max_load1_centis).then(|| {
            format!(
                "admission load {} differs from the frozen {}",
                report.admission_load1_centis, self.max_load1_centis
            )
        });
        let problems: Vec<String> = [format, tier, binding, load]
            .into_iter()
            .flatten()
            .chain(report.seed.problems())
            .chain(super::checks::identity_problems(&report.host))
            .collect();
        debug_assert!(
            is_format || !problems.is_empty(),
            "a wrong format is reported"
        );
        debug_assert!(
            is_bound || !problems.is_empty(),
            "a wrong binding digest is reported"
        );
        problems
    }

    /// The protocol, the five operations and every raw call, against the
    /// deterministic targets and the recorded summaries.
    fn call_problems(&self, report: &super::schema::MeasureReport, notes: u64) -> Vec<String> {
        let (targets, protocol) = match super::checks::protocol_targets(report, notes) {
            Ok(targets) => (Some(targets), None),
            Err(problem) => (None, Some(problem)),
        };
        debug_assert!(
            targets.is_some() != protocol.is_some(),
            "targets or a problem"
        );
        let calls = report
            .operations
            .iter()
            .flat_map(|operation| self.operation_problems(report, operation, targets.as_deref()));
        let was_admitted = self.is_every_call_admitted(report);
        let admitted = (report.admitted != was_admitted).then(|| {
            format!(
                "admitted is {} but the calls say {was_admitted}",
                report.admitted
            )
        });
        debug_assert!(report.admitted == was_admitted || admitted.is_some());
        protocol
            .into_iter()
            .chain(super::checks::operation_count_problems(report))
            .chain(calls)
            .chain(admitted)
            .collect()
    }

    /// Whether every call of every operation started below the admission
    /// load.
    fn is_every_call_admitted(&self, report: &super::schema::MeasureReport) -> bool {
        report
            .operations
            .iter()
            .flat_map(|operation| operation.calls.iter())
            .all(|call| super::profiler::is_admitted(call.load1_centis, self.max_load1_centis))
    }

    fn operation_problems(
        &self,
        report: &super::schema::MeasureReport,
        operation: &super::schema::OperationReport,
        targets: Option<&[String]>,
    ) -> Vec<String> {
        let name = operation.operation.as_str();
        let Some(endpoint) = super::schema::endpoint(name) else {
            return vec![format!("unknown operation {name}")];
        };
        let wrong_endpoint = (operation.endpoint != endpoint)
            .then(|| format!("{name} endpoint is {}", operation.endpoint));
        [
            wrong_endpoint,
            super::checks::call_count_problem(report, operation),
            super::checks::call_sequence_problem(report, operation, targets),
            super::checks::snapshot_problem(operation),
            self.summary_problem(operation),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Whether the operation's recorded summary contradicts its calls.
    fn summary_problem(&self, operation: &super::schema::OperationReport) -> Option<String> {
        let name = &operation.operation;
        match super::schema::summarize(&operation.calls, self.max_load1_centis) {
            Ok(summary) => {
                let recorded = super::schema::Summary {
                    p50_ns: operation.p50_ns,
                    p95_ns: operation.p95_ns,
                    median_sample: operation.median_sample,
                    admitted_calls: operation.admitted_calls,
                };
                (recorded != summary).then(|| {
                    format!(
                        "{name} summary {recorded:?} contradicts its calls, which give {summary:?}"
                    )
                })
            }
            Err(error) => Some(format!("{name}: {error}")),
        }
    }

    /// The checks one valid tier answers on its own: its save tail, where the
    /// rule sets one, its admission and its build provenance. `measure`
    /// prints these as per-tier diagnostics; only [`ScalingRule::evaluate`]
    /// decides the gate.
    pub fn tier_checks(&self, report: &super::schema::MeasureReport) -> Vec<RuleOutcome> {
        let mut outcomes = Vec::with_capacity(3);
        if self.save_p95_tiers.contains(&report.notes) {
            outcomes.push(self.save_tail(report));
        }
        outcomes.push(self.admission(report));
        outcomes.push(Self::provenance(report));
        outcomes
    }

    /// Whether the build is pinned to known, clean source: the app, and the
    /// `vendor/rats` path dependency at the revision `flake.nix` pins. A
    /// report of an unknown, dirty or unpinned source is a diagnostic: it
    /// says what ran, not which committed source it ran.
    fn provenance(report: &super::schema::MeasureReport) -> RuleOutcome {
        let build = &report.host.build;
        let gaps = super::checks::provenance_gaps(build);
        let (status, detail) = if gaps.is_empty() {
            (
                RuleStatus::Pass,
                format!(
                    "built from clean source {} with vendor/rats at the flake pin {} against \
                     engine {}",
                    build.build_source_rev, build.rats_rev, build.compiled_engine_rev
                ),
            )
        } else {
            (RuleStatus::Diagnostic, gaps.join("; "))
        };
        outcome("provenance", None, Some(report.notes), status, detail)
    }

    /// The save tail qualifies only when the timed saves' note files and
    /// commits were both served by the qualifying file system, on one mount:
    /// the vault root and its `.mneme` ledger together.
    fn save_tail(&self, report: &super::schema::MeasureReport) -> RuleOutcome {
        debug_assert!(
            self.save_p95_tiers.contains(&report.notes),
            "only save-tail tiers are checked"
        );
        let p95 = report.operation("save").map(|save| save.p95_ns);
        let host = &report.host;
        let filesystems = [
            host.filesystem.as_deref(),
            host.ledger_filesystem.as_deref(),
        ];
        let [root_on, ledger_on] =
            filesystems.map(|filesystem| filesystem.unwrap_or("an unknown file system"));
        let is_within = p95.is_some_and(|p95| p95 <= self.save_p95_limit_ns);
        let is_one_mount = host.storage_split == Some(false);
        let is_qualifying = is_one_mount && filesystems == [Some(self.qualifying_filesystem); 2];
        let (status, detail) = match (is_within, is_qualifying) {
            (false, _) => (RuleStatus::Fail, "save p95 exceeds the limit".to_owned()),
            (true, true) => (RuleStatus::Pass, "save p95 within the limit".to_owned()),
            (true, false) => (
                RuleStatus::Diagnostic,
                format!(
                    "within the limit with the vault root on {root_on}, the .mneme ledger on \
                     {ledger_on} and split storage {:?}, but only a result with both on one {} \
                     mount qualifies",
                    host.storage_split, self.qualifying_filesystem
                ),
            ),
        };
        debug_assert!(
            is_within || status == RuleStatus::Fail,
            "over the limit fails"
        );
        RuleOutcome {
            observed: p95,
            limit: Some(self.save_p95_limit_ns),
            ..outcome("save_p95", Some("save"), Some(report.notes), status, detail)
        }
    }

    fn admission(&self, report: &super::schema::MeasureReport) -> RuleOutcome {
        let calls = report
            .operations
            .iter()
            .flat_map(|operation| operation.calls.iter());
        let peak = calls.clone().try_fold(0, |peak: u64, call| {
            call.load1_centis.map(|load| peak.max(load))
        });
        let is_every_call_admitted = calls
            .clone()
            .all(|call| super::profiler::is_admitted(call.load1_centis, self.max_load1_centis));
        debug_assert_eq!(
            peak.is_none(),
            calls.clone().any(|call| call.load1_centis.is_none()),
            "the peak is unknown exactly when a reading is missing"
        );
        debug_assert!(
            !is_every_call_admitted || peak.is_some(),
            "admitted calls have loads"
        );
        let (status, detail) = if is_every_call_admitted {
            (
                RuleStatus::Pass,
                "every call started below the admission load",
            )
        } else {
            (
                RuleStatus::Fail,
                "a call started at or above the admission load, or without a load reading",
            )
        };
        RuleOutcome {
            observed: peak,
            limit: Some(self.max_load1_centis),
            ..outcome(
                "admission",
                None,
                Some(report.notes),
                status,
                detail.to_owned(),
            )
        }
    }

    fn p50_ratio(
        &self,
        operation: &str,
        baseline: Option<&super::schema::MeasureReport>,
        scaled: Option<&super::schema::MeasureReport>,
        environment: Option<&str>,
    ) -> RuleOutcome {
        let [base_notes, _, scaled_notes] = self.tiers;
        let p50 = |report: Option<&super::schema::MeasureReport>| {
            report
                .and_then(|report| report.operation(operation))
                .map(|report| report.p50_ns)
        };
        let Some((base, current)) = p50(baseline).zip(p50(scaled)) else {
            return outcome(
                "p50_ratio",
                Some(operation),
                Some(scaled_notes),
                RuleStatus::Fail,
                format!("needs valid {base_notes}- and {scaled_notes}-note reports"),
            );
        };
        let limit_ns = u128::from(base).saturating_mul(u128::from(self.max_p50_multiple));
        let is_within = u128::from(current) <= limit_ns;
        let verb = if is_within { "within" } else { "exceeds" };
        let mut detail = format!(
            "p50 {current} ns {verb} {} x the {base_notes}-note p50 of {base} ns",
            self.max_p50_multiple
        );
        let status = match (is_within, environment) {
            (false, _) => RuleStatus::Fail,
            (true, None) => RuleStatus::Pass,
            (true, Some(reason)) => {
                debug_assert!(
                    !reason.is_empty(),
                    "a shared-environment gap names its reason"
                );
                detail.push_str(&format!(
                    ", but the tiers do not share one environment: {reason}"
                ));
                RuleStatus::Diagnostic
            }
        };
        debug_assert!(
            is_within || status == RuleStatus::Fail,
            "over the limit fails"
        );
        RuleOutcome {
            observed: Some(current),
            limit: u64::try_from(limit_ns).ok(),
            ..outcome(
                "p50_ratio",
                Some(operation),
                Some(scaled_notes),
                status,
                detail,
            )
        }
    }

    /// Why the three tiers do not share one qualifying benchmark host and
    /// storage, or `None` when they do: every tier must name the same known
    /// `host_id` and the same known `storage_id`, keep its vault root and
    /// `.mneme` ledger on one mount, and be measured on
    /// [`ScalingRule::qualifying_filesystem`] under both.
    fn environment(&self, valid: &[Option<&super::schema::MeasureReport>; 3]) -> Option<String> {
        let tiers = self.tiers.iter().zip(valid);
        let reasons: Vec<String> = tiers
            .flat_map(|(notes, report)| {
                super::checks::tier_environment(*notes, *report, self.qualifying_filesystem)
            })
            .chain(super::checks::mixed(valid, "hosts", |host| {
                host.host_id.as_deref()
            }))
            .chain(super::checks::mixed(valid, "storage layouts", |host| {
                host.storage_id.as_deref()
            }))
            .collect();
        if reasons.is_empty() {
            None
        } else {
            Some(reasons.join("; "))
        }
    }

    /// The checks of a tier without a valid report, each failing.
    fn missing_tier(&self, notes: u64) -> Vec<RuleOutcome> {
        let detail = "no valid report for this tier";
        let tail = self.save_p95_tiers.contains(&notes).then(|| {
            outcome(
                "save_p95",
                Some("save"),
                Some(notes),
                RuleStatus::Fail,
                detail.to_owned(),
            )
        });
        tail.into_iter()
            .chain(
                ["admission", "provenance"].map(|rule| {
                    outcome(rule, None, Some(notes), RuleStatus::Fail, detail.to_owned())
                }),
            )
            .collect()
    }

    fn comparability(&self, valid: &[Option<&super::schema::MeasureReport>; 3]) -> RuleOutcome {
        let [Some(first), Some(second), Some(third)] = *valid else {
            return outcome(
                "comparable",
                None,
                None,
                RuleStatus::Fail,
                "comparison needs a valid report of every tier".to_owned(),
            );
        };
        let reference = super::checks::comparison_fields(first);
        debug_assert_eq!(
            [first.notes, second.notes, third.notes],
            self.tiers,
            "valid reports are of their tiers"
        );
        let mut differences = Vec::with_capacity(reference.len().saturating_mul(2));
        for other in [second, third] {
            let fields = super::checks::comparison_fields(other);
            for ((field, expected), (_, value)) in reference.iter().zip(fields) {
                if *expected != value {
                    differences.push(format!(
                        "{field}: {expected} at {} notes, {value} at {} notes",
                        first.notes, other.notes
                    ));
                }
            }
        }
        debug_assert!(
            differences.len() <= reference.len().saturating_mul(2),
            "at most one difference per field and compared tier"
        );
        if differences.is_empty() {
            outcome(
                "comparable",
                None,
                None,
                RuleStatus::Pass,
                "one build and one sampling protocol across the tiers".to_owned(),
            )
        } else {
            outcome(
                "comparable",
                None,
                None,
                RuleStatus::Fail,
                differences.join("; "),
            )
        }
    }

    /// Whether one tier's input is a valid report: the `report_valid`
    /// outcome, and the report when it is.
    fn received<'r>(
        &self,
        notes: u64,
        input: TierInput<'r>,
    ) -> (RuleOutcome, Option<&'r super::schema::MeasureReport>) {
        let (status, detail, valid) = match input {
            TierInput::Missing => (RuleStatus::Fail, "no report for this tier".to_owned(), None),
            TierInput::Unreadable(error) => (
                RuleStatus::Fail,
                format!("unreadable report: {error}"),
                None,
            ),
            TierInput::Report(report) => match self.validate(report, notes) {
                Ok(()) => (
                    RuleStatus::Pass,
                    "raw calls validated; summaries recomputed".to_owned(),
                    Some(report),
                ),
                Err(problems) => (RuleStatus::Fail, problems.join("; "), None),
            },
        };
        debug_assert!(
            valid.is_none() || status == RuleStatus::Pass,
            "only a pass is valid"
        );
        debug_assert!(
            valid.is_some() || status == RuleStatus::Fail,
            "anything else fails"
        );
        let outcome = outcome("report_valid", None, Some(notes), status, detail);
        (outcome, valid)
    }

    /// The one combined verdict over the baseline, middle and scaled tiers.
    ///
    /// Each tier must be present and valid ([`ScalingRule::validate`]); the
    /// three must share one build and one sampling protocol; every
    /// operation's p50 must stay within the multiple of the baseline at the
    /// scaled tier, with all three tiers on one identified host, on one
    /// identified storage layout and on ZFS, each with its vault root and
    /// `.mneme` ledger on one mount; the save tail must stay within its
    /// limit, on such storage, at both save-tail tiers; every call of every tier
    /// must be admitted; and every tier's build must come from known, clean
    /// source with `vendor/rats` at its flake pin. The gate passes only if
    /// every check passes.
    pub fn evaluate(&self, inputs: [TierInput<'_>; 3]) -> GateVerdict {
        let mut outcomes = Vec::with_capacity(19);
        let mut valid: [Option<&super::schema::MeasureReport>; 3] = [None; 3];
        for ((notes, input), slot) in self.tiers.iter().zip(inputs).zip(valid.iter_mut()) {
            let (received, report) = self.received(*notes, input);
            outcomes.push(received);
            *slot = report;
        }
        outcomes.push(self.comparability(&valid));
        let environment = self.environment(&valid);
        let [baseline, _, scaled] = valid;
        for operation in super::schema::OPERATIONS {
            outcomes.push(self.p50_ratio(operation, baseline, scaled, environment.as_deref()));
        }
        for (notes, report) in self.tiers.iter().zip(valid) {
            match report {
                Some(report) => outcomes.extend(self.tier_checks(report)),
                None => outcomes.extend(self.missing_tier(*notes)),
            }
        }
        let has_passed = outcomes
            .iter()
            .all(|outcome| outcome.status == RuleStatus::Pass);
        debug_assert!(
            outcomes.len()
                > super::schema::OPERATIONS
                    .len()
                    .saturating_add(self.tiers.len()),
            "every tier, the comparison and every ratio are checked"
        );
        debug_assert!(
            !has_passed || valid.iter().all(Option::is_some),
            "the gate passes only on three valid reports"
        );
        GateVerdict {
            format: GATE_FORMAT.to_owned(),
            version: GATE_VERSION,
            tiers: self.tiers,
            outcomes,
            passed: has_passed,
        }
    }
}
