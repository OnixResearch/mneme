//! Inspectable Hansson kernel contraction and Levi-identity belief revision
//! (`mneme memory revise --plan`).
//!
//! Strictly read-only: produces an inspectable plan without committing any
//! records or retention barriers.

/// Arguments for `mneme memory revise`.
#[derive(clap::Args)]
pub(crate) struct ReviseArgs {
    /// Workspace root directory.
    pub(crate) root: std::path::PathBuf,
    /// Scope in which to plan contraction or revision.
    #[arg(long)]
    pub(crate) scope: String,
    /// Actor attributed to the planned revision.
    #[arg(long)]
    pub(crate) actor: String,
    /// Idempotency key bound to the revision plan.
    #[arg(long)]
    pub(crate) idempotency_key: String,
    /// Explicit assertion ID to contract (`φ`). Repeat to contract multiple targets.
    #[arg(long = "contract", value_name = "ASSERTION_ID")]
    pub(crate) contract: Vec<String>,
    /// Subject entity ID of a proposed new assertion (`+φ`) under the Levi identity.
    #[arg(long)]
    pub(crate) subject: Option<String>,
    /// Predicate name of the proposed new assertion (`+φ`).
    #[arg(long)]
    pub(crate) predicate: Option<String>,
    /// String value of the proposed new assertion (`+φ`).
    #[arg(long)]
    pub(crate) value: Option<String>,
    /// Epistemic stance for the proposed assertion (`affirm` or `deny`).
    #[arg(long, default_value = "affirm")]
    pub(crate) stance: String,
    /// Declared origin for the proposed assertion.
    #[arg(long, default_value = "authored-statement")]
    pub(crate) origin: String,
    /// Optional ancestry node budget override for bounded kernel enumeration.
    #[arg(long)]
    pub(crate) max_ancestry_nodes: Option<u64>,
    /// Emit an inspectable, non-mutating revision plan (required; no silent mutation).
    #[arg(long)]
    pub(crate) plan: bool,
}

/// Execute `mneme memory revise --plan`.
pub(crate) fn run(args: ReviseArgs) -> Result<std::process::ExitCode, crate::CliError> {
    if !args.plan {
        return Err(crate::CliError::Message(
            "mneme memory revise requires --plan; belief revision never mutates silently without explicit review"
                .to_owned(),
        ));
    }
    let mut workspace = crate::open_workspace(&args.root)?;
    let request = args.into_request(&workspace)?;
    let mut retention = mneme_retention::Engine::new(&mut workspace);
    let rev_plan = retention
        .plan_revision(request)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    crate::print_json(&revision_plan_json(&rev_plan))?;
    Ok(std::process::ExitCode::SUCCESS)
}

impl ReviseArgs {
    fn into_request(
        self,
        workspace: &mneme_store::Workspace,
    ) -> Result<mneme_retention::contraction::RevisionRequest, crate::CliError> {
        let scope = crate::parse_scope_id(&self.scope)?;
        let contract_targets = parse_contract_targets(&self.contract)?;
        let proposed = parse_proposed_assertion(&self)?;
        Ok(mneme_retention::contraction::RevisionRequest {
            actor: self.actor,
            scope,
            base_revision: workspace
                .current_revision()
                .map_err(|error| crate::CliError::Message(error.to_string()))?,
            idempotency_key: self.idempotency_key,
            contract_targets,
            proposed,
            policy: crate::memorycmd::retention_policy(),
            max_ancestry_nodes: self.max_ancestry_nodes,
        })
    }
}

fn parse_contract_targets(
    targets: &[String],
) -> Result<Vec<mneme_core::RecordId>, crate::CliError> {
    let mut ids = Vec::with_capacity(targets.len());
    for text in targets {
        let id = mneme_core::RecordId::from_hex(text).map_err(record_id_error)?;
        ids.push(id);
    }
    Ok(ids)
}

fn record_id_error(message: &'static str) -> crate::CliError {
    crate::CliError::Message(message.to_owned())
}

fn parse_proposed_assertion(
    args: &ReviseArgs,
) -> Result<Option<mneme_retention::contraction::ProposedAssertionSpec>, crate::CliError> {
    match (&args.subject, &args.predicate, &args.value) {
        (None, None, None) => Ok(None),
        (Some(subject_hex), Some(predicate), Some(value)) => {
            let subject = mneme_core::RecordId::from_hex(subject_hex).map_err(record_id_error)?;
            let stance = parse_stance(&args.stance)?;
            let origin = mneme_core::Origin::parse(&args.origin).ok_or_else(|| {
                crate::CliError::Message(format!("unknown assertion origin {:?}", args.origin))
            })?;
            Ok(Some(mneme_retention::contraction::ProposedAssertionSpec {
                subject,
                predicate: predicate.clone(),
                value: mneme_core::Value::string(value.clone()),
                stance,
                origin,
            }))
        }
        _ => Err(crate::CliError::Message(
            "proposed Levi-identity assertion requires all of --subject, --predicate, and --value"
                .to_owned(),
        )),
    }
}

fn parse_stance(text: &str) -> Result<mneme_memory::Stance, crate::CliError> {
    match text {
        "affirm" => Ok(mneme_memory::Stance::Affirm),
        "deny" => Ok(mneme_memory::Stance::Deny),
        other => Err(crate::CliError::Message(format!(
            "unsupported revision stance {other:?}; expected 'affirm' or 'deny'"
        ))),
    }
}

pub(crate) fn kernel_report_json(
    report: &mneme_retention::contraction::KernelReport,
) -> serde_json::Value {
    serde_json::json!({
        "target": report.target.map(|id| id.to_hex()),
        "kernels": report.kernels.iter().map(|kernel| {
            kernel.iter().map(|id| id.to_hex()).collect::<Vec<_>>()
        }).collect::<Vec<_>>(),
        "incisedPremises": report.incised_premises.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "entrenchment": report.entrenchment.iter().map(|entry| serde_json::json!({
            "recordId": entry.record_id.to_hex(),
            "origin": origin_tier_name(entry.origin),
            "rootCount": entry.root_count,
            "incised": entry.incised,
        })).collect::<Vec<_>>(),
        "survivingDerivations": report.surviving_derivations.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "visitedNodes": report.visited_nodes,
    })
}

fn revision_plan_json(rev_plan: &mneme_retention::contraction::RevisionPlan) -> serde_json::Value {
    serde_json::json!({
        "mode": "plan-only",
        "committed": false,
        "operationId": rev_plan.plan.operation_id,
        "operationKind": rev_plan.plan.commit.operation_kind,
        "policyVersion": rev_plan.plan.request.policy.version,
        "baseRevision": rev_plan.plan.request.base_revision.to_hex(),
        "generation": rev_plan.plan.generation,
        "conflictingAssertions": rev_plan.conflicting_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "kernels": rev_plan.report.kernels.iter().map(|kernel| {
            kernel.iter().map(|id| id.to_hex()).collect::<Vec<_>>()
        }).collect::<Vec<_>>(),
        "incisedPremises": rev_plan.report.incised_premises.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "entrenchment": rev_plan.report.entrenchment.iter().map(|entry| serde_json::json!({
            "recordId": entry.record_id.to_hex(),
            "origin": origin_tier_name(entry.origin),
            "rootCount": entry.root_count,
            "incised": entry.incised,
        })).collect::<Vec<_>>(),
        "retractedAssertions": rev_plan.plan.retracted_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "invalidatedDerivations": rev_plan.plan.invalidated_derivations.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "survivingDerivations": rev_plan.report.surviving_derivations.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "survivingAssertions": rev_plan.plan.surviving_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "visitedNodes": rev_plan.report.visited_nodes,
        "proposedAssertion": proposed_assertion_json(rev_plan.proposed.as_ref()),
        "retainedMetadata": rev_plan.plan.retained_metadata,
        "limitations": rev_plan.plan.limitations,
    })
}

fn proposed_assertion_json(
    spec: Option<&mneme_retention::contraction::ProposedAssertionSpec>,
) -> Option<serde_json::Value> {
    spec.map(|spec| {
        serde_json::json!({
            "subject": spec.subject.to_hex(),
            "predicate": spec.predicate,
            "value": mneme_core::encode_value(&spec.value),
            "stance": stance_name(spec.stance),
            "origin": spec.origin.symbol(),
        })
    })
}

fn origin_tier_name(tier: mneme_kernel::contraction::OriginTier) -> &'static str {
    if matches!(tier, mneme_kernel::contraction::OriginTier::ModelExtraction) {
        "model-extraction"
    } else if matches!(tier, mneme_kernel::contraction::OriginTier::Imported) {
        "imported"
    } else {
        "authored"
    }
}

fn stance_name(stance: mneme_memory::Stance) -> &'static str {
    match stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    }
}
