//! Reproducible staged memory evaluation.
//!
//! The harness loads versioned fixture manifests, runs every registered suite,
//! and produces a report that distinguishes passed, failed, skipped, and
//! unimplemented behavior. A required suite without a runner or without fixture
//! files is unimplemented, never passing. The report is the evidence source for
//! `just acceptance`; the acceptance recipe decides whether completion is
//! required or whether a development run may proceed with honest gaps.
//!
//! The required-capability manifest also names the case identifiers each
//! required suite's fixtures must hold, so a required suite that loses a case,
//! or gains one the manifest does not declare, fails instead of passing.

#![allow(unknown_lints, module_file_count)] // intentional evaluation module layout
#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod benchmark;
pub mod branching;
pub mod capture;
pub mod cases;
pub mod comparisons;
pub mod execution;
pub mod inet;
pub mod interpretation;
pub mod reader;
pub mod receipts;
pub mod runmanifest;
pub mod standin;
pub mod suites;
pub mod summary;
pub mod work;

/// The detail of a declared case a required suite's fixture no longer holds.
const REQUIRED_CASE_MISSING: &str = "required case is missing from the fixture";

/// The detail of a fixture case the required-capabilities file does not declare.
const UNDECLARED_CASE: &str = "case is not declared in the required-capabilities file";

pub use cases::{
    Case, FixtureEntry, FixtureFile, FixtureManifest, RequiredCapabilities, RequiredCapability,
    ResolvedFixture,
};
pub use receipts::{
    ExpectedClaim, ExpectedEvidence, ExpectedLabel, HISTORY_FORMAT, HISTORY_SCHEMA_VERSION,
    HistoryEvent, HistorySpan, HistoryTime, SyntheticHistory, load_history,
};
pub use runmanifest::{
    BackendAdapterDescriptor, BackendAvailability, RUN_MANIFEST_FORMAT, RUN_SCHEMA_VERSION,
    ReaderDescriptor, RunManifest,
};
pub use summary::{
    BudgetUsage, CapabilityOutcome, CaseOutcome, FixtureFileDigest, GateResult, Latency,
    QualityMetric, REPORT_FORMAT, REPORT_VERSION, Report, Status, SuiteOutcome, Totals,
    invalidate_report, is_rfc3339,
};

/// A harness infrastructure failure. Case failures are report data, not errors.
#[derive(Debug)]
pub enum HarnessError {
    Io {
        path: std::path::PathBuf,
        message: String,
    },
    Json {
        path: std::path::PathBuf,
        message: String,
    },
    Fixture {
        path: std::path::PathBuf,
        message: String,
    },
    /// A caller-supplied argument or manifest is malformed.
    Input { subject: String, message: String },
}

impl std::fmt::Display for HarnessError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HarnessError::Io { path, message } => {
                write!(formatter, "{}: {message}", path.display())
            }
            HarnessError::Json { path, message } => {
                write!(formatter, "{}: invalid JSON: {message}", path.display())
            }
            HarnessError::Fixture { path, message } => {
                write!(formatter, "{}: invalid fixture: {message}", path.display())
            }
            HarnessError::Input { subject, message } => {
                write!(formatter, "{subject}: {message}")
            }
        }
    }
}

impl std::error::Error for HarnessError {}

/// Load the required-capability manifest.
pub fn load_required(path: &std::path::Path) -> Result<RequiredCapabilities, HarnessError> {
    let text = std::fs::read_to_string(path).map_err(|error| HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let required: RequiredCapabilities =
        serde_json::from_str(&text).map_err(|error| HarnessError::Json {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    required
        .validate()
        .map_err(|message| HarnessError::Fixture {
            path: path.to_path_buf(),
            message,
        })?;
    Ok(required)
}

/// Load the fixture manifest from a fixtures root.
pub fn load_manifest(root: &std::path::Path) -> Result<FixtureManifest, HarnessError> {
    read_manifest(root).map(|(manifest, _digest)| manifest)
}

/// Load the fixture manifest and the digest of its exact bytes.
fn read_manifest(root: &std::path::Path) -> Result<(FixtureManifest, String), HarnessError> {
    let path = root.join("manifest.json");
    let bytes = std::fs::read(&path).map_err(|error| HarnessError::Io {
        path: path.clone(),
        message: error.to_string(),
    })?;
    let manifest: FixtureManifest =
        serde_json::from_slice(&bytes).map_err(|error| HarnessError::Json {
            path: path.clone(),
            message: error.to_string(),
        })?;
    manifest
        .validate()
        .map_err(|message| HarnessError::Fixture {
            path: path.clone(),
            message,
        })?;
    Ok((manifest, digest_bytes(&bytes)))
}

/// Run every required suite and produce a report.
pub fn run(
    fixtures_root: &std::path::Path,
    required: &RequiredCapabilities,
    generated_at: Option<String>,
) -> Result<Report, HarnessError> {
    required.validate().map_err(|message| HarnessError::Input {
        subject: "required capabilities".to_owned(),
        message,
    })?;
    validate_generated_at(generated_at.as_deref())?;
    let (manifest, fixture_manifest_digest) = read_manifest(fixtures_root)?;
    let fixture_files = fixture_file_digests(fixtures_root)?;
    let required_manifest_digest = required_digest(required)?;
    let by_suite = group_fixtures(fixtures_root, &manifest);
    let suite_ids = all_suite_ids(required, &manifest);
    let suites = run_suites(fixtures_root, required, &by_suite, suite_ids)?;
    let totals = totals_for_suites(&suites);
    let (capabilities, mut reasons) = capability_outcomes(required, &suites);
    reasons.extend(unassigned_failure_reasons(required, &suites));
    let is_satisfied =
        mneme_kernel::verdict::acceptance_satisfied(&capability_kernel_statuses(&capabilities))
            && reasons.is_empty();
    let correctness_gates = capability_gates(&capabilities);
    let budgets = suite_budgets(&suites);
    let latency = suite_latency(&suites);
    let comparisons = suite_comparisons(&suites);
    let executed = suite_executed(&suites);
    Ok(Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        fixture_schema_version: cases::FIXTURE_SCHEMA_VERSION,
        fixture_manifest_digest,
        fixture_files,
        required_manifest_digest,
        source_revision: option_env!("MNEME_SOURCE_REVISION").map(str::to_owned),
        binary_version: concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION")).to_owned(),
        generated_at,
        capabilities,
        suites,
        totals,
        satisfied: is_satisfied,
        reasons,
        correctness_gates,
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
        comparisons,
        executed,
    }
    .with_metrics(Vec::new(), budgets, latency))
}

fn validate_generated_at(generated_at: Option<&str>) -> Result<(), HarnessError> {
    match generated_at {
        Some(value) if !summary::is_rfc3339(value) => Err(HarnessError::Input {
            subject: "--generated-at".to_owned(),
            message: format!("{value:?} is not an RFC 3339 timestamp"),
        }),
        _ => Ok(()),
    }
}

fn digest_bytes(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    )
}

fn required_digest(required: &RequiredCapabilities) -> Result<String, HarnessError> {
    let bytes = serde_json::to_vec(required).map_err(|error| HarnessError::Input {
        subject: "required capabilities".to_owned(),
        message: error.to_string(),
    })?;
    Ok(digest_bytes(&bytes))
}

/// Every regular file under the fixture root, so a report names exactly the
/// bytes a run could have read.
fn fixture_file_digests(
    root: &std::path::Path,
) -> Result<Vec<summary::FixtureFileDigest>, HarnessError> {
    let mut pending = vec![std::path::PathBuf::new()];
    let mut files = Vec::new();
    collect_file_digests(root, &mut pending, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

/// Walk the pending directories, recording every regular file under the root.
///
/// The worklist is bounded by the tree's own entries: the fixture root holds the
/// authored fixture files and their support files, so no count is known before
/// the walk and none is invented.
fn collect_file_digests(
    root: &std::path::Path,
    pending: &mut Vec<std::path::PathBuf>,
    files: &mut Vec<summary::FixtureFileDigest>,
) -> Result<(), HarnessError> {
    while let Some(relative) = pending.pop() {
        let directory = root.join(&relative);
        let entries =
            std::fs::read_dir(&directory).map_err(|error| io_failure(&directory, &error))?;
        for entry in entries {
            let entry = entry.map_err(|error| io_failure(&directory, &error))?;
            let path = entry.path();
            let child = relative.join(entry.file_name());
            let metadata =
                std::fs::symlink_metadata(&path).map_err(|error| io_failure(&path, &error))?;
            if metadata.is_dir() {
                pending.push(child);
            } else if metadata.is_file() {
                let bytes = std::fs::read(&path).map_err(|error| io_failure(&path, &error))?;
                files.push(summary::FixtureFileDigest {
                    path: canonical_relative_text(&child)?,
                    digest: digest_bytes(&bytes),
                });
            } else {
                return Err(HarnessError::Fixture {
                    path,
                    message: "fixture root entries must be regular files or directories".to_owned(),
                });
            }
        }
    }
    Ok(())
}

fn io_failure(path: &std::path::Path, error: &std::io::Error) -> HarnessError {
    HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

fn canonical_relative_text(path: &std::path::Path) -> Result<String, HarnessError> {
    let mut text = String::new();
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(HarnessError::Fixture {
                path: path.to_path_buf(),
                message: "fixture path must be a plain relative path".to_owned(),
            });
        };
        let Some(part) = part.to_str() else {
            return Err(HarnessError::Fixture {
                path: path.to_path_buf(),
                message: "fixture path must be UTF-8".to_owned(),
            });
        };
        if !text.is_empty() {
            text.push('/');
        }
        text.push_str(part);
    }
    if !mneme_kernel::text::is_canonical_relative_path(text.as_bytes()) {
        return Err(HarnessError::Fixture {
            path: path.to_path_buf(),
            message: "fixture path must be canonical relative".to_owned(),
        });
    }
    Ok(text)
}

fn group_fixtures(
    fixtures_root: &std::path::Path,
    manifest: &FixtureManifest,
) -> std::collections::BTreeMap<String, Vec<ResolvedFixture>> {
    let mut by_suite: std::collections::BTreeMap<String, Vec<ResolvedFixture>> =
        std::collections::BTreeMap::new();
    for entry in &manifest.fixtures {
        by_suite
            .entry(entry.suite.clone())
            .or_default()
            .push(ResolvedFixture {
                entry: entry.clone(),
                path: fixtures_root.join(&entry.path),
            });
    }
    by_suite
}

fn all_suite_ids(
    required: &RequiredCapabilities,
    manifest: &FixtureManifest,
) -> std::collections::BTreeSet<String> {
    let mut suite_ids = std::collections::BTreeSet::new();
    for capability in &required.capabilities {
        for suite in &capability.suites {
            suite_ids.insert(suite.clone());
        }
    }
    // Keep stale or optional manifest fixtures visible in the report.
    for entry in &manifest.fixtures {
        suite_ids.insert(entry.suite.clone());
    }
    suite_ids
}

fn run_suites(
    fixtures_root: &std::path::Path,
    required: &RequiredCapabilities,
    by_suite: &std::collections::BTreeMap<String, Vec<ResolvedFixture>>,
    suite_ids: std::collections::BTreeSet<String>,
) -> Result<Vec<SuiteOutcome>, HarnessError> {
    let mut suites = Vec::with_capacity(suite_ids.len());
    for suite_id in suite_ids {
        let requirement = required
            .capabilities
            .iter()
            .find(|capability| capability.suites.contains(&suite_id));
        let capability = requirement
            .map(|capability| capability.capability.clone())
            .unwrap_or_else(|| "unassigned".to_owned());
        let declared = requirement.and_then(|capability| capability.cases.get(&suite_id));
        let declared_ids = fixture_case_ids(by_suite.get(&suite_id).map(Vec::as_slice))?;
        let mut outcome = match (suites::runner_for(&suite_id), by_suite.get(&suite_id)) {
            (Some(runner), Some(entries)) => {
                if declared_ids.is_empty() {
                    // Evidence is decided before behavior: a suite whose
                    // fixtures hold no cases has no evidence to offer, so the
                    // harness reports it unimplemented instead of letting the
                    // runner's completeness check turn the empty fixture into a
                    // failure verdict about the implementation.
                    SuiteOutcome::unimplemented(
                        suite_id.clone(),
                        capability.clone(),
                        "suite has no cases",
                    )
                } else {
                    runner(fixtures_root, entries)?
                }
            }
            (Some(_), None) => SuiteOutcome::unimplemented(
                suite_id.clone(),
                capability.clone(),
                "required suite has no registered fixture files",
            ),
            (None, _) => SuiteOutcome::unimplemented(
                suite_id.clone(),
                capability.clone(),
                "no implemented runner for this required suite",
            ),
        };
        // The required file, not a runner literal, decides which capability a
        // suite evidences and which id it is recorded under.
        outcome.id = suite_id;
        outcome.capability = capability;
        reject_duplicate_case_ids(fixtures_root, &outcome)?;
        // A required suite's case set is declared, so a fixture that lost a case
        // it must hold, or gained one the required file does not name, cannot
        // pass. Suites outside the required file are not checked.
        if let Some(declared) = declared {
            outcome = enforce_declared_cases(declared, &declared_ids, outcome);
        }
        suites.push(outcome);
    }
    Ok(suites)
}

/// The case identifiers the suite's fixture files declare.
///
/// A suite the fixtures do not cover declares none, which is what makes its
/// outcome unimplemented rather than empty.
fn fixture_case_ids(
    fixtures: Option<&[ResolvedFixture]>,
) -> Result<std::collections::BTreeSet<String>, HarnessError> {
    let mut ids = std::collections::BTreeSet::new();
    let Some(fixtures) = fixtures else {
        return Ok(ids);
    };
    for fixture in fixtures {
        for case in suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            ids.insert(case.id);
        }
    }
    Ok(ids)
}

/// Refuse a required suite whose outcome does not carry its declared cases.
///
/// A declared case the fixture lost is missing evidence, and a fixture case the
/// required file does not name is unrecorded coverage; both are failed cases, so
/// the suite and its capability fail through the ordinary status aggregation.
/// The suite is rebuilt through its constructor to keep the totals consistent.
fn enforce_declared_cases(
    declared: &[String],
    fixture_ids: &std::collections::BTreeSet<String>,
    mut outcome: SuiteOutcome,
) -> SuiteOutcome {
    if outcome.cases.is_empty() {
        return outcome;
    }
    let mut missing = Vec::with_capacity(declared.len());
    for id in declared {
        match outcome.cases.iter().position(|case| &case.id == id) {
            // A runner that pins its own case set already refused a case its
            // fixture lost: keep its refusal, and name the declared-case rule in
            // front of it instead of recording the same identifier twice.
            Some(index) => {
                if fixture_ids.contains(id) {
                    continue;
                }
                let detail = missing_detail(outcome.cases[index].detail.as_deref());
                outcome.cases[index] = CaseOutcome::failed(id.clone(), detail);
            }
            // No outcome row carries the identifier, so the case is missing even
            // if the fixture still declares it.
            None => missing.push(CaseOutcome::failed(id.clone(), REQUIRED_CASE_MISSING)),
        }
    }
    for case in &mut outcome.cases {
        if !declared.contains(&case.id) {
            let detail = undeclared_detail(case.detail.as_deref());
            *case = CaseOutcome::failed(case.id.clone(), detail);
        }
    }
    outcome.cases.extend(missing);
    let SuiteOutcome {
        id,
        capability,
        detail,
        cases,
        budgets,
        latency,
        comparisons,
        executed,
        ..
    } = outcome;
    let mut suite = SuiteOutcome::from_cases(id, capability, cases)
        .with_measurements(budgets, latency)
        .with_comparisons(comparisons)
        .with_executed(executed);
    suite.detail = detail;
    suite
}

/// The detail of a declared case the fixture no longer holds.
fn missing_detail(refusal: Option<&str>) -> String {
    match refusal {
        Some(refusal) => format!("{REQUIRED_CASE_MISSING}; {refusal}"),
        None => REQUIRED_CASE_MISSING.to_owned(),
    }
}

/// The detail of a fixture case the required file does not declare.
fn undeclared_detail(detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("{UNDECLARED_CASE}; {detail}"),
        None => UNDECLARED_CASE.to_owned(),
    }
}

fn reject_duplicate_case_ids(
    fixtures_root: &std::path::Path,
    outcome: &SuiteOutcome,
) -> Result<(), HarnessError> {
    let mut seen = std::collections::BTreeSet::new();
    for case in &outcome.cases {
        if !seen.insert(case.id.as_str()) {
            return Err(HarnessError::Fixture {
                path: fixtures_root.join("manifest.json"),
                message: format!(
                    "suite {} records duplicate case id {:?}",
                    outcome.id, case.id
                ),
            });
        }
    }
    Ok(())
}

fn totals_for_suites(suites: &[SuiteOutcome]) -> Totals {
    let mut totals = Totals::default();
    for suite in suites {
        if suite.cases.is_empty() {
            // A suite that produced no cases is unimplemented work; counting
            // only cases would report it as zero.
            totals.add(suite.status);
        } else {
            for case in &suite.cases {
                totals.add(case.status);
            }
        }
    }
    totals
}

fn suite_budgets(suites: &[SuiteOutcome]) -> Vec<summary::BudgetUsage> {
    suites
        .iter()
        .flat_map(|suite| suite.budgets.iter().cloned())
        .collect()
}

fn suite_latency(suites: &[SuiteOutcome]) -> Vec<summary::Latency> {
    suites
        .iter()
        .flat_map(|suite| suite.latency.iter().cloned())
        .collect()
}

fn suite_comparisons(suites: &[SuiteOutcome]) -> Vec<comparisons::BaselineComparison> {
    suites
        .iter()
        .flat_map(|suite| suite.comparisons.iter().cloned())
        .collect()
}

fn suite_executed(suites: &[SuiteOutcome]) -> Vec<summary::ExecutedObservation> {
    suites
        .iter()
        .flat_map(|suite| suite.executed.iter().cloned())
        .collect()
}

fn capability_outcomes(
    required: &RequiredCapabilities,
    suites: &[SuiteOutcome],
) -> (Vec<CapabilityOutcome>, Vec<String>) {
    let mut reasons = Vec::with_capacity(required.capabilities.len());
    let mut capabilities = Vec::with_capacity(required.capabilities.len());
    if required.capabilities.is_empty() {
        reasons.push(
            "no required capabilities are declared: strict acceptance needs at least one capability"
                .to_owned(),
        );
    }
    for requirement in &required.capabilities {
        let (status, details) = capability_status(requirement, suites);
        if status != Status::Passed {
            reasons.push(format!(
                "{}: {} ({})",
                requirement.capability,
                status,
                if details.is_empty() {
                    "no suites declared".to_owned()
                } else {
                    details.join("; ")
                }
            ));
        }
        capabilities.push(CapabilityOutcome {
            capability: requirement.capability.clone(),
            change: requirement.change.clone(),
            status,
            suites: requirement.suites.clone(),
            detail: if details.is_empty() {
                None
            } else {
                Some(details.join("; "))
            },
        });
    }
    (capabilities, reasons)
}

fn capability_status(
    requirement: &RequiredCapability,
    suites: &[SuiteOutcome],
) -> (Status, Vec<String>) {
    let mut observed = Vec::with_capacity(requirement.suites.len());
    let mut details = Vec::with_capacity(requirement.suites.len());
    if requirement.suites.is_empty() {
        details.push("capability declares no required suites".to_owned());
    }
    for suite_id in &requirement.suites {
        match suites.iter().find(|suite| &suite.id == suite_id) {
            Some(suite) => {
                observed.push(suite.status.to_kernel());
                if suite.status != Status::Passed {
                    details.push(match &suite.detail {
                        Some(detail) => {
                            format!("suite {suite_id} is {} ({detail})", suite.status)
                        }
                        None => format!("suite {suite_id} is {}", suite.status),
                    });
                }
            }
            None => {
                observed.push(mneme_kernel::verdict::Status::Unimplemented);
                details.push(format!("suite {suite_id} has no outcome"));
            }
        }
    }
    let status = Status::from_kernel(mneme_kernel::verdict::aggregate(&observed));
    (status, details)
}

fn capability_kernel_statuses(
    capabilities: &[CapabilityOutcome],
) -> Vec<mneme_kernel::verdict::Status> {
    capabilities
        .iter()
        .map(|capability| capability.status.to_kernel())
        .collect()
}

fn unassigned_failure_reasons(
    required: &RequiredCapabilities,
    suites: &[SuiteOutcome],
) -> Vec<String> {
    suites
        .iter()
        .filter(|suite| {
            !required
                .capabilities
                .iter()
                .any(|capability| capability.suites.contains(&suite.id))
                && suite.status == Status::Failed
        })
        .map(|suite| format!("unassigned suite {} failed", suite.id))
        .collect()
}

fn capability_gates(capabilities: &[CapabilityOutcome]) -> Vec<GateResult> {
    capabilities
        .iter()
        .map(|capability| GateResult {
            name: format!("capability:{}", capability.capability),
            status: capability.status,
            detail: capability.detail.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernel_status_mapping_roundtrips_every_variant() {
        for status in [
            Status::Passed,
            Status::Failed,
            Status::Skipped,
            Status::Unimplemented,
        ] {
            assert_eq!(Status::from_kernel(status.to_kernel()), status);
        }
        assert_eq!(
            Status::from_kernel(mneme_kernel::verdict::aggregate(&[])),
            Status::Unimplemented
        );
        assert_eq!(
            Status::from_kernel(mneme_kernel::verdict::merge(
                Status::Skipped.to_kernel(),
                Status::Failed.to_kernel()
            )),
            Status::Failed
        );
    }
}
