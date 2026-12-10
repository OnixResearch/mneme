//! Engine inspection commands: explanations, beliefs, conflicts, and lineage.

pub(crate) mod abduce;
pub(crate) mod epistemiccal;
pub(crate) mod epistemicplan;
pub(crate) mod epistemicregime;
pub(crate) mod induce;
pub(crate) mod oracleexport;
pub(crate) mod orchestra;
pub(crate) mod retrievability;
pub(crate) mod treenav;

/// Execute one memory inspection command.
pub(crate) fn run(command: crate::MemoryCmd) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        crate::MemoryCmd::ImportAuthenticated(args) => crate::authimportcmd::run(args),
        crate::MemoryCmd::Explain(args) => run_explain(args),
        crate::MemoryCmd::Beliefs(args) => run_beliefs(args),
        crate::MemoryCmd::Diff(args) => run_diff(args),
        crate::MemoryCmd::Conflicts { root, scope, at } => run_conflicts(root, scope, at),
        crate::MemoryCmd::Corroboration { root, assertion } => run_corroboration(root, assertion),
        crate::MemoryCmd::Revisions { root, record } => run_revisions(root, record),
        crate::MemoryCmd::Retain(args) => run_retain(args),
        crate::MemoryCmd::Revise(args) => crate::revisecmd::run(args),
        crate::MemoryCmd::RetentionStatus { root, operation } => run_status(root, operation),
        crate::MemoryCmd::RetentionResume { root, operation } => run_resume(root, operation),
        crate::MemoryCmd::RetentionCancel { root, operation } => run_cancel(root, operation),
        crate::MemoryCmd::Audit { root, operation } => run_audit(root, operation),
        crate::MemoryCmd::Query {
            root,
            options,
            limits,
        } => crate::datalogcmd::run(root, options, &limits),
        crate::MemoryCmd::ExplainMissing {
            root,
            options,
            limits,
        } => crate::datalogcmd::run_explain_missing(root, options, &limits),
        crate::MemoryCmd::Eclasses {
            root,
            options,
            limits,
        } => crate::datalogcmd::run_eclasses(root, options, &limits),
        crate::MemoryCmd::Extract {
            root,
            options,
            limits,
        } => crate::datalogcmd::run_extract(root, options, &limits),
        crate::MemoryCmd::Consolidate {
            root,
            options,
            limits,
        } => crate::consolidatecmd::run(root, options, &limits),
        crate::MemoryCmd::Prove(args) => crate::prologcmd::run(args),
        crate::MemoryCmd::Serve(args) => crate::federationcmd::run_serve(args),
        crate::MemoryCmd::DiscoverRelations {
            root,
            options,
            limits,
        } => crate::relationscmd::run(root, options, &limits),
        crate::MemoryCmd::WorkspaceQuery { root, options } => {
            crate::gwcmd::run_workspace_query(root, options)
        }
        crate::MemoryCmd::ProposeConsolidation { root, options } => {
            crate::gwcmd::run_propose_consolidation(root, options)
        }
        crate::MemoryCmd::ReviewConsolidation { root, options } => {
            crate::gwcmd::run_review_consolidation(root, options)
        }
        crate::MemoryCmd::ExportOracleVerdicts(args) => oracleexport::run(args),
        crate::MemoryCmd::Recall(args) => run_recall(args),
        crate::MemoryCmd::TreeNav(args) => treenav::run(args),
        crate::MemoryCmd::AbduceAxioms(args) => abduce::run(args),
        crate::MemoryCmd::InduceRules(args) => induce::run(args),
        crate::MemoryCmd::Lineage(args) => epistemiccal::run_lineage(args),
        crate::MemoryCmd::Calibration(args) => epistemiccal::run_calibration(args),
        crate::MemoryCmd::RegimeStatus(args) => epistemicregime::run_regime_status(args),
        crate::MemoryCmd::CheckBounds(args) => epistemicregime::run_check_bounds(args),
        crate::MemoryCmd::PlanExperiments(args) => epistemicplan::run_plan_experiments(args),
        crate::MemoryCmd::CausalAudit(args) => epistemicregime::run_causal_audit(args),
        crate::MemoryCmd::DecomposeDisagreement(args) => {
            epistemicplan::run_decompose_disagreement(args)
        }
        crate::MemoryCmd::Retrievability(args) => retrievability::run(args),
        crate::MemoryCmd::Orchestra(args) => orchestra::run(args),
    }
}

#[derive(clap::Args)]
pub(crate) struct ExplainArgs {
    root: std::path::PathBuf,
    assertion: String,
    #[arg(long, default_value_t = 64)]
    max_nodes: usize,
    #[arg(long, default_value_t = 4096)]
    max_excerpt_bytes: usize,
    /// Emit structured JSON output (default format).
    #[arg(long)]
    json: bool,
}

pub(crate) fn run_explain(args: ExplainArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let ExplainArgs {
        root,
        assertion,
        max_nodes,
        max_excerpt_bytes,
        json: _json,
    } = args;
    let policy = mneme_memory::Policy {
        max_explanation_nodes: max_nodes,
        max_excerpt_bytes,
    };
    let mut workspace = open(&root)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let assertion = parse_record(&assertion)?;
    let explanation = memory.explain(assertion, policy).map_err(memory_error)?;
    print(&explanation_json(&explanation))
}

fn explanation_json(explanation: &mneme_memory::Explanation) -> serde_json::Value {
    serde_json::json!({
        "workspaceRevision": explanation.workspace_revision.to_hex(),
        "assertion": assertion_json(&explanation.assertion),
        "decisions": explanation.decisions.iter().map(|decision| serde_json::json!({
            "recordId": decision.record.record_id.to_hex(),
            "kind": decision.decision_kind.name(),
            "actor": decision.actor,
            "policy": decision.policy,
            "outcome": decision.outcome,
            "rationale": decision.rationale,
            "inputRevision": decision.input_revision.to_hex(),
        })).collect::<Vec<_>>(),
        "evidence": explanation.evidence.iter().map(evidence_json).collect::<Vec<_>>(),
        "derivations": explanation.derivations.iter().map(|alternative| serde_json::json!({
            "recordId": alternative.derivation.to_hex(),
            "ruleId": alternative.rule_id,
            "ruleVersion": alternative.rule_version,
            "eligible": alternative.eligible,
            "reasons": alternative.reasons,
        })).collect::<Vec<_>>(),
        "minimalSupports": explanation.minimal_supports.iter().map(|set| {
            set.iter().map(|id| id.to_hex()).collect::<Vec<_>>()
        }).collect::<Vec<_>>(),
        "argumentation": verdict_json(&explanation.argumentation),
        "opinion": serde_json::json!({
            "b": explanation.opinion.b(),
            "d": explanation.opinion.d(),
            "u": explanation.opinion.u(),
            "a": explanation.opinion.a(),
            "conflict": explanation.opinion.conflict(),
            "expectedProbability": explanation.opinion.expected_probability(),
        }),
        "corroboration": corroboration_json(&explanation.corroboration),
        "truncated": explanation.truncated,
        "visitedNodes": explanation.visited_nodes,
        "inaccessibleDecisions": explanation.inaccessible_decisions,
    })
}

#[derive(clap::Args)]
pub(crate) struct BeliefArgs {
    root: std::path::PathBuf,
    #[arg(long)]
    scope: String,
    #[arg(long)]
    at: String,
    #[command(flatten)]
    filter: BeliefFilter,
    /// Evaluation layer: `certain` (accepted only) or `shadow` (accepted + proposed overlay).
    #[arg(long, value_enum, default_value_t = crate::checkcmd::LayerArg::Certain)]
    layer: crate::checkcmd::LayerArg,
}

fn run_beliefs(args: BeliefArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&args.root)?;
    let belief = belief_view(&args.scope, &args.at, args.filter)?;
    let layer = args.layer.to_memory_layer();
    // One view produces both the beliefs and the revision they are labelled
    // with, so a commit landing mid-command cannot pair old beliefs with the
    // newer revision.
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;
    print(&belief_document(&view, &belief, layer)?)
}

fn belief_document(
    view: &mneme_memory::View,
    belief: &mneme_memory::BeliefView,
    layer: mneme_memory::QueryLayer,
) -> Result<serde_json::Value, crate::CliError> {
    let beliefs = view
        .current_beliefs_in_layer(belief, layer)
        .map_err(memory_error)?;
    let belief_items: Vec<serde_json::Value> = beliefs
        .iter()
        .map(|(assertion, item_layer)| layered_assertion_json(assertion, item_layer.name()))
        .collect();
    Ok(serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": belief.scope.to_string(),
        "at": belief.at.to_rfc3339(),
        "layer": layer.name(),
        "beliefs": belief_items,
    }))
}

fn layered_assertion_json(
    assertion: &mneme_memory::AssertionView,
    layer: &str,
) -> serde_json::Value {
    let mut value = assertion_json(assertion);
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "layer".to_owned(),
            serde_json::Value::String(layer.to_owned()),
        );
    }
    value
}

#[derive(clap::Args)]
pub(crate) struct DiffArgs {
    root: std::path::PathBuf,
    #[arg(long)]
    scope: String,
    /// Cut instant at which slot status (`Active` / `Dead` / `Absent`) is evaluated.
    #[arg(long)]
    at: String,
    /// Earlier workspace revision hex (defaults to current revision).
    #[arg(long)]
    from: Option<String>,
    /// Later workspace revision hex (defaults to current revision).
    #[arg(long)]
    to: Option<String>,
    /// Optional half-open valid-time window start (defaults to `-∞`).
    #[arg(long)]
    start: Option<String>,
    /// Optional half-open valid-time window end (defaults to `+∞`).
    #[arg(long)]
    end: Option<String>,
    /// Evaluation layer: `certain` (accepted only) or `shadow` (accepted + proposed overlay).
    #[arg(long, value_enum, default_value_t = crate::checkcmd::LayerArg::Certain)]
    layer: crate::checkcmd::LayerArg,
    /// Optional explicit `<subject_hex>:<predicate>` slots to classify as `Active` / `Dead` / `Absent`.
    #[arg(long = "slot", value_name = "SUBJECT_HEX:PREDICATE")]
    slots: Vec<String>,
}

struct HistoryWindow {
    before: mneme_core::WorkspaceRevisionId,
    after: mneme_core::WorkspaceRevisionId,
    valid_time: mneme_kernel::temporal::Period,
}

fn run_diff(args: DiffArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let workspace = open_diff_workspace(&args.root)?;
    let scope = parse_scope(&args.scope)?;
    let at = parse_diff_time(&args.at)?;
    let window = history_window(&workspace, &args)?;
    let request = mneme_memory::SlotDiffRequest {
        scope,
        at,
        layer: args.layer.to_memory_layer(),
        slots: parse_slot_specs(args.slots)?,
    };
    print(&diff_at_window(&workspace, window, &request)?)
}

fn diff_at_window(
    workspace: &mneme_store::Workspace,
    window: HistoryWindow,
    request: &mneme_memory::SlotDiffRequest,
) -> Result<serde_json::Value, crate::CliError> {
    let before = load_view_at(workspace, window.before)?;
    let after = load_view_at(workspace, window.after)?;
    diff_document(&before, &after, window.valid_time, request)
}

fn open_diff_workspace(path: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(
        path,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(store_error)
}

fn history_window(
    workspace: &mneme_store::Workspace,
    args: &DiffArgs,
) -> Result<HistoryWindow, crate::CliError> {
    let head = workspace.current_revision().map_err(store_error)?;
    Ok(HistoryWindow {
        before: revision_or_head(args.from.as_deref(), head)?,
        after: revision_or_head(args.to.as_deref(), head)?,
        valid_time: mneme_kernel::temporal::Period {
            start: optional_time_bound(args.start.as_deref(), mneme_kernel::temporal::NEG_INF)?,
            stop: optional_time_bound(args.end.as_deref(), mneme_kernel::temporal::POS_INF)?,
        },
    })
}

fn revision_or_head(
    revision: Option<&str>,
    head: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    match revision {
        Some(hex) => mneme_core::WorkspaceRevisionId::from_hex(hex)
            .map_err(|message| crate::CliError::Message(message.to_owned())),
        None => Ok(head),
    }
}

fn parse_diff_time(value: &str) -> Result<mneme_core::Timestamp, crate::CliError> {
    mneme_core::Timestamp::parse(value)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn optional_time_bound(value: Option<&str>, unbounded: i128) -> Result<i128, crate::CliError> {
    match value {
        Some(text) => Ok(i128::from(parse_diff_time(text)?.nanos())),
        None => Ok(unbounded),
    }
}

fn diff_document(
    before: &mneme_memory::View,
    after: &mneme_memory::View,
    valid_time: mneme_kernel::temporal::Period,
    request: &mneme_memory::SlotDiffRequest,
) -> Result<serde_json::Value, crate::CliError> {
    let diff =
        mneme_memory::View::bitemporal_diff_in_layer(before, after, valid_time, request.layer)
            .map_err(memory_error)?;
    let filtered_slots = if request.slots.is_empty() {
        None
    } else {
        Some(mneme_memory::View::slot_diff(before, after, request).map_err(memory_error)?)
    };
    let queried_slots = filtered_slots.as_deref().unwrap_or(diff.slots.as_slice());
    Ok(bitemporal_diff_json(
        &diff,
        &request.scope,
        request.at,
        queried_slots,
    ))
}

pub(crate) fn load_view_at(
    workspace: &mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_memory::View, crate::CliError> {
    let snapshot = workspace.snapshot_at(revision, None).map_err(store_error)?;
    let context = mneme_memory::view_context(workspace, &snapshot).map_err(memory_error)?;
    let suppressions = workspace.active_suppressions().map_err(store_error)?;
    Ok(mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::Operator))
}

fn parse_slot_specs(
    raw: Vec<String>,
) -> Result<Vec<(mneme_core::RecordId, String)>, crate::CliError> {
    let mut out = Vec::with_capacity(raw.len());
    for mut entry in raw {
        let (subject, predicate_offset) = parse_slot(&entry)?;
        drop(entry.drain(..predicate_offset));
        out.push((subject, entry));
    }
    Ok(out)
}

fn parse_slot(entry: &str) -> Result<(mneme_core::RecordId, usize), crate::CliError> {
    let Some((subject_hex, predicate)) = entry.split_once(':') else {
        return Err(crate::CliError::Message(format!(
            "invalid --slot `{entry}`: expected `<subject_hex>:<predicate>`"
        )));
    };
    let subject = parse_record(subject_hex)?;
    if predicate.trim().is_empty() {
        return Err(crate::CliError::Message(format!(
            "invalid --slot `{entry}`: predicate must not be empty"
        )));
    }
    Ok((subject, entry.len().saturating_sub(predicate.len())))
}

pub(crate) fn verdict_json(verdict: &mneme_memory::ArgumentationVerdict) -> serde_json::Value {
    serde_json::json!({
        "status": verdict.status.name(),
        "rounds": verdict.rounds,
        "truncated": verdict.is_truncated,
        "defeats": verdict.defeats.iter().map(|reason| serde_json::json!({
            "kind": reason.kind.name(),
            "attacker": reason.attacker.to_hex(),
            "target": reason.target.to_hex(),
            "symmetric": reason.is_symmetric,
        })).collect::<Vec<_>>(),
    })
}

pub(crate) fn slot_status_json(status: &mneme_memory::SlotStatus) -> serde_json::Value {
    match status {
        mneme_memory::SlotStatus::Active {
            assertion_id,
            value,
            layer,
            verdict,
        } => serde_json::json!({
            "status": "active",
            "assertionId": assertion_id.to_hex(),
            "value": mneme_core::encode_value(value),
            "layer": layer.name(),
            "verdict": verdict_json(verdict),
        }),
        mneme_memory::SlotStatus::Dead {
            assertion_id,
            value,
            reason,
            since_rev,
        } => serde_json::json!({
            "status": "dead",
            "assertionId": assertion_id.to_hex(),
            "value": mneme_core::encode_value(value),
            "reason": reason.name(),
            "sinceRev": since_rev.to_hex(),
        }),
        mneme_memory::SlotStatus::Absent => serde_json::json!({
            "status": "absent",
        }),
    }
}

pub(crate) fn bitemporal_diff_json(
    diff: &mneme_memory::BitemporalDiff,
    scope: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    slots: &[mneme_memory::SlotDiffEntry],
) -> serde_json::Value {
    serde_json::json!({
        "revA": diff.rev_a.to_hex(),
        "revB": diff.rev_b.to_hex(),
        "scope": scope.to_string(),
        "at": at.to_rfc3339(),
        "layer": diff.layer.name(),
        "changes": diff.changes.iter().map(|change| serde_json::json!({
            "assertionId": change.assertion_id.to_hex(),
            "subject": change.subject.to_hex(),
            "predicate": change.predicate,
            "kind": match change.kind {
                mneme_memory::BitemporalChangeKind::WorldEvolution => "world-evolution",
                mneme_memory::BitemporalChangeKind::RetroactiveCorrection => "retroactive-correction",
            },
            "beforeStatus": slot_status_json(&change.before_status),
            "afterStatus": slot_status_json(&change.after_status),
        })).collect::<Vec<_>>(),
        "slots": slots.iter().map(|entry| serde_json::json!({
            "subject": entry.subject.to_hex(),
            "predicate": entry.predicate,
            "before": slot_status_json(&entry.before),
            "after": slot_status_json(&entry.after),
        })).collect::<Vec<_>>(),
    })
}

fn run_conflicts(
    root: std::path::PathBuf,
    scope: String,
    at: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let belief = belief_view(
        &scope,
        &at,
        BeliefFilter {
            include_hypothetical: false,
            include_disputed: true,
        },
    )?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;
    let conflicts = view.conflicts(&belief).map_err(memory_error)?;
    print(&serde_json::json!({
        "revision": view.revision().to_hex(),
        "scope": belief.scope.to_string(),
        "at": belief.at.to_rfc3339(),
        "conflicts": conflicts.iter().map(|conflict| serde_json::json!({
            "subject": conflict.subject.to_hex(),
            "predicate": conflict.predicate,
            "assertions": conflict.assertions.iter().map(assertion_json).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
}

fn run_corroboration(
    root: std::path::PathBuf,
    assertion: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let assertion = parse_record(&assertion)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let view = memory.view().map_err(memory_error)?;
    let corroboration = view.corroboration(assertion).map_err(memory_error)?;
    let mut value = corroboration_json(&corroboration);
    if let Some(entries) = value.as_object_mut() {
        entries.insert(
            "revision".to_owned(),
            serde_json::Value::String(view.revision().to_hex()),
        );
    }
    print(&value)
}

fn run_revisions(
    root: std::path::PathBuf,
    record: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let record = parse_record(&record)?;
    let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
    let revisions = memory.revisions(record).map_err(memory_error)?;
    let mut entries = Vec::with_capacity(revisions.len());
    for envelope in revisions {
        let entry = match mneme_memory::AssertionView::parse(envelope.clone()) {
            Ok(assertion) => serde_json::json!({
                "revisionId": envelope.revision_id.to_hex(),
                "kind": envelope.kind.symbol(),
                "lifecycle": assertion.lifecycle.symbol(),
                "value": mneme_core::encode_value(&assertion.value),
                "fullDigest": envelope.full_digest().to_hex(),
            }),
            Err(_) => serde_json::json!({
                "revisionId": envelope.revision_id.to_hex(),
                "kind": envelope.kind.symbol(),
                "fullDigest": envelope.full_digest().to_hex(),
            }),
        };
        entries.push(entry);
    }
    print(&serde_json::json!(entries))
}

#[derive(clap::Args)]
pub(crate) struct RetentionArgs {
    root: std::path::PathBuf,
    /// expire, retract, prune, forget, or kernel-contract.
    operation: String,
    #[arg(long)]
    scope: String,
    #[arg(long)]
    actor: String,
    #[arg(long)]
    idempotency_key: String,
    #[command(flatten)]
    selector: crate::RetentionSelector,
    /// Effective instant for valid-time expiry.
    #[arg(long)]
    effective: Option<String>,
    /// Review the impact plan without committing a barrier.
    #[arg(long)]
    dry_run: bool,
}

fn run_retain(args: RetentionArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&args.root)?;
    let is_dry_run = args.dry_run;
    let request = args.into_request(&workspace)?;
    let mut retention = mneme_retention::Engine::new(&mut workspace);
    if is_dry_run {
        let plan = retention.plan(request).map_err(retention_error)?;
        print(&plan_json(&plan))
    } else {
        let result = retention.execute(request).map_err(retention_error)?;
        print(&result_json(&result))
    }
}

impl RetentionArgs {
    fn into_request(
        self,
        workspace: &mneme_store::Workspace,
    ) -> Result<mneme_retention::Request, crate::CliError> {
        let operation = parse_operation(&self.operation)?;
        let scope = parse_scope(&self.scope)?;
        let selector = parse_selector(operation, self.selector)?;
        let effective = parse_effective(operation, self.effective)?;
        Ok(mneme_retention::Request {
            actor: self.actor,
            scope,
            base_revision: workspace.current_revision().map_err(store_error)?,
            idempotency_key: self.idempotency_key,
            operation,
            selector,
            effective,
            policy: retention_policy(),
        })
    }
}

pub(crate) fn retention_policy() -> mneme_retention::Policy {
    mneme_retention::Policy {
        version: mneme_retention::POLICY_VERSION.to_owned(),
        retain_assertion_after_prune: true,
        block_content_replay: true,
        retain_withdrawn_evidence_metadata: true,
    }
}

fn run_status(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let workspace = open(&root)?;
    let operation = workspace
        .retention_operation(&operation)
        .map_err(store_error)?
        .ok_or_else(|| crate::CliError::Message("retention operation is missing".to_owned()))?;
    let locations = workspace
        .retention_locations(&operation.operation_id)
        .map_err(store_error)?;
    print(&serde_json::json!({
        "operationId": operation.operation_id,
        "operationKind": operation.operation_kind,
        "state": operation.state.as_str(),
        "generation": operation.generation,
        "logicalWithdrawal": true,
        "locations": locations.iter().map(location_json).collect::<Vec<_>>(),
        "retainedMetadata": operation.retained_metadata,
    }))
}

fn run_resume(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let mut retention = mneme_retention::Engine::new(&mut workspace);
    let result = retention.resume(&operation).map_err(retention_error)?;
    print(&result_json(&result))
}

fn run_cancel(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let mut retention = mneme_retention::Engine::new(&mut workspace);
    let result = retention.cancel(&operation).map_err(retention_error)?;
    print(&result_json(&result))
}

fn run_audit(
    root: std::path::PathBuf,
    operation: String,
) -> Result<std::process::ExitCode, crate::CliError> {
    let mut workspace = open(&root)?;
    let retention = mneme_retention::Engine::new(&mut workspace);
    let audit = retention.audit(&operation).map_err(retention_error)?;
    print(&audit_json(&audit))
}

fn parse_operation(text: &str) -> Result<mneme_retention::OperationKind, crate::CliError> {
    match text {
        "expire" | "valid-time-expiry" => Ok(mneme_retention::OperationKind::ValidTimeExpiry),
        "retract" | "retraction" => Ok(mneme_retention::OperationKind::AssertionRetraction),
        "prune" | "source-pruning" => Ok(mneme_retention::OperationKind::SourcePruning),
        "forget" | "erasure" => Ok(mneme_retention::OperationKind::Forget),
        "contract" | "kernel-contract" => Ok(mneme_retention::OperationKind::KernelContract),
        other => Err(crate::CliError::Message(format!(
            "unknown retention operation {other:?}"
        ))),
    }
}

fn parse_scope(text: &str) -> Result<mneme_core::ScopeId, crate::CliError> {
    crate::parse_scope_id(text)
}

fn parse_selector(
    operation: mneme_retention::OperationKind,
    selector: crate::RetentionSelector,
) -> Result<mneme_retention::Selector, crate::CliError> {
    // Every selector the chosen operation does not read is refused rather than
    // dropped, so an operator never believes content was erased that was not.
    let choice = SelectorChoice::parse(selector)?;
    bind_selector(operation, choice)
}

fn bind_selector(
    operation: mneme_retention::OperationKind,
    choice: SelectorChoice,
) -> Result<mneme_retention::Selector, crate::CliError> {
    match (operation, choice) {
        (mneme_retention::OperationKind::ValidTimeExpiry, SelectorChoice::Assertion(text))
        | (mneme_retention::OperationKind::AssertionRetraction, SelectorChoice::Assertion(text))
        | (mneme_retention::OperationKind::KernelContract, SelectorChoice::Assertion(text)) => {
            Ok(mneme_retention::Selector::Assertion(parse_record(&text)?))
        }
        (mneme_retention::OperationKind::AssertionRetraction, SelectorChoice::Source(text)) => Ok(
            mneme_retention::Selector::SourceSupport(parse_record(&text)?),
        ),
        (
            mneme_retention::OperationKind::SourcePruning | mneme_retention::OperationKind::Forget,
            SelectorChoice::Source(text),
        ) => Ok(mneme_retention::Selector::Source(parse_record(&text)?)),
        (
            mneme_retention::OperationKind::SourcePruning | mneme_retention::OperationKind::Forget,
            SelectorChoice::Digest(text),
        ) => parse_content_digest(&text).map(mneme_retention::Selector::Content),
        (other, choice) => Err(unsupported_selector(other, &choice)),
    }
}

fn unsupported_selector(
    operation: mneme_retention::OperationKind,
    choice: &SelectorChoice,
) -> crate::CliError {
    crate::CliError::Message(format!(
        "{} does not read {}; see --help for the selector it accepts",
        operation.name(),
        choice.name()
    ))
}

/// The single selector an operator supplied.
enum SelectorChoice {
    Source(String),
    Assertion(String),
    Digest(String),
}

const MISSING_SELECTOR: &str =
    "a retention operation requires exactly one of --source, --assertion or --digest";
const MULTIPLE_SELECTORS: &str =
    "a retention operation takes exactly one selector, but more than one was given";

impl SelectorChoice {
    /// Take exactly one selector from the three flags.
    fn parse(selector: crate::RetentionSelector) -> Result<SelectorChoice, crate::CliError> {
        let crate::RetentionSelector {
            source,
            assertion,
            digest,
        } = selector;
        match (source, assertion, digest) {
            (Some(source), None, None) => Ok(SelectorChoice::Source(source)),
            (None, Some(assertion), None) => Ok(SelectorChoice::Assertion(assertion)),
            (None, None, Some(digest)) => Ok(SelectorChoice::Digest(digest)),
            (None, None, None) => Err(crate::CliError::Message(MISSING_SELECTOR.to_owned())),
            _ => Err(crate::CliError::Message(MULTIPLE_SELECTORS.to_owned())),
        }
    }

    /// The flag this choice came from.
    fn name(&self) -> &'static str {
        match self {
            SelectorChoice::Source(_) => "--source",
            SelectorChoice::Assertion(_) => "--assertion",
            SelectorChoice::Digest(_) => "--digest",
        }
    }
}

/// The effective instant, accepted only by the operation that reads it.
fn parse_effective(
    operation: mneme_retention::OperationKind,
    effective: Option<String>,
) -> Result<Option<mneme_core::Timestamp>, crate::CliError> {
    match (operation, effective) {
        (mneme_retention::OperationKind::ValidTimeExpiry, None) => Err(crate::CliError::Message(
            "valid-time expiry requires --effective".to_owned(),
        )),
        (mneme_retention::OperationKind::ValidTimeExpiry, Some(text)) => {
            mneme_core::Timestamp::parse(&text)
                .map(Some)
                .map_err(|message| crate::CliError::Message(message.to_owned()))
        }
        (other, Some(_)) => Err(crate::CliError::Message(format!(
            "{} does not read --effective; it is accepted only by valid-time expiry",
            other.name()
        ))),
        (_, None) => Ok(None),
    }
}

fn parse_content_digest(text: &str) -> Result<mneme_core::ContentDigest, crate::CliError> {
    let bytes = decode_hex(text)?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| crate::CliError::Message("content digest must be 32 bytes".to_owned()))?;
    mneme_core::ContentDigest::from_parts(
        mneme_core::HashAlgorithm::Sha256,
        mneme_core::EncodingProfile::RawBytesV1,
        mneme_core::ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(|message| crate::CliError::Message(message.to_owned()))
}

fn decode_hex(text: &str) -> Result<Vec<u8>, crate::CliError> {
    if !text.len().is_multiple_of(2) {
        return Err(crate::CliError::Message(
            "hexadecimal input must contain an even number of digits".to_owned(),
        ));
    }
    text.as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let high = hex_nibble(pair[0])?;
            let low = hex_nibble(pair[1])?;
            Ok(high << 4 | low)
        })
        .collect()
}

fn hex_nibble(byte: u8) -> Result<u8, crate::CliError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(crate::CliError::Message(
            "hexadecimal input contains a non-hexadecimal character".to_owned(),
        )),
    }
}

fn plan_json(plan: &mneme_retention::Plan) -> serde_json::Value {
    serde_json::json!({
        "operationId": plan.operation_id,
        "operationKind": plan.commit.operation_kind,
        "policyVersion": plan.request.policy.version,
        "baseRevision": plan.request.base_revision.to_hex(),
        "generation": plan.generation,
        "sourceTargets": plan.source_targets.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "retractedAssertions": plan.retracted_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "expiredAssertions": plan.expired_assertions.iter().map(|(id, at)| serde_json::json!({
            "assertion": id.to_hex(),
            "effective": at.to_rfc3339(),
        })).collect::<Vec<_>>(),
        "revisedAssertions": plan.revised_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "survivingAssertions": plan.surviving_assertions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "withdrawnEvidence": plan.withdrawn_evidence.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "suppressed": plan.suppressed.iter().map(|suppression| serde_json::json!({
            "record": suppression.target.to_hex(),
            "revision": suppression.revision.map(|revision| revision.to_hex()),
            "kind": suppression.kind.symbol(),
            "mode": suppression.mode.as_str(),
            "contentMatch": suppression.content_digest.is_some(),
        })).collect::<Vec<_>>(),
        "invalidatedDerivations": plan.invalidated_derivations.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "locations": plan.locations.iter().map(|location| serde_json::json!({
            "id": location.location_id,
            "kind": location.location_kind,
            "locator": location.locator,
        })).collect::<Vec<_>>(),
        "retainedMetadata": plan.retained_metadata,
        "limitations": plan.limitations,
        "warnings": plan.warnings,
        "contraction": plan.contraction.as_ref().map(crate::revisecmd::kernel_report_json),
    })
}

fn result_json(result: &mneme_retention::Outcome) -> serde_json::Value {
    serde_json::json!({
        "operationId": result.operation_id,
        "operationKind": result.operation_kind,
        "state": result.state.as_str(),
        "generation": result.generation,
        "logicalWithdrawal": result.logical_withdrawal,
        "physicalCleanupComplete": result.physical_cleanup_complete,
        "cleanup": {
            "purged": result.cleanup.purged,
            "absent": result.cleanup.absent,
            "retainedShared": result.cleanup.retained_shared,
            "unavailable": result.cleanup.unavailable,
            "failed": result.cleanup.failed,
            "pending": result.cleanup.pending,
        },
        "locations": result.locations.iter().map(location_json).collect::<Vec<_>>(),
        "limitations": result.limitations,
        "retainedMetadata": result.retained_metadata,
    })
}

fn location_json(location: &mneme_store::RetentionLocationStateRecord) -> serde_json::Value {
    serde_json::json!({
        "id": location.location_id,
        "kind": location.location_kind,
        "locator": location.locator,
        "state": location.state.as_str(),
        "attempts": location.attempts,
        "verified": location.verified,
        "detail": location.detail_code,
    })
}

fn audit_json(audit: &mneme_retention::Audit) -> serde_json::Value {
    serde_json::json!({
        "operationId": audit.operation_id,
        "operationKind": audit.operation_kind,
        "policyVersion": audit.policy_version,
        "generation": audit.generation,
        "state": audit.state.as_str(),
        "selectorKinds": audit.selector_kinds,
        "suppressedRecords": audit.suppressed_records,
        "retainedMetadata": audit.retained_metadata,
    })
}

fn open(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    crate::open_workspace(root)
}

fn parse_record(text: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    mneme_core::RecordId::from_hex(text)
        .map_err(|message| crate::CliError::Message(message.to_owned()))
}

#[derive(Clone, Copy, clap::Args)]
struct BeliefFilter {
    #[arg(long)]
    include_hypothetical: bool,
    #[arg(long)]
    include_disputed: bool,
}

fn belief_view(
    scope: &str,
    at: &str,
    filter: BeliefFilter,
) -> Result<mneme_memory::BeliefView, crate::CliError> {
    let scope = crate::parse_scope_id(scope)?;
    let at = mneme_core::Timestamp::parse(at)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    Ok(mneme_memory::BeliefView {
        scope,
        at,
        include_hypothetical: filter.include_hypothetical,
        include_disputed: filter.include_disputed,
    })
}

fn assertion_json(assertion: &mneme_memory::AssertionView) -> serde_json::Value {
    serde_json::json!({
        "recordId": assertion.record.record_id.to_hex(),
        "revisionId": assertion.record.revision_id.to_hex(),
        "subject": assertion.subject.to_hex(),
        "predicate": assertion.predicate,
        "value": mneme_core::encode_value(&assertion.value),
        "stance": assertion.stance.name(),
        "lifecycle": assertion.lifecycle.symbol(),
        "origin": assertion.origin.symbol(),
        "assertedBy": assertion.asserted_by,
        "scope": assertion.record.scope.to_string(),
        "validTime": valid_time_json(assertion.valid_time),
        "decision": assertion.decision.map(|decision| decision.to_hex()),
        "evidence": assertion.evidence.iter().map(|evidence| evidence.to_hex()).collect::<Vec<_>>(),
        "supersededBy": assertion.superseded_by.map(|record| record.to_hex()),
    })
}

fn valid_time_json(valid_time: mneme_core::ValidTime) -> serde_json::Value {
    match valid_time {
        mneme_core::ValidTime::Unknown => serde_json::json!({"kind": "unknown"}),
        mneme_core::ValidTime::Bounded { start, end } => serde_json::json!({
            "kind": "bounded",
            "start": start.map(|start| start.to_rfc3339()),
            "end": end.map(|end| end.to_rfc3339()),
        }),
    }
}

fn evidence_json(evidence: &mneme_memory::EvidenceExplanation) -> serde_json::Value {
    // An item outside the readable scopes reports no identity, span, excerpt or
    // ancestry root: only its status is visible to this caller.
    if evidence.inaccessible {
        return serde_json::json!({
            "inaccessible": true,
            "withdrawn": evidence.withdrawn,
            "eligible": false,
        });
    }
    serde_json::json!({
        "inaccessible": false,
        "recordId": evidence.evidence.to_hex(),
        "source": evidence.source.to_hex(),
        "sourceRevision": evidence.source_revision.to_hex(),
        "availability": evidence.availability.name(),
        "withdrawn": evidence.withdrawn,
        "eligible": evidence.eligible,
        "spanStart": evidence.span_start,
        "spanEnd": evidence.span_end,
        "excerptBase64": evidence.excerpt.as_ref().map(|excerpt| mneme_core::base64::encode(&excerpt.bytes)),
        "excerptTruncated": evidence.excerpt.as_ref().map(|excerpt| excerpt.truncated),
        "roots": evidence.ancestry_roots.iter().map(|(source, revision)| serde_json::json!({
            "source": source.to_hex(),
            "revision": revision.to_hex(),
        })).collect::<Vec<_>>(),
    })
}

fn corroboration_json(corroboration: &mneme_memory::Corroboration) -> serde_json::Value {
    serde_json::json!({
        "independentSupports": corroboration.independent_supports,
        "sharedAncestry": corroboration.shared_ancestry,
        "roots": corroboration.roots.iter().map(|(source, revision)| serde_json::json!({
            "source": source.to_hex(),
            "revision": revision.to_hex(),
        })).collect::<Vec<_>>(),
    })
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn memory_error(error: mneme_memory::EvidenceError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn retention_error(error: mneme_retention::PolicyError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn print(value: &serde_json::Value) -> Result<std::process::ExitCode, crate::CliError> {
    crate::print_json(value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

#[derive(clap::Args)]
pub(crate) struct RecallArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Scope to recall from (`class:local`).
    #[arg(long)]
    scope: String,
    /// Recall query text.
    #[arg(long)]
    query: String,
    /// Evaluation timestamp in RFC 3339 format (defaults to current system clock).
    #[arg(long)]
    at: Option<String>,
    /// Temporal mode (`current`, `historical`, `inspection`).
    #[arg(long, default_value = "current")]
    temporal: String,
    /// Lexical analyzer/scorer version (`bm25f-v3` or `bm25-v2`).
    #[arg(long, default_value = "bm25f-v3")]
    lexical_version: String,
    /// Optional BCP-47 language tag hint.
    #[arg(long)]
    language_hint: Option<String>,
    /// Hard valid-time point filter (RFC 3339).
    #[arg(long)]
    valid_at: Option<String>,
    /// Hard valid-time range filter as `<from>..<until>` (RFC 3339).
    #[arg(long)]
    valid_between: Option<String>,
    /// Hard recorded-time range filter as `<from>..<until>` (RFC 3339).
    #[arg(long)]
    recorded_between: Option<String>,
    /// Relative temporal cue policy (`soft-proximity` or `hard-filter`).
    #[arg(long, default_value = "soft-proximity")]
    relative_temporal_policy: String,
    /// Optional active query byte budget override.
    #[arg(long)]
    query_budget_bytes: Option<u64>,
    /// Optional UTF-8 byte overlap for hierarchical semantic chunking (0..=4096).
    #[arg(long)]
    chunk_overlap_bytes: Option<u32>,
    /// Optional scope-isolated vector shard quantization mode (`int8`, `binary-prefilter-int8`, `float32`).
    #[arg(long)]
    shard_quantization: Option<String>,
    /// Optional number of top quantized shard candidates to rescore at higher precision.
    #[arg(long)]
    shard_rescore_top_m: Option<u32>,
    /// Optional shortlist width for `binary-prefilter-int8` shard search.
    #[arg(long)]
    shard_binary_prefilter_candidates: Option<u32>,
    /// Optional opt-in post-fusion reranker (`none` or `catalytic`).
    #[arg(long, default_value = "none")]
    reranker: String,
    /// Maximum returned candidates.
    #[arg(long, default_value_t = 8)]
    max_items: usize,
    /// Maximum context bytes.
    #[arg(long, default_value_t = 4096)]
    max_context_bytes: usize,
    /// Maximum quote bytes per candidate.
    #[arg(long, default_value_t = 1024)]
    max_quote_bytes: usize,
    /// Maximum elapsed recall time in milliseconds.
    #[arg(long, default_value_t = 500)]
    max_time_ms: u64,
    /// Include disputed assertions.
    #[arg(long)]
    include_disputed: bool,
    /// Emit structured JSON output (default).
    #[arg(long)]
    json: bool,
}

fn run_recall(args: RecallArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let at = match args.at.as_deref() {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|msg| crate::CliError::Message(msg.to_owned()))?,
        None => crate::now_timestamp()?,
    };
    let temporal = match args.temporal.as_str() {
        "current" => mneme_recall::TemporalMode::Current,
        "historical" => mneme_recall::TemporalMode::Historical,
        "inspection" => mneme_recall::TemporalMode::Inspection,
        other => {
            return Err(crate::CliError::Message(format!(
                "unsupported --temporal {other:?}; expected current, historical, or inspection"
            )));
        }
    };
    let options = build_cli_recall_options(&args)?;
    let session = mneme_api::LocalSession::for_scope("local-operator", &args.root, scope.clone())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let command = mneme_api::ApiCommand::Recall {
        request_id: "cli-memory-recall".to_owned(),
        scope,
        revision: None,
        query: args.query,
        at,
        temporal,
        modes: std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
        structured: None,
        options: Some(Box::new(options)),
        allow_stale: true,
        allow_fallback: true,
        allow_partial: true,
        include_disputed: args.include_disputed,
        include_hypothetical: false,
        max_items: args.max_items,
        max_context_bytes: args.max_context_bytes,
        max_quote_bytes: args.max_quote_bytes,
        max_time_ms: u128::from(args.max_time_ms),
    };
    let response = mneme_api::ApiService::new(session).execute(&command);
    let _is_json = args.json;
    let plain = mneme_cli::recallopts::api_recall_plain_json(&response)
        .map_err(crate::CliError::Message)?;
    print(&plain)
}

fn build_cli_recall_options(
    args: &RecallArgs,
) -> Result<mneme_recall::RecallOptions, crate::CliError> {
    let lexical_version = mneme_cli::recallopts::parse_lexical_version(&args.lexical_version)
        .map_err(crate::CliError::Message)?;
    let language_hint = args
        .language_hint
        .as_deref()
        .map(mneme_cli::recallopts::validate_language_hint)
        .transpose()
        .map_err(crate::CliError::Message)?;
    let relative_temporal_policy =
        mneme_cli::recallopts::parse_relative_temporal_policy(&args.relative_temporal_policy)
            .map_err(crate::CliError::Message)?;
    if let Some(bytes) = args.query_budget_bytes
        && (bytes == 0 || bytes > mneme_recall::HARD_MAX_QUERY_BYTES)
    {
        return Err(crate::CliError::Message(format!(
            "--query-budget-bytes must be between 1 and {}",
            mneme_recall::HARD_MAX_QUERY_BYTES
        )));
    }
    let chunk_overlap_bytes = args
        .chunk_overlap_bytes
        .map(mneme_cli::recallopts::validate_chunk_overlap_bytes)
        .transpose()
        .map_err(crate::CliError::Message)?;
    let shard_search = parse_cli_shard_search(
        args.shard_quantization.as_deref(),
        args.shard_rescore_top_m,
        args.shard_binary_prefilter_candidates,
    )?;
    let temporal_constraint = parse_cli_temporal_constraint(
        args.valid_at.as_deref(),
        args.valid_between.as_deref(),
        args.recorded_between.as_deref(),
    )?;
    let reranker_choice = mneme_cli::recallopts::parse_reranker_choice(&args.reranker)
        .map_err(crate::CliError::Message)?;
    let reranker = mneme_cli::recallopts::build_reranker_binding(
        reranker_choice,
        mneme_recall::catalytic::CatalyticConfig::default(),
    )
    .map_err(crate::CliError::Message)?;
    Ok(mneme_recall::RecallOptions {
        lexical_version,
        language_hint,
        temporal_constraint,
        relative_temporal_policy,
        query_budget_bytes: args.query_budget_bytes,
        chunk_overlap_bytes,
        shard_search,
        reranker,
        ..mneme_recall::RecallOptions::default()
    })
}

fn parse_cli_shard_search(
    quantization: Option<&str>,
    rescore_top_m: Option<u32>,
    binary_prefilter_candidates: Option<u32>,
) -> Result<Option<mneme_recall::ShardSearchConfig>, crate::CliError> {
    if quantization.is_none() && rescore_top_m.is_none() && binary_prefilter_candidates.is_none() {
        return Ok(None);
    }
    let mut config = mneme_recall::ShardSearchConfig::default();
    if let Some(text) = quantization {
        config.mode = mneme_cli::recallopts::parse_quantization_mode(text)
            .map_err(crate::CliError::Message)?;
    }
    if let Some(top_m) = rescore_top_m {
        config.rescore_top_m = top_m;
    }
    if let Some(candidates) = binary_prefilter_candidates {
        config.binary_prefilter_candidates = candidates;
    }
    mneme_cli::recallopts::validate_shard_search_config(&config)
        .map_err(crate::CliError::Message)?;
    Ok(Some(config))
}

fn parse_cli_temporal_constraint(
    valid_at: Option<&str>,
    valid_between: Option<&str>,
    recorded_between: Option<&str>,
) -> Result<Option<mneme_recall::TemporalConstraint>, crate::CliError> {
    if valid_at.is_some() && valid_between.is_some() {
        return Err(crate::CliError::Message(
            "--valid-at and --valid-between are mutually exclusive".to_owned(),
        ));
    }
    let parsed_valid_at = valid_at
        .map(|text| {
            mneme_core::Timestamp::parse(text)
                .map_err(|msg| crate::CliError::Message(format!("invalid --valid-at: {msg}")))
        })
        .transpose()?;
    let parsed_valid_between = valid_between
        .map(|spec| parse_cli_timestamp_range("--valid-between", spec))
        .transpose()?;
    let parsed_recorded_between = recorded_between
        .map(|spec| parse_cli_timestamp_range("--recorded-between", spec))
        .transpose()?;
    Ok(
        match (
            parsed_valid_at,
            parsed_valid_between,
            parsed_recorded_between,
        ) {
            (None, None, None) => None,
            (Some(at), None, None) => Some(mneme_recall::TemporalConstraint::ValidAt { at }),
            (None, Some((start, end)), None) => {
                Some(mneme_recall::TemporalConstraint::ValidBetween { start, end })
            }
            (None, None, Some((start, end))) => {
                Some(mneme_recall::TemporalConstraint::RecordedBetween { start, end })
            }
            (Some(at), None, Some(recorded)) => {
                Some(mneme_recall::TemporalConstraint::Bitemporal {
                    valid: Some((at, at)),
                    recorded: Some(recorded),
                })
            }
            (None, Some(valid), Some(recorded)) => {
                Some(mneme_recall::TemporalConstraint::Bitemporal {
                    valid: Some(valid),
                    recorded: Some(recorded),
                })
            }
            (Some(_), Some(_), _) => None,
        },
    )
}

fn parse_cli_timestamp_range(
    flag: &str,
    spec: &str,
) -> Result<(mneme_core::Timestamp, mneme_core::Timestamp), crate::CliError> {
    let Some((from, until)) = spec.split_once("..") else {
        return Err(crate::CliError::Message(format!(
            "invalid {flag} {spec:?}; expected <from-rfc3339>..<until-rfc3339>"
        )));
    };
    let start = mneme_core::Timestamp::parse(from.trim())
        .map_err(|msg| crate::CliError::Message(format!("invalid {flag} start: {msg}")))?;
    let end = mneme_core::Timestamp::parse(until.trim())
        .map_err(|msg| crate::CliError::Message(format!("invalid {flag} end: {msg}")))?;
    if start > end {
        return Err(crate::CliError::Message(format!(
            "{flag} start timestamp must not exceed end timestamp"
        )));
    }
    Ok((start, end))
}
