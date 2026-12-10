//! Wave 16 Epistemic Engine 2.0 native MCP tools and automatic anti-laundering
//! write-guard enforcement.
//!
//! Exposes all eight Wave 16 epistemic operations as bounded, read-only,
//! scope-fenced, publication-fenced MCP tools reusing `mneme_memory` and
//! `mneme_datalog` directly:
//! 1. `mneme_lineage` (Read-Set DAG collapse & `N_eff`)
//! 2. `mneme_calibration` (Producer Brier/log-loss & trust discounting)
//! 3. `mneme_regime_status` (Typed validity envelopes & `O(Delta)` drift)
//! 4. `mneme_check_bounds` (Quantitative `MetricBound` attack synthesis)
//! 5. `mneme_plan_experiments` (Epistemic Debt & exact rational VOI ranking)
//! 6. `mneme_causal_audit` (Pearl Rung 2-3 backdoor/d-separation identifiability)
//! 7. `mneme_decompose_disagreement` (Executable Aumann disagreement decomposition)
//! 8. `mneme_audit_warrant` (Conservation of Epistemic Warrant anti-laundering audit)
//!
//! Also provides [`audit_record_write`] so `mneme_record` automatically runs
//! Conservation of Epistemic Warrant against the pinned workspace view and live
//! validity-envelope drift whenever `read_set` and/or `claimed_posture` is supplied.

use std::collections::{BTreeMap, BTreeSet};

pub(super) const TOOL_LINEAGE: &str = "mneme_lineage";
pub(super) const TOOL_CALIBRATION: &str = "mneme_calibration";
pub(super) const TOOL_REGIME_STATUS: &str = "mneme_regime_status";
pub(super) const TOOL_CHECK_BOUNDS: &str = "mneme_check_bounds";
pub(super) const TOOL_PLAN_EXPERIMENTS: &str = "mneme_plan_experiments";
pub(super) const TOOL_CAUSAL_AUDIT: &str = "mneme_causal_audit";
pub(super) const TOOL_DECOMPOSE_DISAGREEMENT: &str = "mneme_decompose_disagreement";
pub(super) const TOOL_AUDIT_WARRANT: &str = "mneme_audit_warrant";

const FORMAT_VERSION: u64 = 1;
const MAX_WORK_UNITS: u32 = 100_000;
const OUTPUT_BYTES: super::pinned::Bounds = super::pinned::Bounds {
    default: 65_536,
    min: 1_024,
    max: 131_072,
};
const MAX_COLLECTION_ITEMS: usize = 256;
const MAX_ADJUSTED_COVARIATES: usize = 128;
const MAX_SHORT_TEXT_BYTES: u32 = 256;
const MAX_SCOPE_BYTES: u32 = 4_096;
const DEFAULT_BELIEF_NUM: u128 = 0;
const DEFAULT_BELIEF_DENOM: u128 = 1;
const REQUIRED_BASE_FIELDS: usize = 3;

const LINEAGE_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "assertion",
    "read_set_observations",
    "max_output_bytes",
];
const CALIBRATION_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "outcomes",
    "assertion",
    "producer",
    "max_output_bytes",
];
const REGIME_STATUS_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "world_state",
    "delta",
    "max_output_bytes",
];
const CHECK_BOUNDS_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "bounds",
    "observations",
    "world_state",
    "max_output_bytes",
];
const PLAN_EXPERIMENTS_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "candidates",
    "drifted",
    "max_output_bytes",
];
const CAUSAL_AUDIT_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "treatment",
    "outcome",
    "interventional",
    "adjusted",
    "graph",
    "max_output_bytes",
];
const DECOMPOSE_DISAGREEMENT_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "assertion",
    "scope_b",
    "revision_a",
    "revision_b",
    "regime_a",
    "regime_b",
    "max_output_bytes",
];
const AUDIT_WARRANT_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "candidate_id",
    "claimed_posture",
    "claimed_belief_num",
    "claimed_belief_denom",
    "read_set",
    "drifted",
    "max_output_bytes",
];

/// Optional anti-laundering warrant parameters supplied on `mneme_record`.
pub(super) struct WriteWarrantRequest {
    pub(super) read_set: Vec<mneme_core::RecordId>,
    pub(super) claimed_posture: mneme_memory::EpistemicPosture,
    pub(super) claimed_belief_num: u128,
    pub(super) claimed_belief_denom: u128,
}

/// Structured result of auditing a `mneme_record` write against the pinned view.
pub(super) struct WriteWarrantAudit {
    pub(super) decision: mneme_memory::WarrantDecision,
    pub(super) payload: serde_json::Value,
}

/// Whether `name` is one of the eight Wave 16 Epistemic Engine 2.0 MCP tools.
pub(super) fn is_tool(name: &str) -> bool {
    matches!(
        name,
        TOOL_LINEAGE
            | TOOL_CALIBRATION
            | TOOL_REGIME_STATUS
            | TOOL_CHECK_BOUNDS
            | TOOL_PLAN_EXPERIMENTS
            | TOOL_CAUSAL_AUDIT
            | TOOL_DECOMPOSE_DISAGREEMENT
            | TOOL_AUDIT_WARRANT
    )
}

/// Execute one read-only, scope-fenced Wave 16 epistemic MCP tool call.
pub(super) fn call(
    server: &super::Server<'_>,
    input: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let allowed = match allowed_fields(input.name) {
        Some(fields) => fields,
        None => return Err((super::INVALID_PARAMS, "unknown epistemic tool")),
    };
    let envelope = match super::pinned::envelope(server.session, input.raw, allowed) {
        Ok(envelope) => envelope,
        Err(error) => return super::structured_tool_error(error, server.diagnostics),
    };
    let max_output_bytes =
        match super::pinned::bounded(&envelope.arguments, "max_output_bytes", OUTPUT_BYTES) {
            Ok(limit) => limit,
            Err(error) => return super::structured_tool_error(error, server.diagnostics),
        };
    let outcome = dispatch(server, input.name, &envelope, max_output_bytes);
    match outcome {
        Ok(result) => Ok(result),
        Err(error) => super::structured_tool_error(error, server.diagnostics),
    }
}

fn allowed_fields(name: &str) -> Option<&'static [&'static str]> {
    match name {
        TOOL_LINEAGE => Some(LINEAGE_FIELDS),
        TOOL_CALIBRATION => Some(CALIBRATION_FIELDS),
        TOOL_REGIME_STATUS => Some(REGIME_STATUS_FIELDS),
        TOOL_CHECK_BOUNDS => Some(CHECK_BOUNDS_FIELDS),
        TOOL_PLAN_EXPERIMENTS => Some(PLAN_EXPERIMENTS_FIELDS),
        TOOL_CAUSAL_AUDIT => Some(CAUSAL_AUDIT_FIELDS),
        TOOL_DECOMPOSE_DISAGREEMENT => Some(DECOMPOSE_DISAGREEMENT_FIELDS),
        TOOL_AUDIT_WARRANT => Some(AUDIT_WARRANT_FIELDS),
        _ => None,
    }
}

fn dispatch(
    server: &super::Server<'_>,
    name: &str,
    envelope: &super::pinned::Envelope,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let mut budget = super::pinned::Budget::new(MAX_WORK_UNITS, std::sync::Arc::default());
    match name {
        TOOL_LINEAGE => run_lineage(server, envelope, &mut budget, max_output_bytes),
        TOOL_CALIBRATION => run_calibration(server, envelope, &mut budget, max_output_bytes),
        TOOL_REGIME_STATUS => run_regime_status(server, envelope, &mut budget, max_output_bytes),
        TOOL_CHECK_BOUNDS => run_check_bounds(server, envelope, &mut budget, max_output_bytes),
        TOOL_PLAN_EXPERIMENTS => {
            run_plan_experiments(server, envelope, &mut budget, max_output_bytes)
        }
        TOOL_CAUSAL_AUDIT => run_causal_audit(server, envelope, &mut budget, max_output_bytes),
        TOOL_DECOMPOSE_DISAGREEMENT => {
            run_decompose_disagreement(server, envelope, &mut budget, max_output_bytes)
        }
        TOOL_AUDIT_WARRANT => run_audit_warrant(server, envelope, &mut budget, max_output_bytes),
        _ => Err(mneme_api::ApiError::invalid("unknown epistemic tool")),
    }
}

fn release_bounded(
    snapshot: &super::pinned::Snapshot,
    server: &super::Server<'_>,
    payload: &serde_json::Value,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let text = serde_json::to_string(payload).map_err(|error| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, error.to_string())
    })?;
    let exceeds = u64::try_from(text.len())
        .ok()
        .is_none_or(|len| len > u64::from(max_output_bytes));
    if exceeds {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("response exceeds max_output_bytes ({max_output_bytes} bytes)"),
        ));
    }
    snapshot.release(server, &text)
}

// ---------------------------------------------------------------------------
// 1. mneme_lineage
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadSetObservationInput {
    #[serde(alias = "producerRecord")]
    producer_record: String,
    #[serde(default, alias = "producerRevision")]
    producer_revision: Option<String>,
    #[serde(default, alias = "readSet")]
    read_set: Vec<String>,
}

fn run_lineage(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let assertion_id = required_record_id(&envelope.arguments, "assertion")?;
    let observations =
        parse_read_set_observations(envelope.arguments.get("read_set_observations"))?;
    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;
    let assertion = snapshot
        .view
        .assertion(assertion_id)
        .map_err(mneme_api::ApiError::from_memory)?;
    let (opinion, eff) =
        mneme_memory::project_assertion_lineage_opinion(&snapshot.view, &assertion, &observations)
            .map_err(mneme_api::ApiError::from_memory)?;
    let payload = serde_json::json!({
        "format": "mneme.epistemic-lineage",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": snapshot.view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
        "assertion": assertion_id.to_hex(),
        "raw_count": eff.raw_count,
        "independent_roots": eff.independent_roots,
        "n_eff": eff.independent_roots,
        "n_eff_num": eff.n_eff_num.to_string(),
        "n_eff_denom": eff.n_eff_denom.to_string(),
        "collapsed_chains": eff.collapsed_chains.iter().map(collapsed_chain_json).collect::<Vec<_>>(),
        "opinion": opinion_json(&opinion),
    });
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

// ---------------------------------------------------------------------------
// 2. mneme_calibration
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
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

fn run_calibration(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let outcomes = parse_calibration_outcomes(envelope.arguments.get("outcomes"))?;
    let assertion_id = optional_record_id(&envelope.arguments, "assertion")?;
    let producer_filter =
        optional_bounded_text(&envelope.arguments, "producer", MAX_SHORT_TEXT_BYTES)?;
    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;

    let ledger = match outcomes {
        Some(entries) => mneme_memory::CalibrationLedger::from_outcomes(&entries),
        None => mneme_memory::CalibrationLedger::from_view(&snapshot.view),
    };
    let producers: Vec<serde_json::Value> = ledger
        .producers()
        .values()
        .filter(|entry| {
            producer_filter
                .as_deref()
                .is_none_or(|filter| entry.producer_id == filter)
        })
        .map(producer_calibration_json)
        .collect();

    let assertion_report = match assertion_id {
        Some(id) => Some(evaluate_calibrated_assertion(&snapshot.view, &ledger, id)?),
        None => None,
    };

    let mut payload = serde_json::json!({
        "format": "mneme.epistemic-calibration",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": snapshot.view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
        "producers": producers,
    });
    if let (Some(report), Some(object)) = (assertion_report, payload.as_object_mut()) {
        object.insert("assertion".to_owned(), report);
    }
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

fn evaluate_calibrated_assertion(
    view: &mneme_memory::View,
    ledger: &mneme_memory::CalibrationLedger,
    assertion_id: mneme_core::RecordId,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let assertion = view
        .assertion(assertion_id)
        .map_err(mneme_api::ApiError::from_memory)?;
    let (raw_opinion, eff) = mneme_memory::project_assertion_lineage_opinion(view, &assertion, &[])
        .map_err(mneme_api::ApiError::from_memory)?;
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
    let mut seen = BTreeSet::new();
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

// ---------------------------------------------------------------------------
// 3. mneme_regime_status
// ---------------------------------------------------------------------------

struct RegimeCounts {
    total: usize,
    current: usize,
    drifted: usize,
    unverifiable: usize,
}

fn run_regime_status(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let provided_state = parse_world_state_map(envelope.arguments.get("world_state"))?;
    let delta = parse_world_state_delta(envelope.arguments.get("delta"))?;
    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;

    let mut world_state = mneme_datalog::extract_world_state_from_view(&snapshot.view);
    world_state.extend(provided_state);

    let mut tracker = mneme_datalog::RegimeDriftTracker::with_world_state(world_state);
    for record in &snapshot.view.snapshot().records {
        if record.scope != envelope.scope || snapshot.view.suppression_for(record).is_some() {
            continue;
        }
        if let Some(env_spec) = mneme_datalog::ValidityEnvelope::from_record(record) {
            tracker.register_envelope(record.record_id, env_spec);
        }
    }

    let transitions = match delta {
        Some(delta_map) => tracker.apply_world_state_delta(&delta_map),
        None => Vec::new(),
    };
    let (records_json, counts) = summarize_regime_statuses(tracker.statuses());
    let payload = serde_json::json!({
        "format": "mneme.epistemic-regime-status",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": snapshot.view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
        "world_state": tracker.world_state(),
        "records": records_json,
        "transitions": transitions,
        "summary": {
            "total": counts.total,
            "current": counts.current,
            "drifted": counts.drifted,
            "unverifiable": counts.unverifiable,
            "last_evaluated_count": tracker.last_evaluated_count(),
        },
    });
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

fn summarize_regime_statuses(
    statuses: &BTreeMap<mneme_core::RecordId, mneme_datalog::RegimeStatus>,
) -> (Vec<serde_json::Value>, RegimeCounts) {
    let mut records = Vec::with_capacity(statuses.len());
    let mut counts = RegimeCounts {
        total: statuses.len(),
        current: 0,
        drifted: 0,
        unverifiable: 0,
    };
    for (record_id, status) in statuses {
        match status {
            mneme_datalog::RegimeStatus::Current => {
                counts.current = counts.current.saturating_add(1)
            }
            mneme_datalog::RegimeStatus::RegimeDrifted { .. } => {
                counts.drifted = counts.drifted.saturating_add(1);
            }
            mneme_datalog::RegimeStatus::Unverifiable { .. } => {
                counts.unverifiable = counts.unverifiable.saturating_add(1);
            }
        }
        records.push(serde_json::json!({
            "record_id": record_id.to_hex(),
            "status": status,
        }));
    }
    (records, counts)
}

// ---------------------------------------------------------------------------
// 4. mneme_check_bounds
// ---------------------------------------------------------------------------

fn run_check_bounds(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let extra_bounds = parse_bounded_vec::<mneme_datalog::MetricBound>(
        envelope.arguments.get("bounds"),
        "bounds",
    )?;
    let extra_obs = parse_bounded_vec::<mneme_datalog::MetricObservation>(
        envelope.arguments.get("observations"),
        "observations",
    )?;
    let extra_world_state = parse_world_state_map(envelope.arguments.get("world_state"))?;
    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;

    let (mut bounds, mut observations) =
        extract_scoped_view_bounds(&snapshot.view, &envelope.scope);
    bounds.extend(extra_bounds);
    observations.extend(extra_obs);

    let mut attacks = mneme_datalog::synthesize_quantitative_attacks(&bounds, &observations);
    let mut world_state = mneme_datalog::extract_world_state_from_view(&snapshot.view);
    world_state.extend(extra_world_state);
    let empty_sources = BTreeMap::new();
    attacks.extend(mneme_datalog::synthesize_stale_regime_attacks(
        &bounds,
        &world_state,
        &empty_sources,
    ));
    attacks.sort();
    attacks.dedup();

    let payload = serde_json::json!({
        "format": "mneme.epistemic-bounds-check",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": snapshot.view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
        "bounds_checked": bounds.len(),
        "observations_checked": observations.len(),
        "attack_count": attacks.len(),
        "attacks": attacks,
    });
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

fn extract_scoped_view_bounds(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> (
    Vec<mneme_datalog::MetricBound>,
    Vec<mneme_datalog::MetricObservation>,
) {
    let mut bounds = Vec::new();
    let mut observations = Vec::new();
    for record in &view.snapshot().records {
        if record.scope != *scope || view.suppression_for(record).is_some() {
            continue;
        }
        let record_regime = mneme_datalog::ValidityEnvelope::from_record(record);
        if let Some(text) = record
            .payload
            .get("metric-bound")
            .and_then(mneme_core::Value::as_string)
            && let Ok(mut bound) = serde_json::from_str::<mneme_datalog::MetricBound>(text)
        {
            bound.record_id = record.record_id;
            if bound.regime.is_none() {
                bound.regime.clone_from(&record_regime);
            }
            bounds.push(bound);
        }
        collect_record_observations(record, record_regime.as_ref(), &mut observations);
    }
    (bounds, observations)
}

fn collect_record_observations(
    record: &mneme_core::RecordEnvelope,
    record_regime: Option<&mneme_datalog::ValidityEnvelope>,
    out: &mut Vec<mneme_datalog::MetricObservation>,
) {
    let from_oracle = record.kind == mneme_core::RecordKind::OracleVerdict;
    if let Some(text) = record
        .payload
        .get("metric-observation")
        .and_then(mneme_core::Value::as_string)
        && let Ok(mut obs) = serde_json::from_str::<mneme_datalog::MetricObservation>(text)
    {
        obs.record_id = record.record_id;
        obs.from_oracle_verdict = obs.from_oracle_verdict || from_oracle;
        if obs.regime.is_none() {
            obs.regime = record_regime.cloned();
        }
        out.push(obs);
    }
    if let Some(text) = record
        .payload
        .get("metric-observations")
        .and_then(mneme_core::Value::as_string)
        && let Ok(list) = serde_json::from_str::<Vec<mneme_datalog::MetricObservation>>(text)
    {
        for mut obs in list {
            obs.record_id = record.record_id;
            obs.from_oracle_verdict = obs.from_oracle_verdict || from_oracle;
            if obs.regime.is_none() {
                obs.regime = record_regime.cloned();
            }
            out.push(obs);
        }
    }
}

// ---------------------------------------------------------------------------
// 5. mneme_plan_experiments
// ---------------------------------------------------------------------------

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidateExperimentInput {
    #[serde(alias = "experimentId")]
    experiment_id: String,
    #[serde(alias = "targetRecords")]
    target_records: Vec<String>,
    #[serde(alias = "oracleKind")]
    oracle_kind: String,
    #[serde(alias = "costUnits")]
    cost_units: u64,
    #[serde(alias = "expectedUncertaintyReductionMilli")]
    expected_uncertainty_reduction_milli: u64,
    #[serde(alias = "expectedConflictReductionMilli")]
    expected_conflict_reduction_milli: u64,
}

fn run_plan_experiments(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let candidates = parse_candidate_experiments(envelope.arguments.get("candidates"))?;
    let explicit_drifted = parse_record_id_set(envelope.arguments.get("drifted"), "drifted")?;
    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;

    let mut drifted = live_drifted_ids(&snapshot.view);
    drifted.extend(explicit_drifted);

    let debt_items: Vec<serde_json::Value> =
        mneme_memory::compute_epistemic_debt(&snapshot.view, &drifted)
            .into_iter()
            .filter(|item| {
                snapshot
                    .view
                    .assertion(item.record_id)
                    .is_ok_and(|assertion| assertion.record.scope == envelope.scope)
            })
            .map(|item| debt_item_json(&item))
            .collect();

    let ranked_experiments: Vec<serde_json::Value> = if candidates.is_empty() {
        Vec::new()
    } else {
        mneme_memory::plan_crucial_experiments(&snapshot.view, &drifted, &candidates)
            .iter()
            .map(ranked_experiment_json)
            .collect()
    };

    let payload = serde_json::json!({
        "format": "mneme.epistemic-plan-experiments",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": snapshot.view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
        "drifted": drifted.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "epistemic_debt": debt_items,
        "ranked_experiments": ranked_experiments,
    });
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

// ---------------------------------------------------------------------------
// 6. mneme_causal_audit
// ---------------------------------------------------------------------------

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct CausalGraphInput {
    observed: Vec<String>,
    unobserved: Vec<String>,
    causes: Vec<[String; 2]>,
    confounds: Vec<[String; 3]>,
    unobserved_confounders: Vec<[String; 2]>,
    interventions: Vec<[String; 2]>,
    adjustments: Vec<[String; 2]>,
}

fn run_causal_audit(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let treatment =
        super::pinned::bounded_text(&envelope.arguments, "treatment", MAX_SHORT_TEXT_BYTES)?;
    let outcome =
        super::pinned::bounded_text(&envelope.arguments, "outcome", MAX_SHORT_TEXT_BYTES)?;
    let is_interventional = parse_optional_bool(&envelope.arguments, "interventional")?;
    let adjusted = parse_adjusted_set(envelope.arguments.get("adjusted"))?;
    let extra_graph = parse_causal_graph_input(envelope.arguments.get("graph"))?;
    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;

    let mut graph = mneme_datalog::CausalGraph::from_view(&snapshot.view).map_err(|error| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, error.to_string())
    })?;
    if let Some(input) = extra_graph {
        apply_causal_graph_input(&mut graph, input);
    }
    let regime = if is_interventional {
        mneme_datalog::EvidenceRegime::Interventional
    } else {
        mneme_datalog::EvidenceRegime::Observational
    };
    let assessment = graph
        .assess_causal_claim(treatment, outcome, regime, &adjusted)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    let payload = causal_assessment_json(envelope, &snapshot.view, &assessment);
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

fn apply_causal_graph_input(graph: &mut mneme_datalog::CausalGraph, input: CausalGraphInput) {
    for node in input.observed {
        graph.add_observed_node(node);
    }
    for node in input.unobserved {
        graph.add_unobserved_node(node);
    }
    for [from, to] in input.causes {
        graph.add_causes(from, to);
    }
    for [confounder, first, second] in input.confounds {
        graph.add_confounds(confounder, first, second);
    }
    for [left, right] in input.unobserved_confounders {
        graph.add_unobserved_confounder(left, right);
    }
    for [source, treatment] in input.interventions {
        graph.add_intervention(source, treatment);
    }
    for [source, covariate] in input.adjustments {
        graph.add_adjustment(source, covariate);
    }
}

fn causal_assessment_json(
    envelope: &super::pinned::Envelope,
    view: &mneme_memory::View,
    assessment: &mneme_datalog::CausalAssessment,
) -> serde_json::Value {
    let regime_name = match assessment.regime {
        mneme_datalog::EvidenceRegime::Observational => "observational",
        mneme_datalog::EvidenceRegime::Interventional => "interventional",
    };
    let is_identified = matches!(
        assessment.status,
        mneme_datalog::IdentifiabilityStatus::IdentifiedInterventional
            | mneme_datalog::IdentifiabilityStatus::IdentifiedBackdoorAdjusted { .. }
    );
    let adjusted_set: Vec<&str> = assessment.adjusted_set.iter().map(String::as_str).collect();
    let (status_name, open_paths, minimal_sets, opened_colliders, descendant_violations) =
        match &assessment.status {
            mneme_datalog::IdentifiabilityStatus::IdentifiedInterventional => (
                "identified_interventional",
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ),
            mneme_datalog::IdentifiabilityStatus::IdentifiedBackdoorAdjusted { .. } => (
                "identified_backdoor_adjusted",
                Vec::new(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ),
            mneme_datalog::IdentifiabilityStatus::Confounded {
                open_backdoor_paths,
                minimal_adjustment_sets,
            } => (
                "confounded",
                render_causal_paths(open_backdoor_paths),
                render_adjustment_sets(minimal_adjustment_sets),
                Vec::new(),
                Vec::new(),
            ),
            mneme_datalog::IdentifiabilityStatus::SelectionBiased {
                opened_colliders,
                descendant_violations,
            } => (
                "selection_biased",
                Vec::new(),
                Vec::new(),
                opened_colliders.clone(),
                descendant_violations.clone(),
            ),
            mneme_datalog::IdentifiabilityStatus::UnidentifiableLatentConfounding {
                open_backdoor_paths,
            } => (
                "unidentifiable_latent_confounding",
                render_causal_paths(open_backdoor_paths),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            ),
        };
    serde_json::json!({
        "format": "mneme.epistemic-causal-audit",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
        "treatment": assessment.treatment,
        "outcome": assessment.outcome,
        "regime": regime_name,
        "adjusted_set": adjusted_set,
        "status": status_name,
        "identified": is_identified,
        "open_backdoor_paths": open_paths,
        "minimal_adjustment_sets": minimal_sets,
        "opened_colliders": opened_colliders,
        "descendant_violations": descendant_violations,
    })
}

fn render_causal_paths(paths: &[mneme_datalog::CausalPath]) -> Vec<serde_json::Value> {
    paths
        .iter()
        .map(|path| {
            serde_json::json!({
                "rendered": path.render(),
                "nodes": path.nodes(),
            })
        })
        .collect()
}

fn render_adjustment_sets(sets: &[BTreeSet<String>]) -> Vec<Vec<String>> {
    sets.iter()
        .map(|set| set.iter().cloned().collect())
        .collect()
}

// ---------------------------------------------------------------------------
// 7. mneme_decompose_disagreement
// ---------------------------------------------------------------------------

fn run_decompose_disagreement(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let assertion_id = required_record_id(&envelope.arguments, "assertion")?;
    let scope_b = match optional_bounded_text(&envelope.arguments, "scope_b", MAX_SCOPE_BYTES)? {
        Some(text) => {
            let parsed = crate::parse_scope_id(&text)
                .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
            // Every referenced scope must be authorized by the reloaded LocalSession.
            envelope.session.authorize(&parsed)?;
            parsed
        }
        None => envelope.scope.clone(),
    };
    let rev_a = optional_workspace_revision(&envelope.arguments, "revision_a")?;
    let rev_b = optional_workspace_revision(&envelope.arguments, "revision_b")?;
    let regime_a = optional_bounded_text(&envelope.arguments, "regime_a", MAX_SHORT_TEXT_BYTES)?;
    let regime_b = optional_bounded_text(&envelope.arguments, "regime_b", MAX_SHORT_TEXT_BYTES)?;

    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;
    let head = snapshot.view.revision();

    let (view_a, view_b) = if scope_b == envelope.scope && rev_a.is_none() && rev_b.is_none() {
        (snapshot.view.clone(), snapshot.view.clone())
    } else {
        let mut allowed_scopes = BTreeSet::new();
        allowed_scopes.insert(envelope.scope.clone());
        allowed_scopes.insert(scope_b.clone());
        let view_a = load_confined_view(
            &snapshot.workspace,
            rev_a.unwrap_or(head),
            snapshot.generation,
            &allowed_scopes,
            &envelope.scope,
            budget,
        )?;
        let view_b = load_confined_view(
            &snapshot.workspace,
            rev_b.unwrap_or(head),
            snapshot.generation,
            &allowed_scopes,
            &scope_b,
            budget,
        )?;
        (view_a, view_b)
    };

    let report = mneme_memory::decompose_disagreement_with_regimes(
        &view_a,
        &view_b,
        assertion_id,
        regime_a.as_deref(),
        regime_b.as_deref(),
    )
    .map_err(mneme_api::ApiError::from_memory)?;

    let payload = serde_json::json!({
        "format": "mneme.epistemic-decompose-disagreement",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision_a": view_a.revision().to_hex(),
        "revision_b": view_b.revision().to_hex(),
        "scope_a": envelope.scope.to_string(),
        "scope_b": scope_b.to_string(),
        "assertion_id": report.assertion_id.to_hex(),
        "opinion_a": opinion_json(&report.opinion_a),
        "opinion_b": opinion_json(&report.opinion_b),
        "evidence_only_in_a": report.evidence_only_in_a.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "evidence_only_in_b": report.evidence_only_in_b.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "shared_evidence": report.shared_evidence.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "classification": disagreement_kind_json(&report.classification),
    });
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

fn load_confined_view(
    workspace: &mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    allowed_scopes: &BTreeSet<mneme_core::ScopeId>,
    access_scope: &mneme_core::ScopeId,
    budget: &mut super::pinned::Budget,
) -> Result<mneme_memory::View, mneme_api::ApiError> {
    let mut snap = workspace
        .snapshot_at(revision, Some(generation))
        .map_err(mneme_api::ApiError::from_store)?;
    snap.records
        .retain(|record| allowed_scopes.contains(&record.scope));
    if !budget.charge_len(snap.records.len()) {
        return Err(budget.exhausted());
    }
    let withheld = super::pinned::withheld_assertions(&snap.records, budget)?;
    snap.records
        .retain(|record| !withheld.contains(&record.record_id));
    let context =
        mneme_memory::view_context(workspace, &snap).map_err(mneme_api::ApiError::from_memory)?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(mneme_api::ApiError::from_store)?;
    Ok(mneme_memory::View::with_retention(
        snap,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::scopes([access_scope.clone()])))
}

// ---------------------------------------------------------------------------
// 8. mneme_audit_warrant + automatic mneme_record anti-laundering write guard
// ---------------------------------------------------------------------------

fn run_audit_warrant(
    server: &super::Server<'_>,
    envelope: &super::pinned::Envelope,
    budget: &mut super::pinned::Budget,
    max_output_bytes: u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let candidate_id = optional_record_id(&envelope.arguments, "candidate_id")?;
    let posture_text =
        super::pinned::bounded_text(&envelope.arguments, "claimed_posture", MAX_SHORT_TEXT_BYTES)?;
    let claimed_posture = parse_posture(posture_text)?;
    let claimed_belief_num = parse_optional_u128(
        &envelope.arguments,
        "claimed_belief_num",
        DEFAULT_BELIEF_NUM,
    )?;
    let claimed_belief_denom = parse_optional_u128(
        &envelope.arguments,
        "claimed_belief_denom",
        DEFAULT_BELIEF_DENOM,
    )?;
    let read_set = parse_required_record_id_vec(&envelope.arguments, "read_set")?;
    let explicit_drifted = parse_record_id_set(envelope.arguments.get("drifted"), "drifted")?;

    let snapshot = super::pinned::pin(&envelope.session, server.cache, &envelope.scope, budget)?;
    let mut drifted = live_drifted_ids(&snapshot.view);
    drifted.extend(explicit_drifted);

    let candidate = mneme_memory::DerivedClaimCandidate {
        candidate_id,
        claimed_posture,
        claimed_belief_num,
        claimed_belief_denom,
        read_set,
    };
    let decision = mneme_memory::audit_epistemic_warrant(
        &snapshot.view,
        &candidate.read_set,
        &candidate,
        &drifted,
    );
    let audit_obj = build_warrant_audit_json(&snapshot.view, &candidate, &drifted, &decision);
    let mut payload = serde_json::json!({
        "format": "mneme.epistemic-warrant-audit",
        "version": FORMAT_VERSION,
        "request_id": envelope.request_id,
        "revision": snapshot.view.revision().to_hex(),
        "scope": envelope.scope.to_string(),
    });
    if let (Some(dest), Some(src)) = (payload.as_object_mut(), audit_obj.as_object()) {
        for (key, value) in src {
            dest.insert(key.clone(), value.clone());
        }
    }
    release_bounded(&snapshot, server, &payload, max_output_bytes)
}

/// Parse optional anti-laundering warrant fields from `mneme_record` arguments.
///
/// Returns `Ok(None)` when none of `read_set`, `claimed_posture`,
/// `claimed_belief_num`, or `claimed_belief_denom` are present (100%
/// backward-compatible with legacy callers).
pub(super) fn parse_write_warrant_request(
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<WriteWarrantRequest>, mneme_api::ApiError> {
    let has_read_set = arguments.contains_key("read_set");
    let has_posture = arguments.contains_key("claimed_posture");
    let has_belief_num = arguments.contains_key("claimed_belief_num");
    let has_belief_denom = arguments.contains_key("claimed_belief_denom");
    if !has_read_set && !has_posture && !has_belief_num && !has_belief_denom {
        return Ok(None);
    }
    let read_set = match arguments.get("read_set") {
        Some(_) => parse_required_record_id_vec(arguments, "read_set")?,
        None => Vec::new(),
    };
    let claimed_posture = match arguments.get("claimed_posture") {
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid("claimed_posture must be a string"))?;
            parse_posture(text)?
        }
        None => mneme_memory::EpistemicPosture::UnverifiedProposal,
    };
    let claimed_belief_num =
        parse_optional_u128(arguments, "claimed_belief_num", DEFAULT_BELIEF_NUM)?;
    let claimed_belief_denom =
        parse_optional_u128(arguments, "claimed_belief_denom", DEFAULT_BELIEF_DENOM)?;
    Ok(Some(WriteWarrantRequest {
        read_set,
        claimed_posture,
        claimed_belief_num,
        claimed_belief_denom,
    }))
}

/// Run Conservation of Epistemic Warrant against the pinned workspace view and
/// live `evaluate_view_envelopes` drifted set prior to committing `mneme_record`.
pub(super) fn audit_record_write(
    server: &super::Server<'_>,
    scope: &mneme_core::ScopeId,
    candidate_ids: &[mneme_core::RecordId],
    request: &WriteWarrantRequest,
) -> Result<WriteWarrantAudit, mneme_api::ApiError> {
    let session = mneme_api::LocalSession::load(server.session)?;
    session.authorize(scope)?;
    let mut budget = super::pinned::Budget::new(MAX_WORK_UNITS, std::sync::Arc::default());
    let snapshot = super::pinned::pin(&session, server.cache, scope, &mut budget)?;
    let drifted = live_drifted_ids(&snapshot.view);

    let base_candidate = mneme_memory::DerivedClaimCandidate {
        candidate_id: candidate_ids.first().copied(),
        claimed_posture: request.claimed_posture,
        claimed_belief_num: request.claimed_belief_num,
        claimed_belief_denom: request.claimed_belief_denom,
        read_set: request.read_set.clone(),
    };
    let mut decision = mneme_memory::audit_epistemic_warrant(
        &snapshot.view,
        &base_candidate.read_set,
        &base_candidate,
        &drifted,
    );
    // Check remaining candidate IDs in multi-record writes for self-citation loops.
    for &extra_id in candidate_ids.iter().skip(1) {
        let extra_candidate = mneme_memory::DerivedClaimCandidate {
            candidate_id: Some(extra_id),
            ..base_candidate.clone()
        };
        let extra_decision = mneme_memory::audit_epistemic_warrant(
            &snapshot.view,
            &extra_candidate.read_set,
            &extra_candidate,
            &drifted,
        );
        if matches!(
            extra_decision,
            mneme_memory::WarrantDecision::Refused { .. }
        ) && !matches!(decision, mneme_memory::WarrantDecision::Refused { .. })
        {
            decision = extra_decision;
            break;
        }
    }

    let payload = build_warrant_audit_json(&snapshot.view, &base_candidate, &drifted, &decision);
    drop(snapshot);
    Ok(WriteWarrantAudit { decision, payload })
}

fn live_drifted_ids(view: &mneme_memory::View) -> BTreeSet<mneme_core::RecordId> {
    mneme_datalog::evaluate_view_envelopes(view)
        .into_iter()
        .filter_map(|(record_id, status)| match status {
            mneme_datalog::RegimeStatus::RegimeDrifted { .. } => Some(record_id),
            mneme_datalog::RegimeStatus::Current
            | mneme_datalog::RegimeStatus::Unverifiable { .. } => None,
        })
        .collect()
}

fn build_warrant_audit_json(
    view: &mneme_memory::View,
    candidate: &mneme_memory::DerivedClaimCandidate,
    drifted: &BTreeSet<mneme_core::RecordId>,
    decision: &mneme_memory::WarrantDecision,
) -> serde_json::Value {
    let (decision_label, is_admitted, violations) = match decision {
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
    let drifted_premises: Vec<String> = candidate
        .read_set
        .iter()
        .filter(|id| drifted.contains(id))
        .map(|id| id.to_hex())
        .collect();
    let violating_premises = collect_violating_premises(view, candidate, drifted, decision);
    let effective_posture = if is_admitted {
        candidate.claimed_posture.name()
    } else {
        mneme_memory::EpistemicPosture::UnverifiedProposal.name()
    };
    serde_json::json!({
        "decision": decision_label,
        "admitted": is_admitted,
        "claimed_posture": candidate.claimed_posture.name(),
        "effective_posture": effective_posture,
        "read_set": candidate.read_set.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "drifted": drifted.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "drifted_premises": drifted_premises,
        "violating_premises": violating_premises,
        "violations": violations,
    })
}

fn collect_violating_premises(
    view: &mneme_memory::View,
    candidate: &mneme_memory::DerivedClaimCandidate,
    drifted: &BTreeSet<mneme_core::RecordId>,
    decision: &mneme_memory::WarrantDecision,
) -> Vec<String> {
    let violations = match decision {
        mneme_memory::WarrantDecision::Admitted => return Vec::new(),
        mneme_memory::WarrantDecision::DowngradedToProposed { violations }
        | mneme_memory::WarrantDecision::Refused { violations } => violations,
    };
    let mut ids = BTreeSet::new();
    for violation in violations {
        match violation {
            mneme_memory::WarrantViolation::TaintedByDisputedPremise { premise }
            | mneme_memory::WarrantViolation::TaintedByRegimeDrift { premise } => {
                ids.insert(*premise);
            }
            mneme_memory::WarrantViolation::SelfCitationLoop { record_id } => {
                ids.insert(*record_id);
            }
            mneme_memory::WarrantViolation::PostureEscalation { .. } => {
                for &premise_id in &candidate.read_set {
                    let posture = effective_premise_posture(view, premise_id, drifted);
                    if posture < candidate.claimed_posture {
                        ids.insert(premise_id);
                    }
                }
            }
            mneme_memory::WarrantViolation::BeliefExceedsPremiseBound { .. }
            | mneme_memory::WarrantViolation::MissingReadSetGrounding => {}
        }
    }
    ids.into_iter().map(|id| id.to_hex()).collect()
}

fn effective_premise_posture(
    view: &mneme_memory::View,
    record_id: mneme_core::RecordId,
    drifted: &BTreeSet<mneme_core::RecordId>,
) -> mneme_memory::EpistemicPosture {
    let is_drifted = drifted.contains(&record_id);
    let Ok(envelope) = view.record(record_id) else {
        return mneme_memory::EpistemicPosture::Unknown;
    };
    if view.suppression_for(envelope).is_some() || view.is_withdrawn(record_id) {
        return mneme_memory::EpistemicPosture::Unknown;
    }
    if envelope.kind == mneme_core::RecordKind::Assertion
        && let Ok(assertion) = view.assertion(record_id)
    {
        let base = match assertion.lifecycle {
            mneme_core::Lifecycle::Accepted => mneme_memory::EpistemicPosture::Accepted,
            mneme_core::Lifecycle::Disputed => mneme_memory::EpistemicPosture::Disputed,
            mneme_core::Lifecycle::Proposed => mneme_memory::EpistemicPosture::UnverifiedProposal,
            mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded => {
                mneme_memory::EpistemicPosture::Unknown
            }
        };
        return if is_drifted && base > mneme_memory::EpistemicPosture::RegimeDrifted {
            mneme_memory::EpistemicPosture::RegimeDrifted
        } else {
            base
        };
    }
    if is_drifted {
        mneme_memory::EpistemicPosture::RegimeDrifted
    } else {
        mneme_memory::EpistemicPosture::Accepted
    }
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn parse_record_id_str(
    text: &str,
    field: &str,
) -> Result<mneme_core::RecordId, mneme_api::ApiError> {
    mneme_core::RecordId::from_hex(text)
        .map_err(|message| mneme_api::ApiError::invalid(format!("invalid {field}: {message}")))
}

fn parse_revision_id_str(
    text: &str,
    field: &str,
) -> Result<mneme_core::RevisionId, mneme_api::ApiError> {
    mneme_core::RevisionId::from_hex(text)
        .map_err(|message| mneme_api::ApiError::invalid(format!("invalid {field}: {message}")))
}

fn required_record_id(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<mneme_core::RecordId, mneme_api::ApiError> {
    let text = super::pinned::bounded_text(arguments, field, MAX_SHORT_TEXT_BYTES)?;
    parse_record_id_str(text, field)
}

fn optional_record_id(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<mneme_core::RecordId>, mneme_api::ApiError> {
    match arguments.get(field) {
        None => Ok(None),
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
            parse_record_id_str(text, field).map(Some)
        }
    }
}

fn optional_workspace_revision(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, mneme_api::ApiError> {
    match arguments.get(field) {
        None => Ok(None),
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
            mneme_core::WorkspaceRevisionId::from_hex(text)
                .map(Some)
                .map_err(|message| {
                    mneme_api::ApiError::invalid(format!("invalid {field}: {message}"))
                })
        }
    }
}

fn optional_bounded_text(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    max_bytes: u32,
) -> Result<Option<String>, mneme_api::ApiError> {
    if !arguments.contains_key(field) {
        return Ok(None);
    }
    super::pinned::bounded_text(arguments, field, max_bytes).map(|text| Some(text.to_owned()))
}

fn parse_optional_bool(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<bool, mneme_api::ApiError> {
    match arguments.get(field) {
        None => Ok(false),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a boolean"))),
    }
}

fn parse_optional_u128(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    default: u128,
) -> Result<u128, mneme_api::ApiError> {
    match arguments.get(field) {
        None => Ok(default),
        Some(value) => parse_u128_value(value, field),
    }
}

fn parse_u128_value(value: &serde_json::Value, field: &str) -> Result<u128, mneme_api::ApiError> {
    if let Some(num) = value.as_u64() {
        return Ok(u128::from(num));
    }
    if let Some(text) = value.as_str() {
        return text
            .trim()
            .parse::<u128>()
            .map_err(|error| mneme_api::ApiError::invalid(format!("invalid {field}: {error}")));
    }
    Err(mneme_api::ApiError::invalid(format!(
        "{field} must be a non-negative integer or decimal string"
    )))
}

fn parse_required_record_id_vec(
    arguments: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Vec<mneme_core::RecordId>, mneme_api::ApiError> {
    let value = arguments
        .get(field)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} is required")))?;
    let items = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be an array")))?;
    if items.len() > MAX_COLLECTION_ITEMS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} exceeds maximum length of {MAX_COLLECTION_ITEMS}"),
        ));
    }
    let mut ids = Vec::with_capacity(items.len());
    for item in items {
        let hex = item.as_str().ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{field} entries must be 32-hex strings"))
        })?;
        ids.push(parse_record_id_str(hex, field)?);
    }
    Ok(ids)
}

fn parse_record_id_set(
    value: Option<&serde_json::Value>,
    field: &str,
) -> Result<BTreeSet<mneme_core::RecordId>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(BTreeSet::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be an array")))?;
    if items.len() > MAX_COLLECTION_ITEMS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} exceeds maximum length of {MAX_COLLECTION_ITEMS}"),
        ));
    }
    let mut ids = BTreeSet::new();
    for item in items {
        let hex = item.as_str().ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{field} entries must be 32-hex strings"))
        })?;
        ids.insert(parse_record_id_str(hex, field)?);
    }
    Ok(ids)
}

fn parse_bounded_vec<T: serde::de::DeserializeOwned>(
    value: Option<&serde_json::Value>,
    field: &str,
) -> Result<Vec<T>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be an array")))?;
    if items.len() > MAX_COLLECTION_ITEMS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} exceeds maximum length of {MAX_COLLECTION_ITEMS}"),
        ));
    }
    serde_json::from_value::<Vec<T>>(value.clone())
        .map_err(|error| mneme_api::ApiError::invalid(format!("invalid {field}: {error}")))
}

fn parse_read_set_observations(
    value: Option<&serde_json::Value>,
) -> Result<Vec<mneme_memory::ReadSetObservation>, mneme_api::ApiError> {
    let inputs: Vec<ReadSetObservationInput> = parse_bounded_vec(value, "read_set_observations")?;
    let mut observations = Vec::with_capacity(inputs.len());
    for entry in inputs {
        if entry.read_set.len() > MAX_COLLECTION_ITEMS {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("read_set exceeds maximum length of {MAX_COLLECTION_ITEMS}"),
            ));
        }
        let producer_record = parse_record_id_str(&entry.producer_record, "producer_record")?;
        let producer_revision = entry
            .producer_revision
            .as_deref()
            .map(|text| parse_revision_id_str(text, "producer_revision"))
            .transpose()?;
        let mut read_set = Vec::with_capacity(entry.read_set.len());
        for hex in &entry.read_set {
            read_set.push(parse_record_id_str(hex, "read_set")?);
        }
        observations.push(mneme_memory::ReadSetObservation {
            producer_record,
            producer_revision,
            read_set,
        });
    }
    Ok(observations)
}

fn parse_calibration_outcomes(
    value: Option<&serde_json::Value>,
) -> Result<Option<Vec<mneme_memory::CalibrationOutcome>>, mneme_api::ApiError> {
    if value.is_none() {
        return Ok(None);
    }
    let inputs: Vec<CalibrationOutcomeInput> = parse_bounded_vec(value, "outcomes")?;
    let mut outcomes = Vec::with_capacity(inputs.len());
    for entry in inputs {
        if entry.producer_id.trim().is_empty() {
            return Err(mneme_api::ApiError::invalid(
                "outcome producer_id must be non-empty",
            ));
        }
        let target_record = entry
            .target_record
            .as_deref()
            .map(|text| parse_record_id_str(text, "target_record"))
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
    Ok(Some(outcomes))
}

fn parse_world_state_map(
    value: Option<&serde_json::Value>,
) -> Result<BTreeMap<String, mneme_datalog::RegimeValue>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("world_state must be a JSON object"))?;
    if object.len() > MAX_COLLECTION_ITEMS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("world_state exceeds maximum entry count of {MAX_COLLECTION_ITEMS}"),
        ));
    }
    serde_json::from_value(value.clone())
        .map_err(|error| mneme_api::ApiError::invalid(format!("invalid world_state: {error}")))
}

fn parse_world_state_delta(
    value: Option<&serde_json::Value>,
) -> Result<Option<BTreeMap<String, Option<mneme_datalog::RegimeValue>>>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("delta must be a JSON object"))?;
    if object.len() > MAX_COLLECTION_ITEMS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("delta exceeds maximum entry count of {MAX_COLLECTION_ITEMS}"),
        ));
    }
    serde_json::from_value(value.clone())
        .map(Some)
        .map_err(|error| mneme_api::ApiError::invalid(format!("invalid delta: {error}")))
}

fn parse_candidate_experiments(
    value: Option<&serde_json::Value>,
) -> Result<Vec<mneme_memory::CandidateExperiment>, mneme_api::ApiError> {
    let inputs: Vec<CandidateExperimentInput> = parse_bounded_vec(value, "candidates")?;
    let mut out = Vec::with_capacity(inputs.len());
    for item in inputs {
        if item.experiment_id.trim().is_empty() {
            return Err(mneme_api::ApiError::invalid(
                "candidate experiment_id must be non-empty",
            ));
        }
        if item.target_records.len() > MAX_COLLECTION_ITEMS {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("target_records exceeds maximum length of {MAX_COLLECTION_ITEMS}"),
            ));
        }
        let mut target_records = Vec::with_capacity(item.target_records.len());
        for hex in &item.target_records {
            target_records.push(parse_record_id_str(hex, "target_records")?);
        }
        out.push(mneme_memory::CandidateExperiment {
            experiment_id: item.experiment_id,
            target_records,
            oracle_kind: item.oracle_kind,
            cost_units: item.cost_units,
            expected_uncertainty_reduction_milli: item.expected_uncertainty_reduction_milli,
            expected_conflict_reduction_milli: item.expected_conflict_reduction_milli,
        });
    }
    Ok(out)
}

fn parse_adjusted_set(
    value: Option<&serde_json::Value>,
) -> Result<BTreeSet<String>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(BTreeSet::new());
    };
    let items = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid("adjusted must be an array of node names"))?;
    if items.len() > MAX_ADJUSTED_COVARIATES {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("adjusted exceeds maximum length of {MAX_ADJUSTED_COVARIATES}"),
        ));
    }
    let mut set = BTreeSet::new();
    for item in items {
        let text = item.as_str().ok_or_else(|| {
            mneme_api::ApiError::invalid("adjusted entries must be non-empty strings")
        })?;
        if text.trim().is_empty() {
            return Err(mneme_api::ApiError::invalid(
                "adjusted entries must be non-empty strings",
            ));
        }
        set.insert(text.to_owned());
    }
    Ok(set)
}

fn parse_causal_graph_input(
    value: Option<&serde_json::Value>,
) -> Result<Option<CausalGraphInput>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let parsed: CausalGraphInput = serde_json::from_value(value.clone())
        .map_err(|error| mneme_api::ApiError::invalid(format!("invalid graph: {error}")))?;
    let total = parsed
        .observed
        .len()
        .saturating_add(parsed.unobserved.len())
        .saturating_add(parsed.causes.len())
        .saturating_add(parsed.confounds.len())
        .saturating_add(parsed.unobserved_confounders.len())
        .saturating_add(parsed.interventions.len())
        .saturating_add(parsed.adjustments.len());
    if total > MAX_COLLECTION_ITEMS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("graph exceeds maximum total entry count of {MAX_COLLECTION_ITEMS}"),
        ));
    }
    Ok(Some(parsed))
}

fn parse_outcome_truth(text: &str) -> Result<mneme_memory::OutcomeTruth, mneme_api::ApiError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "verified" | "true" => Ok(mneme_memory::OutcomeTruth::Verified),
        "falsified" | "false" => Ok(mneme_memory::OutcomeTruth::Falsified),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unknown calibration outcome truth {other:?}; expected verified or falsified"
        ))),
    }
}

fn parse_calibration_source(
    text: Option<&str>,
) -> Result<mneme_memory::CalibrationSource, mneme_api::ApiError> {
    match text.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        None | Some("explicit") => Ok(mneme_memory::CalibrationSource::Explicit),
        Some("oracle-verdict" | "oracle_verdict") => {
            Ok(mneme_memory::CalibrationSource::OracleVerdict)
        }
        Some("assertion-lifecycle" | "assertion_lifecycle") => {
            Ok(mneme_memory::CalibrationSource::AssertionLifecycle)
        }
        Some(other) => Err(mneme_api::ApiError::invalid(format!(
            "unknown calibration source {other:?}; expected explicit, oracle-verdict, or assertion-lifecycle"
        ))),
    }
}

fn parse_posture(text: &str) -> Result<mneme_memory::EpistemicPosture, mneme_api::ApiError> {
    match text.trim().to_ascii_lowercase().as_str() {
        "unknown" => Ok(mneme_memory::EpistemicPosture::Unknown),
        "unverified-proposal" | "unverified_proposal" | "proposed" => {
            Ok(mneme_memory::EpistemicPosture::UnverifiedProposal)
        }
        "regime-drifted" | "regime_drifted" => Ok(mneme_memory::EpistemicPosture::RegimeDrifted),
        "disputed" => Ok(mneme_memory::EpistemicPosture::Disputed),
        "accepted" => Ok(mneme_memory::EpistemicPosture::Accepted),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unknown epistemic posture {other:?}; expected unknown, unverified_proposal, regime_drifted, disputed, or accepted"
        ))),
    }
}

// ---------------------------------------------------------------------------
// JSON serializers
// ---------------------------------------------------------------------------

fn u128_json(value: u128) -> serde_json::Value {
    match u64::try_from(value) {
        Ok(small) => serde_json::Value::Number(serde_json::Number::from(small)),
        Err(_) => serde_json::Value::String(value.to_string()),
    }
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
        "conflict_num": opinion.conflict_num.to_string(),
        "denom": opinion.denom.to_string(),
    })
}

fn debt_item_json(item: &mneme_memory::EpistemicDebtItem) -> serde_json::Value {
    serde_json::json!({
        "record_id": item.record_id.to_hex(),
        "role": item.role.name(),
        "downstream_blast_radius": item.downstream_blast_radius,
        "independent_support_roots": item.independent_support_roots,
        "n_eff": item.independent_support_roots,
        "uncertainty_milli": item.uncertainty_milli,
        "conflict_milli": item.conflict_milli,
        "is_regime_drifted": item.is_regime_drifted,
        "fragility_score": u128_json(item.fragility_score),
    })
}

fn ranked_experiment_json(exp: &mneme_memory::RankedExperiment) -> serde_json::Value {
    serde_json::json!({
        "experiment_id": exp.experiment_id,
        "target_records": exp.target_records.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "oracle_kind": exp.oracle_kind,
        "cost_units": exp.cost_units,
        "impacted_downstream_count": exp.impacted_downstream_count,
        "voi_num": u128_json(exp.voi_num),
        "voi_denom": u128_json(exp.voi_denom),
        "resolves_hard_core": exp.resolves_hard_core,
        "rationale": exp.rationale,
    })
}

fn disagreement_kind_json(kind: &mneme_memory::DisagreementKind) -> serde_json::Value {
    match kind {
        mneme_memory::DisagreementKind::NoDisagreement { shared_outcome } => serde_json::json!({
            "kind": "no-disagreement",
            "shared_outcome": shared_outcome,
        }),
        mneme_memory::DisagreementKind::InformationalResolvable {
            missing_for_a,
            missing_for_b,
            pooled_stance,
            pooled_opinion,
        } => serde_json::json!({
            "kind": "informational-resolvable",
            "missing_for_a": missing_for_a.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "missing_for_b": missing_for_b.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "pooled_stance": pooled_stance,
            "pooled_opinion": opinion_json(pooled_opinion),
        }),
        mneme_memory::DisagreementKind::AxiomaticIrreducible {
            shared_evidence_roots,
            stance_a,
            stance_b,
            pooled_conflict_milli,
        } => serde_json::json!({
            "kind": "axiomatic-irreducible",
            "shared_evidence_roots": shared_evidence_roots.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "stance_a": stance_a,
            "stance_b": stance_b,
            "pooled_conflict_milli": pooled_conflict_milli,
        }),
        mneme_memory::DisagreementKind::RegimeDivergent { regime_a, regime_b } => {
            serde_json::json!({
                "kind": "regime-divergent",
                "regime_a": regime_a,
                "regime_b": regime_b,
            })
        }
    }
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

// ---------------------------------------------------------------------------
// JSON Schemas advertised by `tools/list`
// ---------------------------------------------------------------------------

/// JSON Schemas for all eight Wave 16 Epistemic Engine 2.0 MCP tools.
pub(super) fn tools() -> Vec<serde_json::Value> {
    vec![
        lineage_tool(),
        calibration_tool(),
        regime_status_tool(),
        check_bounds_tool(),
        plan_experiments_tool(),
        causal_audit_tool(),
        decompose_disagreement_tool(),
        audit_warrant_tool(),
    ]
}

fn lineage_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_LINEAGE,
        "Contract version 1: read-only Read-Set Lineage DAG collapse and exact effective sample size (N_eff) projection over a pinned authorized scope.",
        vec![
            (
                "assertion",
                json_schema_id("Canonical lowercase 32-hex assertion record id."),
            ),
            (
                "read_set_observations",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "description": "Optional additional read-set observations ({ producer_record, producer_revision?, read_set }).",
                    "items": { "type": "object" }
                }),
            ),
        ],
        &["assertion"],
    )
}

fn calibration_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_CALIBRATION,
        "Contract version 1: read-only producer proper-scoring calibration (exact rational Brier, log-loss, false-positive rate) and Subjective Logic trust discounting over a pinned authorized scope.",
        vec![
            (
                "outcomes",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "description": "Optional explicit CalibrationOutcome entries ({ producer_id, target_record?, predicted_prob_ppm, truth, source? }).",
                    "items": { "type": "object" }
                }),
            ),
            (
                "assertion",
                json_schema_id(
                    "Optional 32-hex assertion record id to compare raw vs trust-discounted opinion.",
                ),
            ),
            (
                "producer",
                serde_json::json!({ "type": "string", "description": "Optional producer id filter." }),
            ),
        ],
        &[],
    )
}

fn regime_status_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_REGIME_STATUS,
        "Contract version 1: read-only typed validity-envelope evaluation and incremental O(Delta) regime-drift tracking over a pinned authorized scope.",
        vec![
            (
                "world_state",
                serde_json::json!({
                    "type": "object",
                    "description": "Optional world-state overrides ({ fact_key: RegimeValue })."
                }),
            ),
            (
                "delta",
                serde_json::json!({
                    "type": "object",
                    "description": "Optional incremental world-state delta ({ fact_key: RegimeValue | null })."
                }),
            ),
        ],
        &[],
    )
}

fn check_bounds_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_CHECK_BOUNDS,
        "Contract version 1: read-only quantitative MetricBound contradiction and stale-regime attack synthesis over a pinned authorized scope.",
        vec![
            (
                "bounds",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "description": "Optional additional MetricBound records to check alongside workspace bounds.",
                    "items": { "type": "object" }
                }),
            ),
            (
                "observations",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "description": "Optional additional MetricObservation records to test against bounds.",
                    "items": { "type": "object" }
                }),
            ),
            (
                "world_state",
                serde_json::json!({
                    "type": "object",
                    "description": "Optional world-state overrides for stale-regime attack detection."
                }),
            ),
        ],
        &[],
    )
}

fn plan_experiments_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_PLAN_EXPERIMENTS,
        "Contract version 1: read-only Epistemic Debt scoring (HardCore/ProtectiveBelt/Leaf) and exact rational Value-of-Information (VOI) crucial-experiment ranking over a pinned authorized scope.",
        vec![
            (
                "candidates",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "description": "Optional candidate experiments ({ experiment_id, target_records, oracle_kind, cost_units, expected_uncertainty_reduction_milli, expected_conflict_reduction_milli }).",
                    "items": { "type": "object" }
                }),
            ),
            (
                "drifted",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "items": json_schema_id("32-hex drifted record id."),
                    "description": "Optional additional drifted record ids (automatically unioned with live drifted validity envelopes)."
                }),
            ),
        ],
        &[],
    )
}

fn causal_audit_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_CAUSAL_AUDIT,
        "Contract version 1: read-only Pearl Rung 2-3 backdoor/d-separation causal identifiability audit over a pinned authorized scope.",
        vec![
            (
                "treatment",
                serde_json::json!({ "type": "string", "minLength": 1, "description": "Treatment node identifier (X)." }),
            ),
            (
                "outcome",
                serde_json::json!({ "type": "string", "minLength": 1, "description": "Outcome node identifier (Y)." }),
            ),
            (
                "interventional",
                serde_json::json!({ "type": "boolean", "default": false, "description": "Whether evidence is interventional do(treatment)." }),
            ),
            (
                "adjusted",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_ADJUSTED_COVARIATES,
                    "items": { "type": "string", "minLength": 1 },
                    "description": "Optional covariate nodes conditioned/adjusted for."
                }),
            ),
            (
                "graph",
                serde_json::json!({
                    "type": "object",
                    "description": "Optional additional causal graph nodes/edges ({ observed?, unobserved?, causes?, confounds?, unobserved_confounders?, interventions?, adjustments? })."
                }),
            ),
        ],
        &["treatment", "outcome"],
    )
}

fn decompose_disagreement_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_DECOMPOSE_DISAGREEMENT,
        "Contract version 1: read-only executable Aumann disagreement decomposition across two authorized scopes and/or workspace revisions.",
        vec![
            (
                "assertion",
                json_schema_id("Canonical lowercase 32-hex assertion record id."),
            ),
            (
                "scope_b",
                serde_json::json!({
                    "type": "string",
                    "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$",
                    "description": "Optional second authorized class:local scope for view B (defaults to scope)."
                }),
            ),
            (
                "revision_a",
                json_schema_id(
                    "Optional 32-hex workspace revision id for view A (defaults to head).",
                ),
            ),
            (
                "revision_b",
                json_schema_id(
                    "Optional 32-hex workspace revision id for view B (defaults to head).",
                ),
            ),
            (
                "regime_a",
                serde_json::json!({ "type": "string", "description": "Optional operating regime label for view A." }),
            ),
            (
                "regime_b",
                serde_json::json!({ "type": "string", "description": "Optional operating regime label for view B." }),
            ),
        ],
        &["assertion"],
    )
}

fn audit_warrant_tool() -> serde_json::Value {
    epistemic_schema(
        TOOL_AUDIT_WARRANT,
        "Contract version 1: read-only Conservation of Epistemic Warrant anti-laundering audit against a pinned authorized scope and live validity-envelope drift.",
        vec![
            (
                "candidate_id",
                json_schema_id(
                    "Optional 32-hex record id of the candidate claim (for self-citation checks).",
                ),
            ),
            (
                "claimed_posture",
                serde_json::json!({
                    "type": "string",
                    "enum": ["unknown", "unverified_proposal", "regime_drifted", "disputed", "accepted"],
                    "description": "Claimed epistemic posture of the derived conclusion."
                }),
            ),
            (
                "claimed_belief_num",
                serde_json::json!({
                    "type": ["integer", "string"],
                    "description": "Optional exact rational claimed belief numerator (default 0)."
                }),
            ),
            (
                "claimed_belief_denom",
                serde_json::json!({
                    "type": ["integer", "string"],
                    "description": "Optional exact rational claimed belief denominator (default 1)."
                }),
            ),
            (
                "read_set",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "items": json_schema_id("32-hex grounding premise record id."),
                    "description": "Grounding read-set record ids."
                }),
            ),
            (
                "drifted",
                serde_json::json!({
                    "type": "array",
                    "maxItems": MAX_COLLECTION_ITEMS,
                    "items": json_schema_id("32-hex drifted premise record id."),
                    "description": "Optional additional drifted record ids (automatically unioned with live drifted validity envelopes)."
                }),
            ),
        ],
        &["claimed_posture", "read_set"],
    )
}

fn epistemic_schema(
    name: &str,
    description: &str,
    extra: Vec<(&str, serde_json::Value)>,
    required_extra: &[&str],
) -> serde_json::Value {
    let mut properties = serde_json::Map::new();
    properties.insert(
        "contract_version".to_owned(),
        serde_json::json!({
            "type": "integer",
            "description": "Required typed-tool contract version. Version 1 is supported; other versions receive a structured unsupported-version result."
        }),
    );
    properties.insert(
        "request_id".to_owned(),
        serde_json::json!({
            "type": "string",
            "description": "Stable caller request identity."
        }),
    );
    properties.insert(
        "scope".to_owned(),
        serde_json::json!({
            "type": "string",
            "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$",
            "description": "Authorized class:local scope label; this does not grant authority."
        }),
    );
    for (field, schema) in extra {
        properties.insert(field.to_owned(), schema);
    }
    properties.insert(
        "max_output_bytes".to_owned(),
        serde_json::json!({
            "type": "integer",
            "minimum": OUTPUT_BYTES.min,
            "maximum": OUTPUT_BYTES.max,
            "default": OUTPUT_BYTES.default,
            "description": "Optional response byte ceiling (1024..=131072)."
        }),
    );
    let mut required =
        Vec::with_capacity(required_extra.len().saturating_add(REQUIRED_BASE_FIELDS));
    required.extend(["contract_version", "request_id", "scope"]);
    required.extend_from_slice(required_extra);
    serde_json::json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(properties),
            "required": required,
            "additionalProperties": false
        }
    })
}

fn json_schema_id(description: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "string",
        "pattern": "^[0-9a-f]{32}$",
        "description": description
    })
}
