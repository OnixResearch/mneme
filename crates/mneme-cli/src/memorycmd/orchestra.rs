//! Strictly read-only, proposed-only VADAOrchestra neuro-symbolic workflow
//! planning (`#106`).
//!
//! Evaluates a declarative [`mneme_datalog::orchestra::WorkflowSpec`] JSON
//! document against the workspace's scoped Datalog facts, canonical claim
//! lifecycles, and [`mneme_datalog::RegimeStatus`] validity envelopes via
//! [`mneme_datalog::orchestra::plan_workflow`], printing a deterministic
//! [`mneme_datalog::orchestra::OrchestraPlan`] JSON payload with exact
//! provenance witness record IDs.

pub(crate) const SCHEMA: &str = "mneme.memory-orchestra.v1";

const MAX_SPEC_FILE_BYTES: u64 = 4 * 1024 * 1024;
const MAX_WORLD_STATE_FILE_BYTES: u64 = 1024 * 1024;
const ORCHESTRA_BUNDLE_ID: &str = "mneme-orchestra-base";
const ORCHESTRA_BUNDLE_VERSION: &str = "1";
const ORCHESTRA_SCHEMA_VERSION: u32 = 1;
const ARITY_BINARY: usize = 2;
const ARITY_TERNARY: usize = 3;
const ARITY_QUATERNARY: usize = 4;
const ARITY_VERDICT: usize = 6;

/// CLI options for `mneme memory orchestra`.
#[derive(clap::Args)]
pub(crate) struct OrchestraArgs {
    /// Workspace root directory.
    #[arg(long, alias = "root")]
    workspace: std::path::PathBuf,
    /// Scope to inspect (`class:local`).
    #[arg(long)]
    scope: String,
    /// Path to a declarative `WorkflowSpec` JSON file.
    #[arg(long)]
    spec: std::path::PathBuf,
    /// Optional workspace revision hex to pin; defaults to the current head.
    #[arg(long)]
    revision: Option<String>,
    /// Maximum admitted steps per plan (`1..=1_024`).
    #[arg(long, default_value_t = mneme_datalog::orchestra::DEFAULT_MAX_ADMITTED_STEPS)]
    max_steps: u32,
    /// Maximum cumulative resource cost units (`0..=10_000_000`).
    #[arg(long, default_value_t = mneme_datalog::orchestra::DEFAULT_MAX_TOTAL_COST_UNITS)]
    max_cost: u64,
    /// Minimum Value-of-Information threshold in ppm (`0..=1_000_000`).
    #[arg(long, default_value_t = mneme_datalog::orchestra::DEFAULT_MIN_VOI_PPM)]
    min_voi_ppm: u64,
    /// Optional JSON file supplying world-state regime fact overrides (`{ "<key>": <RegimeValue> }`).
    #[arg(long)]
    world_state_json: Option<std::path::PathBuf>,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkflowSpecInput {
    id: String,
    #[serde(default = "default_workflow_version")]
    version: String,
    steps: Vec<WorkflowStepInput>,
}

fn default_workflow_version() -> String {
    ORCHESTRA_BUNDLE_VERSION.to_owned()
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkflowStepInput {
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    priority: i64,
    #[serde(default, alias = "voiPpm")]
    voi_ppm: u64,
    #[serde(default, alias = "costUnits")]
    cost_units: u64,
    #[serde(default)]
    guards: Vec<StepGuardInput>,
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
enum GuardKindInput {
    #[serde(alias = "requires_predicate")]
    RequiresPredicate,
    #[serde(alias = "forbids_predicate")]
    ForbidsPredicate,
    #[serde(alias = "requires_current_regime")]
    RequiresCurrentRegime,
    #[serde(alias = "requires_accepted_claim")]
    RequiresAcceptedClaim,
    #[serde(alias = "depends_on_step")]
    DependsOnStep,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StepGuardInput {
    kind: GuardKindInput,
    predicate: Option<String>,
    #[serde(default)]
    terms: Option<Vec<Option<TermValueInput>>>,
    #[serde(default, alias = "minEpistemic")]
    min_epistemic: Option<EpistemicStatusInput>,
    envelope: Option<mneme_datalog::ValidityEnvelope>,
    #[serde(alias = "claimId")]
    claim_id: Option<String>,
    #[serde(alias = "stepId")]
    step_id: Option<String>,
}

#[derive(Clone, Copy, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
enum EpistemicStatusInput {
    Rejected,
    Proposed,
    #[default]
    Accepted,
}

impl EpistemicStatusInput {
    const fn to_epistemic(self) -> mneme_datalog::EpistemicStatus {
        match self {
            Self::Rejected => mneme_datalog::EpistemicStatus::Rejected,
            Self::Proposed => mneme_datalog::EpistemicStatus::Proposed,
            Self::Accepted => mneme_datalog::EpistemicStatus::Accepted,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum TermValueInput {
    Tagged(TaggedTermValue),
    Bool(bool),
    Integer(i64),
    String(String),
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "kebab-case")]
enum TaggedTermValue {
    Symbol(String),
    String(String),
    Integer(i64),
    Bool(bool),
    #[serde(alias = "record_id")]
    RecordId(String),
}

impl TermValueInput {
    fn into_core_value(self) -> Result<mneme_core::Value, crate::CliError> {
        match self {
            Self::Bool(flag) => Ok(mneme_core::Value::Boolean(flag)),
            Self::Integer(num) => Ok(mneme_core::Value::integer(num)),
            Self::String(text) => Ok(mneme_core::Value::string(text)),
            Self::Tagged(TaggedTermValue::Symbol(sym)) => Ok(mneme_core::Value::symbol(sym)),
            Self::Tagged(TaggedTermValue::String(text)) => Ok(mneme_core::Value::string(text)),
            Self::Tagged(TaggedTermValue::Integer(num)) => Ok(mneme_core::Value::integer(num)),
            Self::Tagged(TaggedTermValue::Bool(flag)) => Ok(mneme_core::Value::Boolean(flag)),
            Self::Tagged(TaggedTermValue::RecordId(hex)) => {
                let id = mneme_core::RecordId::from_hex(&hex).map_err(|message| {
                    crate::CliError::Message(format!("invalid record-id term {hex:?}: {message}"))
                })?;
                Ok(id.to_value())
            }
        }
    }
}

/// Execute `mneme memory orchestra` strictly read-only and proposed-only.
pub(crate) fn run(args: OrchestraArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let _is_json = args.json;
    let scope = crate::parse_scope_id(&args.scope)?;
    let spec = load_workflow_spec(&args.spec)?;
    let budget = build_budget(&args)?;

    let mut workspace =
        mneme_store::Workspace::open_read_only(&args.workspace, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let revision = resolve_revision(&workspace, args.revision.as_deref())?;
    let access = mneme_memory::Access::Scopes(std::collections::BTreeSet::from([scope.clone()]));
    let view = mneme_memory::scoped_view_at_for_scope(&workspace, revision, &scope, None, &access)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let build = build_read_only_projection(&mut workspace, &scope, revision, access)?;
    let mut context =
        mneme_datalog::orchestra::OrchestraContext::from_build_and_view(&build, &view);

    if let Some(path) = args.world_state_json.as_deref() {
        let overrides = load_world_state_overrides(path)?;
        context.world_state.extend(overrides);
    }

    let plan = mneme_datalog::orchestra::plan_workflow(&spec, &context, budget)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    debug_assert_eq!(plan.status, mneme_datalog::EpistemicStatus::Proposed);
    debug_assert!(
        plan.steps
            .iter()
            .all(|step| step.epistemic == mneme_datalog::EpistemicStatus::Proposed)
    );

    let output = plan_json(&view, &scope, &budget, &context, &plan);
    crate::print_json(&output)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn build_budget(
    args: &OrchestraArgs,
) -> Result<mneme_datalog::orchestra::OrchestraBudget, crate::CliError> {
    let budget = mneme_datalog::orchestra::OrchestraBudget {
        max_admitted_steps: args.max_steps,
        max_total_cost_units: args.max_cost,
        min_voi_ppm: args.min_voi_ppm,
    };
    budget
        .validate()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(budget)
}

fn resolve_revision(
    workspace: &mneme_store::Workspace,
    explicit: Option<&str>,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    match explicit {
        Some(hex) => mneme_core::WorkspaceRevisionId::from_hex(hex)
            .map_err(|message| crate::CliError::Message(format!("--revision {hex:?}: {message}"))),
        None => workspace
            .current_revision()
            .map_err(|error| crate::CliError::Message(error.to_string())),
    }
}

fn build_read_only_projection(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    access: mneme_memory::Access,
) -> Result<mneme_datalog::Build, crate::CliError> {
    let bundle = base_orchestra_bundle();
    mneme_datalog::Service::new(workspace)
        .build(mneme_datalog::BuildRequest {
            actor: "mneme-cli-orchestra".to_owned(),
            scope: scope.clone(),
            revision,
            bundle,
            limits: mneme_datalog::Limits::default(),
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access,
            at: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn base_orchestra_bundle() -> mneme_datalog::RuleBundle {
    let mut base_predicates = std::collections::BTreeMap::new();
    base_predicates.insert("entity".to_owned(), ARITY_TERNARY);
    base_predicates.insert("relation".to_owned(), ARITY_TERNARY);
    base_predicates.insert("assertion".to_owned(), ARITY_QUATERNARY);
    base_predicates.insert("denial".to_owned(), ARITY_QUATERNARY);
    base_predicates.insert("hypothesis".to_owned(), ARITY_QUATERNARY);
    base_predicates.insert("evidence".to_owned(), ARITY_BINARY);
    base_predicates.insert("challenge".to_owned(), ARITY_BINARY);
    base_predicates.insert("document".to_owned(), ARITY_TERNARY);
    base_predicates.insert("derivation".to_owned(), ARITY_BINARY);
    base_predicates.insert("source".to_owned(), ARITY_TERNARY);
    base_predicates.insert("verdict".to_owned(), ARITY_VERDICT);
    base_predicates.insert("playbook".to_owned(), ARITY_TERNARY);

    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: ORCHESTRA_BUNDLE_ID.to_owned(),
        version: ORCHESTRA_BUNDLE_VERSION.to_owned(),
        schema_version: ORCHESTRA_SCHEMA_VERSION,
        base_predicates,
        complete_predicates: std::collections::BTreeSet::new(),
        rules: Vec::new(),
    })
}

fn load_workflow_spec(
    path: &std::path::Path,
) -> Result<mneme_datalog::orchestra::WorkflowSpec, crate::CliError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    if metadata.len() > MAX_SPEC_FILE_BYTES {
        return Err(crate::CliError::Message(format!(
            "--spec exceeds {MAX_SPEC_FILE_BYTES} byte limit"
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    let input: WorkflowSpecInput = serde_json::from_str(&text)
        .map_err(|error| crate::CliError::Message(format!("parse --spec: {error}")))?;
    let mut steps = Vec::with_capacity(input.steps.len());
    for step in input.steps {
        let label = if step.label.trim().is_empty() {
            step.id.clone()
        } else {
            step.label
        };
        let mut guards = Vec::with_capacity(step.guards.len());
        for guard in step.guards {
            guards.push(convert_guard(guard)?);
        }
        steps.push(mneme_datalog::orchestra::WorkflowStep::new(
            step.id,
            label,
            step.priority,
            step.voi_ppm,
            step.cost_units,
            guards,
        ));
    }
    Ok(mneme_datalog::orchestra::WorkflowSpec::new(
        input.id,
        input.version,
        steps,
    ))
}

fn convert_guard(
    guard: StepGuardInput,
) -> Result<mneme_datalog::orchestra::StepGuard, crate::CliError> {
    match guard.kind {
        GuardKindInput::RequiresPredicate => {
            if guard.envelope.is_some() || guard.claim_id.is_some() || guard.step_id.is_some() {
                return Err(crate::CliError::Message(
                    "requires-predicate guard accepts only predicate, terms, and min_epistemic"
                        .to_owned(),
                ));
            }
            let predicate = guard.predicate.ok_or_else(|| {
                crate::CliError::Message("requires-predicate guard missing predicate".to_owned())
            })?;
            let terms = convert_terms(guard.terms.unwrap_or_default())?;
            let min_epistemic = guard.min_epistemic.unwrap_or_default().to_epistemic();
            Ok(mneme_datalog::orchestra::StepGuard::RequiresPredicate {
                predicate,
                terms,
                min_epistemic,
            })
        }
        GuardKindInput::ForbidsPredicate => {
            if guard.min_epistemic.is_some()
                || guard.envelope.is_some()
                || guard.claim_id.is_some()
                || guard.step_id.is_some()
            {
                return Err(crate::CliError::Message(
                    "forbids-predicate guard accepts only predicate and terms".to_owned(),
                ));
            }
            let predicate = guard.predicate.ok_or_else(|| {
                crate::CliError::Message("forbids-predicate guard missing predicate".to_owned())
            })?;
            let terms = convert_terms(guard.terms.unwrap_or_default())?;
            Ok(mneme_datalog::orchestra::StepGuard::ForbidsPredicate { predicate, terms })
        }
        GuardKindInput::RequiresCurrentRegime => {
            if guard.predicate.is_some()
                || guard.terms.is_some()
                || guard.min_epistemic.is_some()
                || guard.claim_id.is_some()
                || guard.step_id.is_some()
            {
                return Err(crate::CliError::Message(
                    "requires-current-regime guard accepts only envelope".to_owned(),
                ));
            }
            let envelope = guard.envelope.ok_or_else(|| {
                crate::CliError::Message(
                    "requires-current-regime guard missing envelope".to_owned(),
                )
            })?;
            Ok(mneme_datalog::orchestra::StepGuard::RequiresCurrentRegime { envelope })
        }
        GuardKindInput::RequiresAcceptedClaim => {
            if guard.predicate.is_some()
                || guard.terms.is_some()
                || guard.min_epistemic.is_some()
                || guard.envelope.is_some()
                || guard.step_id.is_some()
            {
                return Err(crate::CliError::Message(
                    "requires-accepted-claim guard accepts only claim_id".to_owned(),
                ));
            }
            let claim_id = guard.claim_id.ok_or_else(|| {
                crate::CliError::Message(
                    "requires-accepted-claim guard missing claim_id".to_owned(),
                )
            })?;
            let parsed = mneme_core::RecordId::from_hex(&claim_id).map_err(|message| {
                crate::CliError::Message(format!(
                    "invalid claim_id {claim_id:?} in requires-accepted-claim guard: {message}"
                ))
            })?;
            Ok(mneme_datalog::orchestra::StepGuard::RequiresAcceptedClaim { claim_id: parsed })
        }
        GuardKindInput::DependsOnStep => {
            if guard.predicate.is_some()
                || guard.terms.is_some()
                || guard.min_epistemic.is_some()
                || guard.envelope.is_some()
                || guard.claim_id.is_some()
            {
                return Err(crate::CliError::Message(
                    "depends-on-step guard accepts only step_id".to_owned(),
                ));
            }
            let step_id = guard.step_id.ok_or_else(|| {
                crate::CliError::Message("depends-on-step guard missing step_id".to_owned())
            })?;
            Ok(mneme_datalog::orchestra::StepGuard::DependsOnStep { step_id })
        }
    }
}

fn convert_terms(
    terms: Vec<Option<TermValueInput>>,
) -> Result<Vec<Option<mneme_core::Value>>, crate::CliError> {
    let mut converted = Vec::with_capacity(terms.len());
    for term in terms {
        converted.push(term.map(TermValueInput::into_core_value).transpose()?);
    }
    Ok(converted)
}

fn load_world_state_overrides(
    path: &std::path::Path,
) -> Result<std::collections::BTreeMap<String, mneme_datalog::RegimeValue>, crate::CliError> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    if metadata.len() > MAX_WORLD_STATE_FILE_BYTES {
        return Err(crate::CliError::Message(format!(
            "--world-state-json exceeds {MAX_WORLD_STATE_FILE_BYTES} byte limit"
        )));
    }
    let text = std::fs::read_to_string(path)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|error| crate::CliError::Message(format!("parse --world-state-json: {error}")))
}

fn plan_json(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    budget: &mneme_datalog::orchestra::OrchestraBudget,
    context: &mneme_datalog::orchestra::OrchestraContext,
    plan: &mneme_datalog::orchestra::OrchestraPlan,
) -> serde_json::Value {
    let witness_records: Vec<String> = plan
        .witness_records
        .iter()
        .copied()
        .map(mneme_core::RecordId::to_hex)
        .collect();
    serde_json::json!({
        "schema": SCHEMA,
        "readOnly": true,
        "proposedOnly": true,
        "scope": scope.to_string(),
        "revision": view.revision().to_hex(),
        "eligibilityGeneration": view.snapshot().eligibility_generation,
        "workflowId": plan.workflow_id,
        "workflowVersion": plan.workflow_version,
        "status": plan.status.name(),
        "executionOrder": plan.execution_order,
        "admittedCount": plan.admitted_count,
        "totalCostUnits": plan.total_cost_units,
        "budget": {
            "maxAdmittedSteps": budget.max_admitted_steps,
            "maxTotalCostUnits": budget.max_total_cost_units,
            "minVoiPpm": budget.min_voi_ppm,
        },
        "worldState": context.world_state,
        "witnessRecords": witness_records,
        "steps": plan.steps.iter().map(planned_step_json).collect::<Vec<_>>(),
    })
}

fn planned_step_json(step: &mneme_datalog::orchestra::PlannedStep) -> serde_json::Value {
    let witnesses: Vec<String> = step
        .witness_records
        .iter()
        .copied()
        .map(mneme_core::RecordId::to_hex)
        .collect();
    serde_json::json!({
        "stepId": step.step_id,
        "label": step.label,
        "priority": step.priority,
        "voiPpm": step.voi_ppm,
        "costUnits": step.cost_units,
        "epistemic": step.epistemic.name(),
        "decision": decision_json(&step.decision),
        "witnessRecords": witnesses,
    })
}

fn decision_json(decision: &mneme_datalog::orchestra::StepDecision) -> serde_json::Value {
    match decision {
        mneme_datalog::orchestra::StepDecision::Admitted => serde_json::json!({
            "kind": "admitted",
        }),
        mneme_datalog::orchestra::StepDecision::Deferred { reason } => serde_json::json!({
            "kind": "deferred",
            "reason": reason,
        }),
        mneme_datalog::orchestra::StepDecision::BlockedByRegimeDrift { status } => {
            serde_json::json!({
                "kind": "blocked-by-regime-drift",
                "regimeStatus": status,
            })
        }
        mneme_datalog::orchestra::StepDecision::BlockedByUnsatisfiedGuard { reasons } => {
            serde_json::json!({
                "kind": "blocked-by-unsatisfied-guard",
                "reasons": reasons,
            })
        }
        mneme_datalog::orchestra::StepDecision::BudgetExhausted {
            required_cost_units,
            remaining_cost_units,
        } => serde_json::json!({
            "kind": "budget-exhausted",
            "requiredCostUnits": required_cost_units,
            "remainingCostUnits": remaining_cost_units,
        }),
    }
}
