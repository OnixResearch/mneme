//! Wave 16 Epistemic Engine 2.0 CLI commands:
//! - `mneme memory lineage` (Cairn #1: Read-Set Lineage & `N_eff`)
//! - `mneme memory calibration` (Cairn #2: Proper-Scoring Calibration & Trust Discounting)
//! - `mneme agent audit-warrant` (Cairn #8: Conservation of Epistemic Warrant Gate)

/// Exit code returned when `audit-warrant` refuses a candidate or downgrades
/// it under `--strict`.
const WARRANT_REJECTED_EXIT_CODE: u8 = 2;

/// CLI arguments for `mneme memory lineage`.
#[derive(clap::Args)]
pub(crate) struct LineageArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: std::path::PathBuf,
    /// Scope to evaluate within (`class:local`).
    #[arg(long)]
    scope: String,
    /// Target assertion `RecordId` hex.
    #[arg(long)]
    assertion: String,
    /// Optional JSON file of extra `ReadSetObservation` entries.
    #[arg(long)]
    read_set_json: Option<std::path::PathBuf>,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

/// CLI arguments for `mneme memory calibration`.
#[derive(clap::Args)]
pub(crate) struct CalibrationArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: std::path::PathBuf,
    /// Scope to evaluate within (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional JSON file of explicit `CalibrationOutcome` entries.
    #[arg(long)]
    outcomes_json: Option<std::path::PathBuf>,
    /// Optional assertion `RecordId` hex to compare raw vs trust-discounted opinion.
    #[arg(long)]
    assertion: Option<String>,
    /// Optional producer ID filter for the returned calibration table.
    #[arg(long)]
    producer: Option<String>,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

/// CLI arguments for `mneme agent audit-warrant`.
#[derive(clap::Args)]
pub(crate) struct AuditWarrantArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: std::path::PathBuf,
    /// Scope to evaluate within (`class:local`).
    #[arg(long)]
    scope: String,
    /// JSON file describing the `DerivedClaimCandidate` to audit.
    #[arg(long)]
    candidate_json: std::path::PathBuf,
    /// Optional JSON file listing regime-drifted `RecordId`s.
    #[arg(long)]
    drifted_json: Option<std::path::PathBuf>,
    /// Return exit code 2 on `DowngradedToProposed` as well as `Refused`.
    #[arg(long)]
    strict: bool,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(serde::Deserialize)]
struct ReadSetObservationInput {
    #[serde(alias = "producerRecord")]
    producer_record: String,
    #[serde(default, alias = "producerRevision")]
    producer_revision: Option<String>,
    #[serde(default, alias = "readSet")]
    read_set: Vec<String>,
}

#[derive(serde::Deserialize)]
struct CalibrationOutcomeInput {
    #[serde(alias = "producerId")]
    producer_id: String,
    #[serde(default, alias = "targetRecord")]
    target_record: Option<String>,
    #[serde(alias = "predictedProbPpm")]
    predicted_prob_ppm: u64,
    truth: String,
    #[serde(default)]
    source: Option<String>,
}

#[derive(serde::Deserialize)]
struct CandidateInput {
    #[serde(default, alias = "candidateId")]
    candidate_id: Option<String>,
    #[serde(alias = "claimedPosture")]
    claimed_posture: String,
    #[serde(alias = "claimedBeliefNum")]
    claimed_belief_num: serde_json::Value,
    #[serde(alias = "claimedBeliefDenom")]
    claimed_belief_denom: serde_json::Value,
    #[serde(default, alias = "readSet")]
    read_set: Vec<String>,
}

/// Execute `mneme memory lineage`.
pub(crate) fn run_lineage(args: LineageArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let assertion_id = parse_record_id(&args.assertion)?;
    let extra_observations = match args.read_set_json.as_deref() {
        Some(path) => load_read_set_observations(path)?,
        None => Vec::new(),
    };

    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;
    let assertion = view.assertion(assertion_id).map_err(memory_error)?;
    if assertion.record.scope != scope {
        return Err(crate::CliError::Message(format!(
            "assertion {} in scope {} is not in scope {}",
            assertion_id.to_hex(),
            assertion.record.scope,
            scope
        )));
    }

    let (opinion, eff) =
        mneme_memory::project_assertion_lineage_opinion(&view, &assertion, &extra_observations)
            .map_err(memory_error)?;
    let document = serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "assertion": assertion_id.to_hex(),
        "raw_count": eff.raw_count,
        "independent_roots": eff.independent_roots,
        "n_eff": eff.independent_roots,
        "n_eff_num": eff.n_eff_num.to_string(),
        "n_eff_denom": eff.n_eff_denom.to_string(),
        "collapsed_chains": eff.collapsed_chains.iter().map(collapsed_chain_json).collect::<Vec<_>>(),
        "opinion": opinion_json(&opinion),
    });
    crate::print_json(&document)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute `mneme memory calibration`.
pub(crate) fn run_calibration(
    args: CalibrationArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;

    let ledger = match args.outcomes_json.as_deref() {
        Some(path) => {
            let outcomes = load_calibration_outcomes(path)?;
            mneme_memory::CalibrationLedger::from_outcomes(&outcomes)
        }
        None => mneme_memory::CalibrationLedger::from_view(&view),
    };

    let producers = ledger
        .producers()
        .values()
        .filter(|entry| {
            args.producer
                .as_deref()
                .is_none_or(|filter| entry.producer_id == filter)
        })
        .map(producer_calibration_json)
        .collect::<Vec<_>>();

    let assertion_report = match args.assertion.as_deref() {
        Some(hex) => Some(evaluate_calibrated_assertion(&view, &scope, &ledger, hex)?),
        None => None,
    };

    let mut document = serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "producers": producers,
    });
    if let (Some(report), Some(object)) = (assertion_report, document.as_object_mut()) {
        object.insert("assertion".to_owned(), report);
    }
    crate::print_json(&document)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute `mneme agent audit-warrant`.
pub(crate) fn run_audit_warrant(
    args: AuditWarrantArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let candidate = load_candidate(&args.candidate_json)?;
    let drifted = match args.drifted_json.as_deref() {
        Some(path) => load_drifted_ids(path)?,
        None => std::collections::BTreeSet::new(),
    };

    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;

    let decision =
        mneme_memory::audit_epistemic_warrant(&view, &candidate.read_set, &candidate, &drifted);
    let (decision_label, is_admitted, violations) = match &decision {
        mneme_memory::WarrantDecision::Admitted => ("admitted", true, Vec::new()),
        mneme_memory::WarrantDecision::DowngradedToProposed { violations } => (
            "downgraded_to_proposed",
            false,
            violations.iter().map(violation_json).collect(),
        ),
        mneme_memory::WarrantDecision::Refused { violations } => (
            "refused",
            false,
            violations.iter().map(violation_json).collect(),
        ),
    };

    let document = serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "decision": decision_label,
        "admitted": is_admitted,
        "strict": args.strict,
        "claimed_posture": candidate.claimed_posture.name(),
        "read_set": candidate.read_set.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "drifted": drifted.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "violations": violations,
    });
    crate::print_json(&document)?;

    let exit_code = match decision {
        mneme_memory::WarrantDecision::Admitted => std::process::ExitCode::SUCCESS,
        mneme_memory::WarrantDecision::Refused { .. } => {
            std::process::ExitCode::from(WARRANT_REJECTED_EXIT_CODE)
        }
        mneme_memory::WarrantDecision::DowngradedToProposed { .. } => {
            if args.strict {
                std::process::ExitCode::from(WARRANT_REJECTED_EXIT_CODE)
            } else {
                std::process::ExitCode::SUCCESS
            }
        }
    };
    Ok(exit_code)
}

fn evaluate_calibrated_assertion(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    ledger: &mneme_memory::CalibrationLedger,
    assertion_hex: &str,
) -> Result<serde_json::Value, crate::CliError> {
    let assertion_id = parse_record_id(assertion_hex)?;
    let assertion = view.assertion(assertion_id).map_err(memory_error)?;
    if &assertion.record.scope != scope {
        return Err(crate::CliError::Message(format!(
            "assertion {} in scope {} is not in scope {}",
            assertion_id.to_hex(),
            assertion.record.scope,
            scope
        )));
    }
    let (raw_opinion, eff) = mneme_memory::project_assertion_lineage_opinion(view, &assertion, &[])
        .map_err(memory_error)?;
    let producer_trust = ledger.trust_opinion(&assertion.asserted_by);
    let discounted_opinion = mneme_memory::discount_opinion(producer_trust, raw_opinion);
    let graph = mneme_memory::ReadSetGraph::from_view(view);
    let calibrated_items = collect_calibrated_evidence_items(view, &assertion);
    let (calibrated_opinion, _) = mneme_memory::project_calibrated_opinion(
        &graph,
        ledger,
        &calibrated_items,
        mneme_kernel::opinion::DEFAULT_BASE_RATE,
    );

    Ok(serde_json::json!({
        "record_id": assertion_id.to_hex(),
        "producer_id": assertion.asserted_by,
        "raw_count": eff.raw_count,
        "independent_roots": eff.independent_roots,
        "producer_trust": opinion_json(&producer_trust),
        "raw_opinion": opinion_json(&raw_opinion),
        "discounted_opinion": opinion_json(&discounted_opinion),
        "calibrated_opinion": opinion_json(&calibrated_opinion),
    }))
}

fn collect_calibrated_evidence_items(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> Vec<mneme_memory::CalibratedEvidenceItem> {
    let base = &assertion.record.scope;
    let mut items = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for evidence_id in &assertion.evidence {
        if !seen.insert(*evidence_id) {
            continue;
        }
        if let Ok(evidence) = view.evidence(*evidence_id)
            && evidence.assertion == assertion.record.record_id
            && &evidence.record.scope == base
            && view.suppression_for(&evidence.record).is_none()
        {
            items.push(mneme_memory::CalibratedEvidenceItem {
                record_id: evidence.record.record_id,
                producer_id: assertion.asserted_by.clone(),
                relation: evidence.relation,
            });
        }
    }
    items
}

fn load_read_set_observations(
    path: &std::path::Path,
) -> Result<Vec<mneme_memory::ReadSetObservation>, crate::CliError> {
    let text = read_json_file(path, "--read-set-json")?;
    let inputs: Vec<ReadSetObservationInput> = serde_json::from_str(&text).map_err(|error| {
        crate::CliError::Message(format!(
            "invalid --read-set-json {}: {error}",
            path.display()
        ))
    })?;
    let mut observations = Vec::with_capacity(inputs.len());
    for entry in inputs {
        let producer_record = parse_record_id(&entry.producer_record)?;
        let producer_revision = entry
            .producer_revision
            .as_deref()
            .map(parse_revision_id)
            .transpose()?;
        let mut read_set = Vec::with_capacity(entry.read_set.len());
        for id_hex in &entry.read_set {
            read_set.push(parse_record_id(id_hex)?);
        }
        observations.push(mneme_memory::ReadSetObservation {
            producer_record,
            producer_revision,
            read_set,
        });
    }
    Ok(observations)
}

fn load_calibration_outcomes(
    path: &std::path::Path,
) -> Result<Vec<mneme_memory::CalibrationOutcome>, crate::CliError> {
    let text = read_json_file(path, "--outcomes-json")?;
    let inputs: Vec<CalibrationOutcomeInput> = serde_json::from_str(&text).map_err(|error| {
        crate::CliError::Message(format!(
            "invalid --outcomes-json {}: {error}",
            path.display()
        ))
    })?;
    let mut outcomes = Vec::with_capacity(inputs.len());
    for entry in inputs {
        let target_record = entry
            .target_record
            .as_deref()
            .map(parse_record_id)
            .transpose()?;
        let truth = parse_outcome_truth(&entry.truth)?;
        let source = parse_calibration_source(entry.source.as_deref())?;
        outcomes.push(mneme_memory::CalibrationOutcome {
            producer_id: entry.producer_id,
            target_record,
            predicted_prob_ppm: entry.predicted_prob_ppm,
            truth,
            source,
        });
    }
    Ok(outcomes)
}

fn load_candidate(
    path: &std::path::Path,
) -> Result<mneme_memory::DerivedClaimCandidate, crate::CliError> {
    let text = read_json_file(path, "--candidate-json")?;
    let input: CandidateInput = serde_json::from_str(&text).map_err(|error| {
        crate::CliError::Message(format!(
            "invalid --candidate-json {}: {error}",
            path.display()
        ))
    })?;
    let candidate_id = input
        .candidate_id
        .as_deref()
        .map(parse_record_id)
        .transpose()?;
    let claimed_posture = parse_posture(&input.claimed_posture)?;
    let claimed_belief_num = parse_u128_value(&input.claimed_belief_num, "claimed_belief_num")?;
    let claimed_belief_denom =
        parse_u128_value(&input.claimed_belief_denom, "claimed_belief_denom")?;
    let mut read_set = Vec::with_capacity(input.read_set.len());
    for id_hex in &input.read_set {
        read_set.push(parse_record_id(id_hex)?);
    }
    Ok(mneme_memory::DerivedClaimCandidate {
        candidate_id,
        claimed_posture,
        claimed_belief_num,
        claimed_belief_denom,
        read_set,
    })
}

fn load_drifted_ids(
    path: &std::path::Path,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, crate::CliError> {
    let text = read_json_file(path, "--drifted-json")?;
    let raw: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
        crate::CliError::Message(format!(
            "invalid --drifted-json {}: {error}",
            path.display()
        ))
    })?;
    let items = match raw {
        serde_json::Value::Array(items) => items,
        serde_json::Value::Object(mut map) => match map.remove("drifted") {
            Some(serde_json::Value::Array(items)) => items,
            _ => {
                return Err(crate::CliError::Message(
                    "--drifted-json must be a JSON array of RecordId hex strings or {\"drifted\": [...]}".to_owned(),
                ));
            }
        },
        _ => {
            return Err(crate::CliError::Message(
                "--drifted-json must be a JSON array of RecordId hex strings or {\"drifted\": [...]}".to_owned(),
            ));
        }
    };
    let mut ids = std::collections::BTreeSet::new();
    for item in items {
        let hex = item.as_str().ok_or_else(|| {
            crate::CliError::Message("--drifted-json entries must be hex strings".to_owned())
        })?;
        ids.insert(parse_record_id(hex)?);
    }
    Ok(ids)
}

fn read_json_file(path: &std::path::Path, flag: &str) -> Result<String, crate::CliError> {
    std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read {flag} {}: {error}", path.display()))
    })
}

fn parse_record_id(hex: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    mneme_core::RecordId::from_hex(hex)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn parse_revision_id(hex: &str) -> Result<mneme_core::RevisionId, crate::CliError> {
    mneme_core::RevisionId::from_hex(hex)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn parse_outcome_truth(text: &str) -> Result<mneme_memory::OutcomeTruth, crate::CliError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "verified" | "true" => Ok(mneme_memory::OutcomeTruth::Verified),
        "falsified" | "false" => Ok(mneme_memory::OutcomeTruth::Falsified),
        other => Err(crate::CliError::Message(format!(
            "unknown calibration outcome truth {other:?}; expected verified or falsified"
        ))),
    }
}

fn parse_calibration_source(
    text: Option<&str>,
) -> Result<mneme_memory::CalibrationSource, crate::CliError> {
    match text.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("explicit") => Ok(mneme_memory::CalibrationSource::Explicit),
        Some("oracle-verdict" | "oracle_verdict") => {
            Ok(mneme_memory::CalibrationSource::OracleVerdict)
        }
        Some("assertion-lifecycle" | "assertion_lifecycle") => {
            Ok(mneme_memory::CalibrationSource::AssertionLifecycle)
        }
        Some(other) => Err(crate::CliError::Message(format!(
            "unknown calibration source {other:?}; expected explicit, oracle-verdict, or assertion-lifecycle"
        ))),
    }
}

fn parse_posture(text: &str) -> Result<mneme_memory::EpistemicPosture, crate::CliError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "unknown" => Ok(mneme_memory::EpistemicPosture::Unknown),
        "unverified-proposal" | "unverified_proposal" | "proposed" => {
            Ok(mneme_memory::EpistemicPosture::UnverifiedProposal)
        }
        "regime-drifted" | "regime_drifted" => Ok(mneme_memory::EpistemicPosture::RegimeDrifted),
        "disputed" => Ok(mneme_memory::EpistemicPosture::Disputed),
        "accepted" => Ok(mneme_memory::EpistemicPosture::Accepted),
        other => Err(crate::CliError::Message(format!(
            "unknown epistemic posture {other:?}; expected unknown, unverified_proposal, regime_drifted, disputed, or accepted"
        ))),
    }
}

fn parse_u128_value(value: &serde_json::Value, field: &str) -> Result<u128, crate::CliError> {
    if let Some(num) = value.as_u64() {
        return Ok(u128::from(num));
    }
    if let Some(text) = value.as_str() {
        return text.trim().parse::<u128>().map_err(|error| {
            crate::CliError::Message(format!("invalid {field} {text:?}: {error}"))
        });
    }
    Err(crate::CliError::Message(format!(
        "{field} must be a non-negative integer or decimal string"
    )))
}

fn collapsed_chain_json(chain: &mneme_memory::CollapsedChain) -> serde_json::Value {
    serde_json::json!({
        "root": chain.root.to_hex(),
        "members": chain.members.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
    })
}

fn producer_calibration_json(cal: &mneme_memory::ProducerCalibration) -> serde_json::Value {
    serde_json::json!({
        "producer_id": cal.producer_id,
        "sample_count": cal.sample_count,
        "brier_num": cal.brier_num.to_string(),
        "brier_denom": cal.brier_denom.to_string(),
        "brier_scaled_ppm": cal.brier_scaled_ppm().to_string(),
        "log_loss_milli": cal.log_loss_milli,
        "false_positive_num": cal.false_positive_num,
        "false_positive_denom": cal.false_positive_denom,
        "trust_opinion": opinion_json(&cal.trust_opinion),
    })
}

fn opinion_json(opinion: &mneme_memory::Opinion) -> serde_json::Value {
    serde_json::json!({
        "b": opinion.b(),
        "d": opinion.d(),
        "u": opinion.u(),
        "a": opinion.a(),
        "conflict": opinion.conflict(),
        "expected_probability": opinion.expected_probability(),
        "b_num": opinion.b_num.to_string(),
        "d_num": opinion.d_num.to_string(),
        "u_num": opinion.u_num.to_string(),
        "denom": opinion.denom.to_string(),
    })
}

fn violation_json(violation: &mneme_memory::WarrantViolation) -> serde_json::Value {
    match violation {
        mneme_memory::WarrantViolation::PostureEscalation {
            claimed,
            max_allowed,
        } => serde_json::json!({
            "kind": "posture_escalation",
            "claimed": claimed.name(),
            "max_allowed": max_allowed.name(),
        }),
        mneme_memory::WarrantViolation::BeliefExceedsPremiseBound {
            claimed_num,
            claimed_denom,
            bound_num,
            bound_denom,
        } => serde_json::json!({
            "kind": "belief_exceeds_premise_bound",
            "claimed_num": claimed_num.to_string(),
            "claimed_denom": claimed_denom.to_string(),
            "bound_num": bound_num.to_string(),
            "bound_denom": bound_denom.to_string(),
        }),
        mneme_memory::WarrantViolation::TaintedByDisputedPremise { premise } => {
            serde_json::json!({
                "kind": "tainted_by_disputed_premise",
                "premise": premise.to_hex(),
            })
        }
        mneme_memory::WarrantViolation::TaintedByRegimeDrift { premise } => {
            serde_json::json!({
                "kind": "tainted_by_regime_drift",
                "premise": premise.to_hex(),
            })
        }
        mneme_memory::WarrantViolation::MissingReadSetGrounding => {
            serde_json::json!({ "kind": "missing_read_set_grounding" })
        }
        mneme_memory::WarrantViolation::SelfCitationLoop { record_id } => {
            serde_json::json!({
                "kind": "self_citation_loop",
                "record_id": record_id.to_hex(),
            })
        }
    }
}

fn memory_error(error: mneme_memory::EvidenceError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
