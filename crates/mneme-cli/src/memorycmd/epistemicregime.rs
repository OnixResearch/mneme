//! Wave 16 Epistemic Engine 2.0 CLI commands for validity envelopes, quantitative
//! metric bounds, and Pearl Rung 2-3 causal backdoor identifiability (Cairns #3, #4, #6).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Exit code returned when `--strict` is enabled and an epistemic gate detects a violation.
const STRICT_VIOLATION_EXIT_CODE: u8 = 2;

/// Arguments for `mneme memory regime-status`.
#[derive(clap::Args)]
pub(crate) struct RegimeStatusArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: PathBuf,
    /// Scope to inspect (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional JSON file containing world-state facts (`{ "<fact_key>": <RegimeValue> }`).
    #[arg(long)]
    world_state_json: Option<PathBuf>,
    /// Optional JSON file containing an incremental `O(Delta)` world-state delta
    /// (`{ "<fact_key>": <RegimeValue | null> }`).
    #[arg(long)]
    delta_json: Option<PathBuf>,
    /// Exit with code 2 if any evaluated record is `RegimeDrifted`.
    #[arg(long)]
    strict: bool,
}

/// Arguments for `mneme memory check-bounds`.
#[derive(clap::Args)]
pub(crate) struct CheckBoundsArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: PathBuf,
    /// Scope to inspect (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional JSON file containing a list of `MetricBound` records.
    #[arg(long)]
    bounds_json: Option<PathBuf>,
    /// Optional JSON file containing a list of `MetricObservation` records.
    #[arg(long)]
    observations_json: Option<PathBuf>,
    /// Exit with code 2 if any quantitative contradiction or stale-regime attack is synthesized.
    #[arg(long)]
    strict: bool,
}

/// Arguments for `mneme memory causal-audit`.
#[derive(clap::Args)]
pub(crate) struct CausalAuditArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: PathBuf,
    /// Scope to inspect (`class:local`).
    #[arg(long)]
    scope: String,
    /// Treatment node identifier (`X`).
    #[arg(long)]
    treatment: String,
    /// Outcome node identifier (`Y`).
    #[arg(long)]
    outcome: String,
    /// Mark evidence as interventional (`do(treatment)`), severing incoming edges into treatment.
    #[arg(long)]
    interventional: bool,
    /// Covariate node(s) conditioned/adjusted for (repeatable).
    #[arg(long = "adjusted", value_name = "COV")]
    adjusted: Vec<String>,
    /// Optional JSON file describing additional causal graph nodes and edges.
    #[arg(long)]
    graph_json: Option<PathBuf>,
    /// Exit with code 2 if the claim is confounded, selection-biased, or unidentifiable.
    #[arg(long)]
    strict: bool,
}

/// Optional JSON input document for `mneme memory causal-audit --graph-json`.
#[derive(Default, serde::Deserialize)]
#[serde(default)]
struct CausalGraphInput {
    observed: Vec<String>,
    unobserved: Vec<String>,
    causes: Vec<[String; 2]>,
    confounds: Vec<[String; 3]>,
    unobserved_confounders: Vec<[String; 2]>,
    interventions: Vec<[String; 2]>,
    adjustments: Vec<[String; 2]>,
}

/// Evaluate validity envelopes against workspace/provided world state and optional `O(Delta)` delta.
pub(crate) fn run_regime_status(args: RegimeStatusArgs) -> Result<ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;

    let mut world_state = mneme_datalog::extract_world_state_from_view(&view);
    if let Some(path) = args.world_state_json.as_deref() {
        let provided: BTreeMap<String, mneme_datalog::RegimeValue> = read_json_file(path)?;
        world_state.extend(provided);
    }

    let mut tracker = mneme_datalog::RegimeDriftTracker::with_world_state(world_state);
    for record in &view.snapshot().records {
        if record.scope != scope || view.suppression_for(record).is_some() {
            continue;
        }
        if let Some(envelope) = mneme_datalog::ValidityEnvelope::from_record(record) {
            tracker.register_envelope(record.record_id, envelope);
        }
    }

    let transitions = match args.delta_json.as_deref() {
        Some(path) => {
            let delta: BTreeMap<String, Option<mneme_datalog::RegimeValue>> = read_json_file(path)?;
            tracker.apply_world_state_delta(&delta)
        }
        None => Vec::new(),
    };

    let (records_json, counts) = summarize_regime_statuses(tracker.statuses());
    let payload = serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "worldState": tracker.world_state(),
        "records": records_json,
        "transitions": transitions,
        "summary": {
            "total": counts.total,
            "current": counts.current,
            "drifted": counts.drifted,
            "unverifiable": counts.unverifiable,
            "lastEvaluatedCount": tracker.last_evaluated_count(),
        },
    });
    crate::print_json(&payload)?;
    if args.strict && counts.drifted > 0 {
        return Ok(ExitCode::from(STRICT_VIOLATION_EXIT_CODE));
    }
    Ok(ExitCode::SUCCESS)
}

/// Synthesize quantitative bound & pairwise contradiction attacks across workspace and JSON inputs.
pub(crate) fn run_check_bounds(args: CheckBoundsArgs) -> Result<ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;

    let (mut bounds, mut observations) = extract_scoped_view_bounds(&view, &scope);
    if let Some(path) = args.bounds_json.as_deref() {
        let extra_bounds: Vec<mneme_datalog::MetricBound> = read_json_file(path)?;
        bounds.extend(extra_bounds);
    }
    if let Some(path) = args.observations_json.as_deref() {
        let extra_obs: Vec<mneme_datalog::MetricObservation> = read_json_file(path)?;
        observations.extend(extra_obs);
    }

    let mut attacks = mneme_datalog::synthesize_quantitative_attacks(&bounds, &observations);
    let world_state = mneme_datalog::extract_world_state_from_view(&view);
    let empty_sources = BTreeMap::new();
    attacks.extend(mneme_datalog::synthesize_stale_regime_attacks(
        &bounds,
        &world_state,
        &empty_sources,
    ));
    attacks.sort();
    attacks.dedup();

    let payload = serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "boundsChecked": bounds.len(),
        "observationsChecked": observations.len(),
        "attackCount": attacks.len(),
        "attacks": attacks,
    });
    crate::print_json(&payload)?;
    if args.strict && !attacks.is_empty() {
        return Ok(ExitCode::from(STRICT_VIOLATION_EXIT_CODE));
    }
    Ok(ExitCode::SUCCESS)
}

/// Run Pearl Rung 2-3 backdoor & d-separation causal identifiability assessment.
pub(crate) fn run_causal_audit(args: CausalAuditArgs) -> Result<ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;

    let mut graph = mneme_datalog::CausalGraph::from_view(&view)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if let Some(path) = args.graph_json.as_deref() {
        let input: CausalGraphInput = read_json_file(path)?;
        apply_causal_graph_input(&mut graph, input);
    }

    let regime = if args.interventional {
        mneme_datalog::EvidenceRegime::Interventional
    } else {
        mneme_datalog::EvidenceRegime::Observational
    };
    let adjusted: BTreeSet<String> = args.adjusted.into_iter().collect();
    let assessment = graph
        .assess_causal_claim(&args.treatment, &args.outcome, regime, &adjusted)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let is_unidentified = !matches!(
        assessment.status,
        mneme_datalog::IdentifiabilityStatus::IdentifiedInterventional
            | mneme_datalog::IdentifiabilityStatus::IdentifiedBackdoorAdjusted { .. }
    );
    let payload = causal_assessment_json(&view, &scope, &assessment);
    crate::print_json(&payload)?;
    if args.strict && is_unidentified {
        return Ok(ExitCode::from(STRICT_VIOLATION_EXIT_CODE));
    }
    Ok(ExitCode::SUCCESS)
}

struct RegimeStatusCounts {
    total: usize,
    current: usize,
    drifted: usize,
    unverifiable: usize,
}

fn summarize_regime_statuses(
    statuses: &BTreeMap<mneme_core::RecordId, mneme_datalog::RegimeStatus>,
) -> (Vec<serde_json::Value>, RegimeStatusCounts) {
    let mut records = Vec::with_capacity(statuses.len());
    let mut counts = RegimeStatusCounts {
        total: statuses.len(),
        current: 0,
        drifted: 0,
        unverifiable: 0,
    };
    for (record_id, status) in statuses {
        match status {
            mneme_datalog::RegimeStatus::Current => counts.current += 1,
            mneme_datalog::RegimeStatus::RegimeDrifted { .. } => counts.drifted += 1,
            mneme_datalog::RegimeStatus::Unverifiable { .. } => counts.unverifiable += 1,
        }
        records.push(serde_json::json!({
            "recordId": record_id.to_hex(),
            "status": status,
        }));
    }
    (records, counts)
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
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    assessment: &mneme_datalog::CausalAssessment,
) -> serde_json::Value {
    let regime_name = match assessment.regime {
        mneme_datalog::EvidenceRegime::Observational => "observational",
        mneme_datalog::EvidenceRegime::Interventional => "interventional",
    };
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
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "treatment": assessment.treatment,
        "outcome": assessment.outcome,
        "regime": regime_name,
        "adjustedSet": adjusted_set,
        "status": status_name,
        "openBackdoorPaths": open_paths,
        "minimalAdjustmentSets": minimal_sets,
        "openedColliders": opened_colliders,
        "descendantViolations": descendant_violations,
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

fn read_json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, crate::CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read {}: {error}", path.display()))
    })?;
    serde_json::from_str(&text).map_err(|error| {
        crate::CliError::Message(format!("invalid JSON in {}: {error}", path.display()))
    })
}

fn memory_error(error: mneme_memory::EvidenceError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
