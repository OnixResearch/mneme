//! Epistemic Debt & VOI Crucial-Experiment Planner (#5) and Executable Aumann
//! Disagreement Decomposition (#7) CLI commands.

#[derive(clap::Args)]
pub(crate) struct PlanExperimentsArgs {
    /// Workspace root directory.
    #[arg(long)]
    root: std::path::PathBuf,
    /// Scope to analyze (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional JSON file containing candidate experiments to rank by exact rational VOI.
    #[arg(long)]
    candidates_json: Option<std::path::PathBuf>,
    /// Optional JSON file containing drifted assertion record IDs (array of hex strings).
    #[arg(long)]
    drifted_json: Option<std::path::PathBuf>,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct DecomposeDisagreementArgs {
    /// Primary workspace root directory (view A).
    #[arg(long)]
    root: std::path::PathBuf,
    /// Primary scope for view A (`class:local`).
    #[arg(long)]
    scope: String,
    /// Target assertion record ID in hexadecimal.
    #[arg(long)]
    assertion: String,
    /// Optional second workspace root directory for view B (defaults to `--root`).
    #[arg(long)]
    root_b: Option<std::path::PathBuf>,
    /// Optional scope for view B (defaults to `--scope`).
    #[arg(long)]
    scope_b: Option<String>,
    /// Optional operating regime label for view A.
    #[arg(long)]
    regime_a: Option<String>,
    /// Optional operating regime label for view B.
    #[arg(long)]
    regime_b: Option<String>,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(serde::Deserialize)]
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

pub(crate) fn run_plan_experiments(
    args: PlanExperimentsArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let drifted = load_drifted_records(args.drifted_json.as_deref())?;
    let candidates = load_candidates(args.candidates_json.as_deref())?;

    let mut workspace = crate::open_workspace(&args.root)?;
    let memory = mneme_memory::Engine::new(
        &mut workspace,
        mneme_memory::Access::scopes([scope.clone()]),
    );
    let view = memory.view().map_err(super::memory_error)?;

    let debt_items: Vec<serde_json::Value> = mneme_memory::compute_epistemic_debt(&view, &drifted)
        .into_iter()
        .filter(|item| {
            view.assertion(item.record_id)
                .is_ok_and(|assertion| assertion.record.scope == scope)
        })
        .map(|item| debt_item_json(&item))
        .collect();

    let ranked_experiments: Vec<serde_json::Value> = if candidates.is_empty() {
        Vec::new()
    } else {
        mneme_memory::plan_crucial_experiments(&view, &drifted, &candidates)
            .iter()
            .map(ranked_experiment_json)
            .collect()
    };

    super::print(&serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": scope.to_string(),
        "epistemicDebt": debt_items,
        "rankedExperiments": ranked_experiments,
    }))
}

pub(crate) fn run_decompose_disagreement(
    args: DecomposeDisagreementArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope_a = crate::parse_scope_id(&args.scope)?;
    let scope_b = match args.scope_b.as_deref() {
        Some(text) => crate::parse_scope_id(text)?,
        None => scope_a.clone(),
    };
    let assertion_id = parse_record_id(&args.assertion)?;

    let mut workspace_a = crate::open_workspace(&args.root)?;
    let view_a = build_scoped_view(&mut workspace_a, &scope_a)?;

    let view_b = match args.root_b.as_deref() {
        Some(path_b) => {
            let mut workspace_b = crate::open_workspace(path_b)?;
            build_scoped_view(&mut workspace_b, &scope_b)?
        }
        None => build_scoped_view(&mut workspace_a, &scope_b)?,
    };

    let report = mneme_memory::decompose_disagreement_with_regimes(
        &view_a,
        &view_b,
        assertion_id,
        args.regime_a.as_deref(),
        args.regime_b.as_deref(),
    )
    .map_err(super::memory_error)?;

    super::print(&disagreement_report_json(
        &view_a, &view_b, &scope_a, &scope_b, &report,
    ))
}

fn build_scoped_view(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_memory::View, crate::CliError> {
    let memory =
        mneme_memory::Engine::new(workspace, mneme_memory::Access::scopes([scope.clone()]));
    memory.view().map_err(super::memory_error)
}

fn parse_record_id(text: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    mneme_core::RecordId::from_hex(text)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn load_drifted_records(
    path: Option<&std::path::Path>,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, crate::CliError> {
    let Some(file_path) = path else {
        return Ok(std::collections::BTreeSet::new());
    };
    let raw = std::fs::read_to_string(file_path).map_err(|err| {
        crate::CliError::Message(format!(
            "failed to read --drifted-json {}: {err}",
            file_path.display()
        ))
    })?;
    let hex_ids: Vec<String> = serde_json::from_str(&raw).map_err(|err| {
        crate::CliError::Message(format!(
            "failed to parse --drifted-json {}: {err}",
            file_path.display()
        ))
    })?;
    let mut set = std::collections::BTreeSet::new();
    for hex in hex_ids {
        set.insert(parse_record_id(&hex)?);
    }
    Ok(set)
}

fn load_candidates(
    path: Option<&std::path::Path>,
) -> Result<Vec<mneme_memory::CandidateExperiment>, crate::CliError> {
    let Some(file_path) = path else {
        return Ok(Vec::new());
    };
    let raw = std::fs::read_to_string(file_path).map_err(|err| {
        crate::CliError::Message(format!(
            "failed to read --candidates-json {}: {err}",
            file_path.display()
        ))
    })?;
    let parsed: Vec<CandidateExperimentInput> = serde_json::from_str(&raw).map_err(|err| {
        crate::CliError::Message(format!(
            "failed to parse --candidates-json {}: {err}",
            file_path.display()
        ))
    })?;
    let mut out = Vec::with_capacity(parsed.len());
    for item in parsed {
        let mut target_records = Vec::with_capacity(item.target_records.len());
        for hex in item.target_records {
            target_records.push(parse_record_id(&hex)?);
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

fn u128_json(value: u128) -> serde_json::Value {
    match u64::try_from(value) {
        Ok(small) => serde_json::Value::Number(serde_json::Number::from(small)),
        Err(_) => serde_json::Value::String(value.to_string()),
    }
}

fn debt_item_json(item: &mneme_memory::EpistemicDebtItem) -> serde_json::Value {
    serde_json::json!({
        "recordId": item.record_id.to_hex(),
        "role": item.role.name(),
        "downstreamBlastRadius": item.downstream_blast_radius,
        "independentSupportRoots": item.independent_support_roots,
        "nEff": item.independent_support_roots,
        "uncertaintyMilli": item.uncertainty_milli,
        "conflictMilli": item.conflict_milli,
        "isRegimeDrifted": item.is_regime_drifted,
        "fragilityScore": u128_json(item.fragility_score),
    })
}

fn ranked_experiment_json(exp: &mneme_memory::RankedExperiment) -> serde_json::Value {
    serde_json::json!({
        "experimentId": exp.experiment_id,
        "targetRecords": exp.target_records.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "oracleKind": exp.oracle_kind,
        "costUnits": exp.cost_units,
        "impactedDownstreamCount": exp.impacted_downstream_count,
        "voiNum": u128_json(exp.voi_num),
        "voiDenom": u128_json(exp.voi_denom),
        "resolvesHardCore": exp.resolves_hard_core,
        "rationale": exp.rationale,
    })
}

fn opinion_json(opinion: &mneme_memory::Opinion) -> serde_json::Value {
    serde_json::json!({
        "b": opinion.b(),
        "d": opinion.d(),
        "u": opinion.u(),
        "a": opinion.a(),
        "conflict": opinion.conflict(),
        "expectedProbability": opinion.expected_probability(),
        "bNum": u128_json(opinion.b_num),
        "dNum": u128_json(opinion.d_num),
        "uNum": u128_json(opinion.u_num),
        "conflictNum": u128_json(opinion.conflict_num),
        "denom": u128_json(opinion.denom),
    })
}

fn disagreement_kind_json(kind: &mneme_memory::DisagreementKind) -> serde_json::Value {
    match kind {
        mneme_memory::DisagreementKind::NoDisagreement { shared_outcome } => serde_json::json!({
            "kind": "no-disagreement",
            "sharedOutcome": shared_outcome,
        }),
        mneme_memory::DisagreementKind::InformationalResolvable {
            missing_for_a,
            missing_for_b,
            pooled_stance,
            pooled_opinion,
        } => serde_json::json!({
            "kind": "informational-resolvable",
            "missingForA": missing_for_a.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "missingForB": missing_for_b.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "pooledStance": pooled_stance,
            "pooledOpinion": opinion_json(pooled_opinion),
        }),
        mneme_memory::DisagreementKind::AxiomaticIrreducible {
            shared_evidence_roots,
            stance_a,
            stance_b,
            pooled_conflict_milli,
        } => serde_json::json!({
            "kind": "axiomatic-irreducible",
            "sharedEvidenceRoots": shared_evidence_roots.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
            "stanceA": stance_a,
            "stanceB": stance_b,
            "pooledConflictMilli": pooled_conflict_milli,
        }),
        mneme_memory::DisagreementKind::RegimeDivergent { regime_a, regime_b } => {
            serde_json::json!({
                "kind": "regime-divergent",
                "regimeA": regime_a,
                "regimeB": regime_b,
            })
        }
    }
}

fn disagreement_report_json(
    view_a: &mneme_memory::View,
    view_b: &mneme_memory::View,
    scope_a: &mneme_core::ScopeId,
    scope_b: &mneme_core::ScopeId,
    report: &mneme_memory::DisagreementReport,
) -> serde_json::Value {
    serde_json::json!({
        "revisionA": view_a.revision().to_hex(),
        "revisionB": view_b.revision().to_hex(),
        "scopeA": scope_a.to_string(),
        "scopeB": scope_b.to_string(),
        "assertionId": report.assertion_id.to_hex(),
        "opinionA": opinion_json(&report.opinion_a),
        "opinionB": opinion_json(&report.opinion_b),
        "evidenceOnlyInA": report.evidence_only_in_a.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "evidenceOnlyInB": report.evidence_only_in_b.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "sharedEvidence": report.shared_evidence.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "classification": disagreement_kind_json(&report.classification),
    })
}
