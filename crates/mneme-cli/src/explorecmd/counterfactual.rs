//! Read-only Interactive Counterfactuals ("Assume False" blast radius) and
//! "Why Not?" Datalog absence explanations for Mneme Explore.
//!
//! Strictly read-only: opens workspaces via `mneme_store::Workspace::open_read_only`
//! and never commits records, retention barriers, or projection publications.

/// Default explanation node budget per assertion when computing minimal-support antichains.
const DEFAULT_EXPLAIN_MAX_NODES: usize = 256;
/// Default excerpt budget (zero bytes needed for structural antichain inspection).
const DEFAULT_EXPLAIN_MAX_EXCERPT_BYTES: usize = 0;

/// Arguments for `mneme explore counterfactual` ("Assume False" blast radius).
#[derive(Clone, Debug, clap::Args)]
pub struct CounterfactualArgs {
    /// Workspace root directory.
    pub root: std::path::PathBuf,
    /// Scope in which to compute the counterfactual blast radius (`class:local`).
    #[arg(long)]
    pub scope: String,
    /// Assertion record ID (hex) to assume false / contract.
    #[arg(long = "assume-false", value_name = "ASSERTION_ID")]
    pub assume_false: String,
    /// Optional evaluation timestamp (RFC 3339). Defaults to the head commit timestamp.
    #[arg(long)]
    pub at: Option<String>,
    /// Optional ancestry node budget override for bounded Hansson kernel enumeration.
    #[arg(long)]
    pub max_ancestry_nodes: Option<u64>,
}

/// Arguments for `mneme explore why-not` (Datalog absence explanation).
#[derive(Clone, Debug, clap::Args)]
pub struct WhyNotArgs {
    /// Workspace root directory.
    pub root: std::path::PathBuf,
    /// Scope over which to evaluate the rule bundle (`class:local`).
    #[arg(long)]
    pub scope: String,
    /// Path to a Mneme tagged-JSON Datalog rule bundle file.
    #[arg(long)]
    pub rules: std::path::PathBuf,
    /// Target predicate name to explain.
    #[arg(long)]
    pub predicate: String,
    /// Ground terms for the target atom (repeat `--term` per argument).
    #[arg(long = "term", value_name = "VALUE")]
    pub terms: Vec<String>,
    /// Optional workspace revision ID (hex) to pin instead of current head.
    #[arg(long)]
    pub at: Option<String>,
    /// Optional Why-Not explanation work budget override.
    #[arg(long)]
    pub max_work: Option<u64>,
    /// Optional Why-Not explanation depth override.
    #[arg(long)]
    pub max_depth: Option<u32>,
    /// Optional Why-Not maximum reasons override.
    #[arg(long)]
    pub max_reasons: Option<u32>,
    /// Optional Datalog build work budget override.
    #[arg(long)]
    pub build_max_work: Option<u64>,
    /// Optional Datalog build max result rows override.
    #[arg(long)]
    pub build_max_rows: Option<u64>,
}

/// Compute the read-only counterfactual blast radius of assuming `args.assume_false` is false.
pub fn compute_counterfactual(args: &CounterfactualArgs) -> Result<serde_json::Value, String> {
    let scope = parse_scope_id(&args.scope)?;
    let target_id = mneme_core::RecordId::from_hex(args.assume_false.trim())
        .map_err(|msg| format!("invalid --assume-false assertion id: {msg}"))?;
    let mut workspace = open_read_only_workspace(&args.root)?;
    let head = workspace
        .current_revision()
        .map_err(|err| format!("failed to read current workspace revision: {err}"))?;
    let eval_at = resolve_eval_timestamp(&workspace, head, args.at.as_deref())?;
    let view = load_view_at(&workspace, head)?;

    let target_assertion = view
        .assertion(target_id)
        .map_err(|err| format!("target assertion {} not found: {err}", target_id.to_hex()))?;
    if target_assertion.record.scope != scope {
        return Err(format!(
            "target assertion {} is outside scope {}",
            target_id.to_hex(),
            scope
        ));
    }

    let rev_request = mneme_retention::contraction::RevisionRequest {
        actor: "explore-counterfactual".to_owned(),
        scope: scope.clone(),
        base_revision: head,
        idempotency_key: format!(
            "explore-counterfactual-{}-{}",
            head.to_hex(),
            target_id.to_hex()
        ),
        contract_targets: vec![target_id],
        proposed: None,
        policy: mneme_retention::Policy::default(),
        max_ancestry_nodes: args.max_ancestry_nodes,
    };
    let rev_plan = {
        let mut retention = mneme_retention::Engine::new(&mut workspace);
        retention
            .plan_revision(rev_request)
            .map_err(|err| format!("kernel contraction planning failed: {err}"))?
    };

    let explain_policy = mneme_memory::Policy {
        max_explanation_nodes: DEFAULT_EXPLAIN_MAX_NODES,
        max_excerpt_bytes: DEFAULT_EXPLAIN_MAX_EXCERPT_BYTES,
    };
    let target_explanation = view
        .explain(target_id, explain_policy)
        .map_err(|err| format!("failed to explain target assertion: {err}"))?;

    let analysis = analyze_blast_radius(
        &view,
        &scope,
        &target_assertion,
        &rev_plan,
        explain_policy,
        eval_at,
    )?;

    Ok(serde_json::json!({
        "scope": scope.to_string(),
        "revision": head.to_hex(),
        "at": eval_at.to_rfc3339(),
        "readOnly": true,
        "target": target_json(&target_assertion, &target_explanation, eval_at),
        "collapsedAssertions": analysis.collapsed,
        "survivingWithAltSupport": analysis.surviving_with_alt,
        "affectedDecisions": analysis.affected_decisions,
        "kernelContractionPlan": kernel_contraction_plan_json(&rev_plan),
        "summary": {
            "collapsedCount": analysis.collapsed_count,
            "survivingWithAltSupportCount": analysis.surviving_count,
            "affectedDecisionCount": analysis.affected_decision_count,
            "kernelCount": rev_plan.report.kernels.len(),
            "incisedPremiseCount": rev_plan.report.incised_premises.len(),
        },
    }))
}

/// Compute a read-only explorer-friendly Why-Not explanation for a Datalog atom.
pub fn compute_why_not(args: &WhyNotArgs) -> Result<serde_json::Value, String> {
    let scope = parse_scope_id(&args.scope)?;
    let predicate = args.predicate.trim();
    if predicate.is_empty() {
        return Err("target predicate must not be empty".to_owned());
    }
    let terms = parse_cli_terms(&args.terms)?;
    let bundle = read_rule_bundle(&args.rules)?;
    let mut workspace = open_read_only_workspace(&args.root)?;
    let pinned = match args.at.as_deref() {
        Some(hex) => Some(
            mneme_core::WorkspaceRevisionId::from_hex(hex.trim())
                .map_err(|msg| format!("invalid --at revision id: {msg}"))?,
        ),
        None => None,
    };
    let revision = match pinned {
        Some(rev) => rev,
        None => workspace
            .current_revision()
            .map_err(|err| format!("failed to read current workspace revision: {err}"))?,
    };

    let build_limits = build_datalog_limits(args)?;
    let explain_limits = build_explain_limits(args);

    let explanation = {
        let mut service = mneme_datalog::Service::new(&mut workspace);
        let build = service
            .build(mneme_datalog::BuildRequest {
                actor: "explore-why-not".to_owned(),
                scope,
                revision,
                bundle,
                limits: build_limits,
                publish: false,
                incomplete_extents: std::collections::BTreeSet::new(),
                cancellation: None,
                access: mneme_memory::Access::Operator,
                at: None,
            })
            .map_err(format_datalog_error)?;
        service
            .explain_missing_build(
                &build,
                mneme_datalog::ExplainMissingRequest {
                    predicate: predicate.to_owned(),
                    terms,
                    limits: explain_limits,
                    allow_stale: pinned.is_some(),
                    cancellation: None,
                },
            )
            .map_err(format_datalog_error)?
    };

    Ok(format_why_not_json(&explanation))
}

struct BlastRadiusAnalysis {
    collapsed: Vec<serde_json::Value>,
    surviving_with_alt: Vec<serde_json::Value>,
    affected_decisions: Vec<serde_json::Value>,
    collapsed_count: usize,
    surviving_count: usize,
    affected_decision_count: usize,
}

struct AssertionAnalysisRow {
    assertion: mneme_memory::AssertionView,
    broken_supports: Vec<std::collections::BTreeSet<mneme_core::RecordId>>,
    surviving_supports: Vec<std::collections::BTreeSet<mneme_core::RecordId>>,
    has_direct_eligible_evidence: bool,
}

fn analyze_blast_radius(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    target: &mneme_memory::AssertionView,
    rev_plan: &mneme_retention::contraction::RevisionPlan,
    explain_policy: mneme_memory::Policy,
    eval_at: mneme_core::Timestamp,
) -> Result<BlastRadiusAnalysis, String> {
    let target_id = target.record_id();
    let incised_set: std::collections::BTreeSet<mneme_core::RecordId> =
        rev_plan.report.incised_premises.iter().copied().collect();
    let mut removed_set = incised_set.clone();
    removed_set.insert(target_id);

    let scope_assertions = collect_active_scope_assertions(view, scope)?;
    let scope_derivations = collect_scope_derivations(view, scope)?;
    let rows = build_assertion_rows(
        view,
        &scope_assertions,
        target_id,
        &removed_set,
        explain_policy,
    )?;

    let (collapsed_ids, invalidated_by_conclusion) =
        propagate_collapse(&rows, &scope_derivations, &incised_set, &removed_set);

    let mut impacted_subjects = std::collections::BTreeSet::new();
    impacted_subjects.insert(target.subject);
    for row in &rows {
        if collapsed_ids.contains(&row.assertion.record_id()) {
            impacted_subjects.insert(row.assertion.subject);
        }
    }

    let mut collapsed = Vec::new();
    let mut surviving_with_alt = Vec::new();
    for row in &rows {
        let id = row.assertion.record_id();
        let inv_derivs = invalidated_by_conclusion
            .get(&id)
            .cloned()
            .unwrap_or_default();
        if collapsed_ids.contains(&id) {
            let reason =
                classify_collapse_reason(id, &incised_set, &row.broken_supports, &inv_derivs);
            collapsed.push(collapsed_assertion_json(
                &row.assertion,
                reason,
                &row.broken_supports,
                &inv_derivs,
                eval_at,
            ));
        } else if let Some(survival_reason) =
            classify_survival_reason(row, target, &impacted_subjects, &inv_derivs)
        {
            surviving_with_alt.push(surviving_assertion_json(
                &row.assertion,
                survival_reason,
                &row.broken_supports,
                &row.surviving_supports,
                eval_at,
            ));
        }
    }

    let mut all_impacted_assertions = collapsed_ids;
    all_impacted_assertions.insert(target_id);
    all_impacted_assertions.extend(incised_set.iter().copied());

    let mut impacted_evidence = target.evidence.clone();
    for row in &rows {
        if all_impacted_assertions.contains(&row.assertion.record_id()) {
            impacted_evidence.extend(row.assertion.evidence.iter().copied());
        }
    }

    let mut all_invalidated_derivations: std::collections::BTreeSet<mneme_core::RecordId> =
        rev_plan
            .plan
            .invalidated_derivations
            .iter()
            .copied()
            .collect();
    for deriv_ids in invalidated_by_conclusion.values() {
        all_invalidated_derivations.extend(deriv_ids.iter().copied());
    }

    let affected_decisions = collect_affected_decisions(
        view,
        scope,
        &all_impacted_assertions,
        &impacted_evidence,
        &all_invalidated_derivations,
    )?;

    let collapsed_count = collapsed.len();
    let surviving_count = surviving_with_alt.len();
    let affected_decision_count = affected_decisions.len();
    Ok(BlastRadiusAnalysis {
        collapsed,
        surviving_with_alt,
        affected_decisions,
        collapsed_count,
        surviving_count,
        affected_decision_count,
    })
}

fn collect_active_scope_assertions(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<mneme_memory::AssertionView>, String> {
    let mut assertions = view
        .assertions()
        .map_err(|err| format!("failed to scan assertions: {err}"))?;
    assertions.retain(|assertion| {
        assertion.record.scope == *scope
            && !matches!(
                assertion.lifecycle,
                mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
            )
            && !view.is_withdrawn(assertion.record_id())
    });
    assertions.sort_by_key(mneme_memory::AssertionView::record_id);
    Ok(assertions)
}

fn collect_scope_derivations(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<mneme_memory::DerivationView>, String> {
    let mut derivations = Vec::new();
    for envelope in &view.snapshot().records {
        if envelope.kind != mneme_core::RecordKind::Derivation
            || envelope.scope != *scope
            || view.is_withdrawn(envelope.record_id)
        {
            continue;
        }
        if let Ok(deriv) = mneme_memory::DerivationView::parse(envelope.clone()) {
            derivations.push(deriv);
        }
    }
    derivations.sort_by_key(|d| d.record.record_id);
    Ok(derivations)
}

fn build_assertion_rows(
    view: &mneme_memory::View,
    assertions: &[mneme_memory::AssertionView],
    target_id: mneme_core::RecordId,
    removed_set: &std::collections::BTreeSet<mneme_core::RecordId>,
    explain_policy: mneme_memory::Policy,
) -> Result<Vec<AssertionAnalysisRow>, String> {
    let mut rows = Vec::with_capacity(assertions.len());
    for assertion in assertions {
        let id = assertion.record_id();
        if id == target_id {
            continue;
        }
        let exp = view
            .explain(id, explain_policy)
            .map_err(|err| format!("failed to explain assertion {}: {err}", id.to_hex()))?;
        let mut broken_supports = Vec::new();
        let mut surviving_supports = Vec::new();
        for set in &exp.minimal_supports {
            if set.is_disjoint(removed_set) {
                surviving_supports.push(set.clone());
            } else {
                broken_supports.push(set.clone());
            }
        }
        let has_direct_eligible_evidence = exp.evidence.iter().any(|ev| {
            ev.eligible
                && !ev.withdrawn
                && view
                    .evidence(ev.evidence)
                    .is_ok_and(|item| item.relation == mneme_memory::SupportRelation::Supports)
        });
        rows.push(AssertionAnalysisRow {
            assertion: assertion.clone(),
            broken_supports,
            surviving_supports,
            has_direct_eligible_evidence,
        });
    }
    Ok(rows)
}

fn propagate_collapse(
    rows: &[AssertionAnalysisRow],
    derivations: &[mneme_memory::DerivationView],
    incised_set: &std::collections::BTreeSet<mneme_core::RecordId>,
    removed_set: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> (
    std::collections::BTreeSet<mneme_core::RecordId>,
    std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
) {
    let mut collapsed = std::collections::BTreeSet::new();
    for row in rows {
        let id = row.assertion.record_id();
        let is_incised = incised_set.contains(&id);
        let is_antichain_collapsed =
            !row.broken_supports.is_empty() && row.surviving_supports.is_empty();
        if is_incised || is_antichain_collapsed {
            collapsed.insert(id);
        }
    }

    let row_by_id: std::collections::BTreeMap<mneme_core::RecordId, &AssertionAnalysisRow> = rows
        .iter()
        .map(|row| (row.assertion.record_id(), row))
        .collect();

    let mut invalidated_by_conclusion: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    > = std::collections::BTreeMap::new();

    let max_passes = rows
        .len()
        .saturating_add(derivations.len())
        .saturating_add(1);
    for _ in 0..max_passes {
        let mut changed = false;
        for deriv in derivations {
            let hits_removed = deriv
                .premises
                .iter()
                .any(|premise| removed_set.contains(premise) || collapsed.contains(premise));
            if !hits_removed {
                continue;
            }
            let entry = invalidated_by_conclusion
                .entry(deriv.conclusion)
                .or_default();
            if entry.insert(deriv.record.record_id) {
                changed = true;
            }
            if collapsed.contains(&deriv.conclusion) {
                continue;
            }
            if let Some(row) = row_by_id.get(&deriv.conclusion) {
                let has_other_surviving_derivation = derivations.iter().any(|other| {
                    other.conclusion == deriv.conclusion
                        && other.is_complete()
                        && !other.premises.is_empty()
                        && other
                            .premises
                            .iter()
                            .all(|p| !removed_set.contains(p) && !collapsed.contains(p))
                });
                let retains_support = !row.surviving_supports.is_empty()
                    || row.has_direct_eligible_evidence
                    || has_other_surviving_derivation;
                if !retains_support {
                    collapsed.insert(deriv.conclusion);
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    let invalidated_vecs = invalidated_by_conclusion
        .into_iter()
        .map(|(conclusion, ids)| (conclusion, ids.into_iter().collect()))
        .collect();
    (collapsed, invalidated_vecs)
}

fn classify_collapse_reason(
    id: mneme_core::RecordId,
    incised_set: &std::collections::BTreeSet<mneme_core::RecordId>,
    broken_supports: &[std::collections::BTreeSet<mneme_core::RecordId>],
    invalidated_derivs: &[mneme_core::RecordId],
) -> &'static str {
    if incised_set.contains(&id) {
        "incised-base-premise"
    } else if !broken_supports.is_empty() {
        "all-minimal-supports-broken"
    } else if !invalidated_derivs.is_empty() {
        "derivation-chain-invalidated"
    } else {
        "justification-collapsed"
    }
}

fn classify_survival_reason(
    row: &AssertionAnalysisRow,
    target: &mneme_memory::AssertionView,
    impacted_subjects: &std::collections::BTreeSet<mneme_core::RecordId>,
    invalidated_derivs: &[mneme_core::RecordId],
) -> Option<&'static str> {
    if row.surviving_supports.is_empty() {
        return None;
    }
    if !row.broken_supports.is_empty() || !invalidated_derivs.is_empty() {
        return Some("alternative-support-antichain");
    }
    let shares_evidence = !row.assertion.evidence.is_disjoint(&target.evidence);
    if shares_evidence {
        return Some("shared-evidence-independent-support");
    }
    if impacted_subjects.contains(&row.assertion.subject) {
        return Some("related-entity-independent-support");
    }
    None
}

fn collect_affected_decisions(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    impacted_assertions: &std::collections::BTreeSet<mneme_core::RecordId>,
    impacted_evidence: &std::collections::BTreeSet<mneme_core::RecordId>,
    invalidated_derivations: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> Result<Vec<serde_json::Value>, String> {
    let mut decisions = Vec::new();
    for envelope in &view.snapshot().records {
        if envelope.kind != mneme_core::RecordKind::Decision
            || envelope.scope != *scope
            || view.is_withdrawn(envelope.record_id)
        {
            continue;
        }
        let Ok(decision) = mneme_memory::DecisionView::parse(envelope.clone()) else {
            continue;
        };
        if matches!(
            decision.decision_kind,
            mneme_memory::DecisionKind::Retraction
        ) {
            continue;
        }
        let mut reasons = Vec::new();
        let mut depends_on = std::collections::BTreeSet::new();
        if impacted_assertions.contains(&decision.target) {
            reasons.push("target-impacted");
            depends_on.insert(decision.target);
        }
        for related_id in &decision.related {
            if impacted_assertions.contains(related_id)
                || invalidated_derivations.contains(related_id)
            {
                if !reasons.contains(&"related-impacted") {
                    reasons.push("related-impacted");
                }
                depends_on.insert(*related_id);
            }
        }
        for ev_id in &decision.evidence {
            if impacted_assertions.contains(ev_id) || impacted_evidence.contains(ev_id) {
                if !reasons.contains(&"evidence-impacted") {
                    reasons.push("evidence-impacted");
                }
                depends_on.insert(*ev_id);
            }
        }
        if reasons.is_empty() {
            continue;
        }
        decisions.push((
            decision.record.record_id,
            decision_json(&decision, &reasons, &depends_on),
        ));
    }
    decisions.sort_by_key(|(id, _)| *id);
    Ok(decisions.into_iter().map(|(_, val)| val).collect())
}

fn assertion_common_map(
    assertion: &mneme_memory::AssertionView,
    eval_at: mneme_core::Timestamp,
) -> serde_json::Map<String, serde_json::Value> {
    let mut map = serde_json::Map::new();
    map.insert("recordId".to_owned(), assertion.record_id().to_hex().into());
    map.insert("subject".to_owned(), assertion.subject.to_hex().into());
    map.insert("predicate".to_owned(), assertion.predicate.clone().into());
    map.insert(
        "value".to_owned(),
        mneme_core::encode_value(&assertion.value),
    );
    map.insert(
        "claimSummary".to_owned(),
        format_claim_summary(assertion).into(),
    );
    map.insert("stance".to_owned(), assertion.stance.name().into());
    map.insert("lifecycle".to_owned(), assertion.lifecycle.symbol().into());
    map.insert(
        "validAtEvalTime".to_owned(),
        valid_time_contains(assertion.valid_time, eval_at).into(),
    );
    map
}

fn target_json(
    assertion: &mneme_memory::AssertionView,
    explanation: &mneme_memory::Explanation,
    eval_at: mneme_core::Timestamp,
) -> serde_json::Value {
    let mut map = assertion_common_map(assertion, eval_at);
    map.insert("origin".to_owned(), assertion.origin.symbol().into());
    map.insert(
        "argumentationStatus".to_owned(),
        explanation.argumentation.status.name().into(),
    );
    map.insert(
        "minimalSupports".to_owned(),
        support_sets_json(&explanation.minimal_supports),
    );
    serde_json::Value::Object(map)
}

fn collapsed_assertion_json(
    assertion: &mneme_memory::AssertionView,
    reason: &str,
    broken_supports: &[std::collections::BTreeSet<mneme_core::RecordId>],
    invalidated_derivations: &[mneme_core::RecordId],
    eval_at: mneme_core::Timestamp,
) -> serde_json::Value {
    let mut map = assertion_common_map(assertion, eval_at);
    map.insert("collapseReason".to_owned(), reason.into());
    map.insert(
        "brokenSupports".to_owned(),
        support_sets_json(broken_supports),
    );
    map.insert(
        "invalidatedDerivations".to_owned(),
        hex_ids(invalidated_derivations).into(),
    );
    serde_json::Value::Object(map)
}

fn surviving_assertion_json(
    assertion: &mneme_memory::AssertionView,
    survival_reason: &str,
    broken_supports: &[std::collections::BTreeSet<mneme_core::RecordId>],
    surviving_supports: &[std::collections::BTreeSet<mneme_core::RecordId>],
    eval_at: mneme_core::Timestamp,
) -> serde_json::Value {
    let mut map = assertion_common_map(assertion, eval_at);
    map.insert("survivalReason".to_owned(), survival_reason.into());
    map.insert(
        "brokenSupports".to_owned(),
        support_sets_json(broken_supports),
    );
    map.insert(
        "survivingSupports".to_owned(),
        support_sets_json(surviving_supports),
    );
    serde_json::Value::Object(map)
}

fn decision_json(
    decision: &mneme_memory::DecisionView,
    reasons: &[&str],
    depends_on: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> serde_json::Value {
    serde_json::json!({
        "recordId": decision.record.record_id.to_hex(),
        "kind": decision.decision_kind.name(),
        "target": decision.target.to_hex(),
        "actor": decision.actor,
        "policy": decision.policy,
        "outcome": decision.outcome,
        "rationale": decision.rationale,
        "inputRevision": decision.input_revision.to_hex(),
        "dependencyReasons": reasons,
        "dependsOn": depends_on.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
    })
}

fn hex_ids(ids: &[mneme_core::RecordId]) -> Vec<String> {
    ids.iter().map(|id| id.to_hex()).collect()
}

fn kernel_contraction_plan_json(
    rev_plan: &mneme_retention::contraction::RevisionPlan,
) -> serde_json::Value {
    let kernels: Vec<Vec<String>> = rev_plan
        .report
        .kernels
        .iter()
        .map(|kernel| hex_ids(kernel))
        .collect();
    let entrenchment: Vec<serde_json::Value> = rev_plan
        .report
        .entrenchment
        .iter()
        .map(|entry| {
            serde_json::json!({
                "recordId": entry.record_id.to_hex(),
                "origin": origin_tier_name(entry.origin),
                "rootCount": entry.root_count,
                "incised": entry.incised,
            })
        })
        .collect();
    serde_json::json!({
        "mode": "plan-only",
        "committed": false,
        "target": rev_plan.report.target.map(|id| id.to_hex()),
        "operationId": rev_plan.plan.operation_id,
        "generation": rev_plan.plan.generation,
        "baseRevision": rev_plan.plan.request.base_revision.to_hex(),
        "conflictingAssertions": hex_ids(&rev_plan.conflicting_assertions),
        "kernels": kernels,
        "incisedPremises": hex_ids(&rev_plan.report.incised_premises),
        "entrenchment": entrenchment,
        "retractedAssertions": hex_ids(&rev_plan.plan.retracted_assertions),
        "invalidatedDerivations": hex_ids(&rev_plan.plan.invalidated_derivations),
        "survivingDerivations": hex_ids(&rev_plan.report.surviving_derivations),
        "survivingAssertions": hex_ids(&rev_plan.plan.surviving_assertions),
        "visitedNodes": rev_plan.report.visited_nodes,
    })
}

fn format_why_not_json(explanation: &mneme_datalog::MissingExplanation) -> serde_json::Value {
    let derived = matches!(explanation.status, mneme_datalog::MissingStatus::Present);
    let mut missing_witnesses = Vec::new();
    let mut undefeated_defeaters = Vec::new();
    let mut rule_buckets: std::collections::BTreeMap<String, RuleBlockerSummary> =
        std::collections::BTreeMap::new();

    // Iterative DFS over the explanation reason tree (no recursion).
    let mut stack: Vec<&mneme_datalog::MissingReason> = explanation.reasons.iter().rev().collect();
    while let Some(reason) = stack.pop() {
        let bucket = reason
            .rule_id
            .as_deref()
            .map(|rule| rule_buckets.entry(rule.to_owned()).or_default());
        let bucket = if let Some(b) = bucket {
            b.reason_kinds.insert(reason.kind.name().to_owned());
            if !reason.detail.is_empty() {
                b.details.insert(reason.detail.clone());
            }
            Some(b)
        } else {
            None
        };
        match reason.kind {
            mneme_datalog::MissingReasonKind::BlockingNegation => {
                undefeated_defeaters.push(serde_json::json!({
                    "ruleId": reason.rule_id,
                    "predicate": reason.predicate,
                    "terms": reason.terms.iter().map(term_json).collect::<Vec<_>>(),
                    "detail": reason.detail,
                    "blockerEpistemic": reason.blocker_epistemic.map(mneme_datalog::EpistemicStatus::name),
                    "blockerSupports": reason.blocker_supports.iter().map(support_summary_json).collect::<Vec<_>>(),
                }));
                if let Some(b) = bucket {
                    b.defeater_count = b.defeater_count.saturating_add(1);
                }
            }
            mneme_datalog::MissingReasonKind::MissingBaseFact
            | mneme_datalog::MissingReasonKind::MissingDerivedFact
            | mneme_datalog::MissingReasonKind::MissingExistentialMatch
            | mneme_datalog::MissingReasonKind::UnmetConstraint
            | mneme_datalog::MissingReasonKind::NoDefiningRules => {
                missing_witnesses.push(serde_json::json!({
                    "kind": reason.kind.name(),
                    "ruleId": reason.rule_id,
                    "predicate": reason.predicate,
                    "terms": reason.terms.iter().map(term_json).collect::<Vec<_>>(),
                    "detail": reason.detail,
                }));
                if let Some(b) = bucket {
                    b.missing_witness_count = b.missing_witness_count.saturating_add(1);
                }
            }
            mneme_datalog::MissingReasonKind::HeadMismatch
            | mneme_datalog::MissingReasonKind::BudgetCutoff
            | mneme_datalog::MissingReasonKind::Cycle => {}
        }
        for child in reason.causes.iter().rev() {
            stack.push(child);
        }
    }

    let blocking_rules: Vec<serde_json::Value> = rule_buckets
        .into_iter()
        .map(|(rule_id, bucket)| {
            serde_json::json!({
                "ruleId": rule_id,
                "reasonKinds": bucket.reason_kinds.into_iter().collect::<Vec<_>>(),
                "missingWitnessCount": bucket.missing_witness_count,
                "defeaterCount": bucket.defeater_count,
                "details": bucket.details.into_iter().collect::<Vec<_>>(),
            })
        })
        .collect();

    serde_json::json!({
        "predicate": explanation.predicate,
        "terms": explanation.terms.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
        "derived": derived,
        "status": explanation.status.name(),
        "missingWitnesses": missing_witnesses,
        "undefeatedDefeaters": undefeated_defeaters,
        "blockingRules": blocking_rules,
        "rawExplanation": raw_explain_missing_json(explanation),
    })
}

#[derive(Default)]
struct RuleBlockerSummary {
    reason_kinds: std::collections::BTreeSet<String>,
    missing_witness_count: u64,
    defeater_count: u64,
    details: std::collections::BTreeSet<String>,
}

fn raw_explain_missing_json(explanation: &mneme_datalog::MissingExplanation) -> serde_json::Value {
    serde_json::json!({
        "predicate": explanation.predicate,
        "terms": explanation.terms.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
        "status": explanation.status.name(),
        "buildStatus": explanation.build_status.name(),
        "requestedRevision": explanation.requested_revision.to_hex(),
        "servedRevision": explanation.served_revision.to_hex(),
        "stale": explanation.stale,
        "generation": explanation.context.eligibility_generation,
        "ruleBundle": {
            "id": explanation.context.rule_bundle_id,
            "version": explanation.context.rule_bundle_version,
        },
        "coverage": explanation.coverage.iter().map(|entry| serde_json::json!({
            "predicate": entry.predicate,
            "status": entry.status.name(),
            "reason": entry.reason,
        })).collect::<Vec<_>>(),
        "presentEpistemic": explanation.present_epistemic.map(mneme_datalog::EpistemicStatus::name),
        "presentSupports": explanation.present_supports.iter().map(support_summary_json).collect::<Vec<_>>(),
        "reasons": explanation.reasons.iter().map(missing_reason_json).collect::<Vec<_>>(),
        "exhaustive": explanation.exhaustive,
        "truncated": explanation.truncated,
        "work": explanation.work,
    })
}

fn missing_reason_json(reason: &mneme_datalog::MissingReason) -> serde_json::Value {
    serde_json::json!({
        "kind": reason.kind.name(),
        "ruleId": reason.rule_id,
        "predicate": reason.predicate,
        "terms": reason.terms.iter().map(term_json).collect::<Vec<_>>(),
        "detail": reason.detail,
        "blockerEpistemic": reason.blocker_epistemic.map(mneme_datalog::EpistemicStatus::name),
        "blockerSupports": reason.blocker_supports.iter().map(support_summary_json).collect::<Vec<_>>(),
        "causes": reason.causes.iter().map(missing_reason_json).collect::<Vec<_>>(),
    })
}

fn support_summary_json(support: &mneme_datalog::Derivation) -> serde_json::Value {
    serde_json::json!({
        "ruleId": support.rule_id,
        "ruleVersion": support.rule_version,
        "premises": support.premises.len(),
        "epistemic": support.epistemic.name(),
        "vaults": support.vaults.iter().collect::<Vec<_>>(),
        "truncated": support.truncated,
    })
}

fn term_json(term: &mneme_datalog::Term) -> serde_json::Value {
    match term {
        mneme_datalog::Term::Variable(name) => serde_json::json!({
            "kind": "variable",
            "name": name,
        }),
        mneme_datalog::Term::Constant(value) => mneme_core::encode_value(value),
    }
}

fn support_sets_json(
    sets: &[std::collections::BTreeSet<mneme_core::RecordId>],
) -> serde_json::Value {
    serde_json::Value::Array(
        sets.iter()
            .map(|set| {
                serde_json::Value::Array(
                    set.iter()
                        .map(|id| serde_json::Value::String(id.to_hex()))
                        .collect(),
                )
            })
            .collect(),
    )
}

fn format_claim_summary(assertion: &mneme_memory::AssertionView) -> String {
    let val = format_value_brief(&assertion.value);
    format!(
        "{} {} {} = {}",
        assertion.stance.name(),
        assertion.subject.to_hex(),
        assertion.predicate,
        val
    )
}

fn format_value_brief(value: &mneme_core::Value) -> String {
    if let Some(text) = value.as_string() {
        return text.to_owned();
    }
    if let Some(sym) = value.as_symbol() {
        return sym.as_str().to_owned();
    }
    mneme_core::encode_value(value).to_string()
}

fn valid_time_contains(valid_time: mneme_core::ValidTime, at: mneme_core::Timestamp) -> bool {
    match valid_time {
        mneme_core::ValidTime::Unknown => true,
        mneme_core::ValidTime::Bounded { start, end } => {
            let after_start = start.is_none_or(|s| at >= s);
            let before_end = end.is_none_or(|e| at <= e);
            after_start && before_end
        }
    }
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

fn open_read_only_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open_read_only(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(|err| {
        format!(
            "failed to open workspace read-only at {}: {err}",
            root.display()
        )
    })
}

fn resolve_eval_timestamp(
    workspace: &mneme_store::Workspace,
    head: mneme_core::WorkspaceRevisionId,
    explicit_at: Option<&str>,
) -> Result<mneme_core::Timestamp, String> {
    if let Some(text) = explicit_at {
        return mneme_core::Timestamp::parse(text.trim())
            .map_err(|msg| format!("invalid --at timestamp {text:?}: {msg}"));
    }
    let revisions = std::collections::BTreeSet::from([head]);
    let commits = workspace
        .revision_commits_for(&revisions)
        .map_err(|err| format!("failed to read head revision metadata: {err}"))?;
    let nanos = commits
        .get(&head)
        .map_or(0_i64, |commit| commit.committed_at_ns);
    Ok(mneme_core::Timestamp::from_nanos(nanos))
}

fn load_view_at(
    workspace: &mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_memory::View, String> {
    let snapshot = workspace
        .snapshot_at(revision, None)
        .map_err(|err| format!("failed to load snapshot at {}: {err}", revision.to_hex()))?;
    let context = mneme_memory::view_context(workspace, &snapshot)
        .map_err(|err| format!("failed to load view context: {err}"))?;
    let suppressions = workspace
        .active_suppressions()
        .map_err(|err| format!("failed to load active suppressions: {err}"))?;
    Ok(mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::Operator))
}

fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, String> {
    let Some((class_name, local)) = text.split_once(':') else {
        return Err(format!(
            "invalid scope {text:?}: expected `<class>:<local>`"
        ));
    };
    let class = mneme_core::ScopeClass::parse(class_name)
        .ok_or_else(|| format!("unknown scope class {class_name:?}"))?;
    mneme_core::ScopeId::new(class, local).map_err(|msg| msg.to_owned())
}

fn read_rule_bundle(path: &std::path::Path) -> Result<mneme_datalog::RuleBundle, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("cannot read rules file {}: {err}", path.display()))?;
    let value = mneme_core::decode_document(&text)
        .map_err(|diag| format!("invalid rule bundle document: {}", diag.message))?;
    mneme_api::parse_bundle(&value, &mneme_core::Path::root())
        .map_err(|err| format!("invalid rule bundle: {}", err.message))
}

fn parse_cli_terms(raw_terms: &[String]) -> Result<Vec<mneme_core::Value>, String> {
    let mut values = Vec::with_capacity(raw_terms.len());
    for raw in raw_terms {
        values.push(parse_cli_value(raw)?);
    }
    Ok(values)
}

fn parse_cli_value(raw: &str) -> Result<mneme_core::Value, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        return mneme_core::decode_document(trimmed)
            .map_err(|diag| format!("invalid tagged JSON term: {}", diag.message));
    }
    if let Some(hex) = trimmed.strip_prefix("record:") {
        let id = mneme_core::RecordId::from_hex(hex.trim())
            .map_err(|msg| format!("invalid record id {hex:?}: {msg}"))?;
        return Ok(id.to_value());
    }
    if let Some(hex) = trimmed.strip_prefix("revision:") {
        let id = mneme_core::RevisionId::from_hex(hex.trim())
            .map_err(|msg| format!("invalid revision id {hex:?}: {msg}"))?;
        return Ok(id.to_value());
    }
    if let Some(sym) = trimmed
        .strip_prefix("symbol:")
        .or_else(|| trimmed.strip_prefix(':'))
    {
        return Ok(mneme_core::Value::symbol(sym.trim()));
    }
    if let Some(text) = trimmed.strip_prefix("string:") {
        return Ok(mneme_core::Value::string(text));
    }
    if let Some(int_text) = trimmed.strip_prefix("int:") {
        let num = int_text
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("invalid integer term {int_text:?}"))?;
        return Ok(mneme_core::Value::integer(num));
    }
    if let Some(bool_text) = trimmed.strip_prefix("bool:") {
        return match bool_text.trim() {
            "true" => Ok(mneme_core::Value::Boolean(true)),
            "false" => Ok(mneme_core::Value::Boolean(false)),
            other => Err(format!("invalid boolean term {other:?}")),
        };
    }
    if let Some(inner) = trimmed
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return Ok(mneme_core::Value::string(inner));
    }
    match trimmed {
        "true" => Ok(mneme_core::Value::Boolean(true)),
        "false" => Ok(mneme_core::Value::Boolean(false)),
        _ => match trimmed.parse::<i64>() {
            Ok(num) => Ok(mneme_core::Value::integer(num)),
            Err(_) => Ok(mneme_core::Value::string(trimmed)),
        },
    }
}

fn build_datalog_limits(args: &WhyNotArgs) -> Result<mneme_datalog::Limits, String> {
    let mut limits = mneme_datalog::Limits::default();
    if let Some(work) = args.build_max_work {
        limits.max_work = work;
    }
    if let Some(rows) = args.build_max_rows {
        limits.max_result_rows = usize::try_from(rows)
            .map_err(|_| "build_max_rows exceeds platform usize".to_owned())?;
    }
    Ok(limits)
}

fn build_explain_limits(args: &WhyNotArgs) -> mneme_datalog::ExplainLimits {
    let mut limits = mneme_datalog::ExplainLimits::default();
    limits.max_work = args.max_work.unwrap_or(limits.max_work);
    limits.max_depth = args.max_depth.unwrap_or(limits.max_depth);
    limits.max_reasons = args.max_reasons.unwrap_or(limits.max_reasons);
    limits
}

fn format_datalog_error(err: mneme_datalog::Error) -> String {
    match err {
        mneme_datalog::Error::InvalidBundle(diagnostics) => diagnostics
            .iter()
            .map(|diag| {
                format!(
                    "{}{}: {}",
                    diag.rule
                        .as_ref()
                        .map(|rule| format!("rule {rule}: "))
                        .unwrap_or_default(),
                    diag.code,
                    diag.message
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mneme_core::{Origin, RecordId, RecordKind, Reference, RevisionId, ScopeId};

    fn rid(seed: u8) -> RecordId {
        RecordId::from_bytes([seed; 16])
    }

    fn rev(seed: u8) -> RevisionId {
        RevisionId::from_bytes([seed; 16])
    }

    fn create_ws(dir: &std::path::Path) -> Result<mneme_store::Workspace, String> {
        let cfg = mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000),
            )),
            faults: Box::new(mneme_store::NoFaults),
        };
        mneme_store::Workspace::create(dir, cfg).map_err(|err| err.to_string())
    }

    fn commit_records(
        ws: &mut mneme_store::Workspace,
        scope: &ScopeId,
        key: &str,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(), String> {
        let base = ws.current_revision().map_err(|err| err.to_string())?;
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "author".to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|err| err.to_string())?;
        Ok(())
    }

    fn entity_draft(seed: u8, scope: &ScopeId, label: &str) -> mneme_store::RecordDraft {
        let sym = mneme_core::Symbol::from;
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: RecordKind::Entity,
            record_id: rid(seed),
            revision_id: rev(seed),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (sym("entity-type"), mneme_core::Value::symbol("concept")),
                (sym("label"), mneme_core::Value::string(label)),
                (sym("properties"), mneme_core::Value::dictionary(Vec::new())),
            ]),
        }
    }

    fn proposed_assertion(
        seed: u8,
        scope: &ScopeId,
        subject: RecordId,
        predicate: &str,
        value: &str,
        origin: Origin,
        evidence: &[Reference],
    ) -> mneme_store::RecordDraft {
        mneme_memory::build_proposed_assertion(
            rid(seed),
            rev(seed),
            scope,
            mneme_memory::ProposedAssertionOptions {
                subject,
                predicate,
                value: mneme_core::Value::string(value),
                stance: mneme_memory::Stance::Affirm,
                origin,
                asserted_by: "author",
                valid_time: mneme_core::ValidTime::always(),
                evidence,
                extraction: None,
                superseded_by: None,
            },
        )
    }

    fn accept_assertion(
        ws: &mut mneme_store::Workspace,
        scope: &ScopeId,
        assertion_id: RecordId,
        dec_seed: u8,
        rev_seed: u8,
        related: &[Reference],
        key: &str,
    ) -> Result<(), String> {
        let base = ws.current_revision().map_err(|err| err.to_string())?;
        let snap = ws.snapshot_at(base, None).map_err(|err| err.to_string())?;
        let env = snap
            .records
            .iter()
            .find(|rec| rec.record_id == assertion_id)
            .cloned()
            .ok_or_else(|| "missing assertion to accept".to_owned())?;
        let dec = mneme_memory::build_decision(
            rid(dec_seed),
            rev(dec_seed),
            scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: assertion_id,
                actor: "reviewer",
                policy: "review/v1",
                input_revision: base,
                outcome: "accepted",
                rationale: "verified in test",
                evidence: &[],
                related,
            },
        );
        let accepted = mneme_memory::build_assertion_revision(
            &env,
            rev(rev_seed),
            mneme_core::Lifecycle::Accepted,
            Reference::local(rid(dec_seed), RecordKind::Decision),
            None,
        );
        commit_records(ws, scope, key, vec![dec, accepted], Vec::new())
    }

    #[test]
    fn counterfactual_blast_radius_classifies_collapse_alt_support_and_decisions(
    ) -> Result<(), String> {
        let temp = tempfile::tempdir().map_err(|err| err.to_string())?;
        let root = temp.path().join("vault");
        let mut ws = create_ws(&root)?;
        let scope = ScopeId::new(mneme_core::ScopeClass::Project, "explore-cf")
            .map_err(|msg| msg.to_owned())?;

        // A (base) -> B -> C (collapses); X (base on E2) + A both -> D (survives with alt support).
        let (e1, e2) = (rid(0x01), rid(0x02));
        let (a_id, b_id, c_id, x_id, d_id) =
            (rid(0x31), rid(0x32), rid(0x33), rid(0x34), rid(0x35));
        let mk_src = |seed: u8, bytes: &[u8], entity: RecordId, path: &str| {
            mneme_memory::build_source(
                rid(seed),
                rev(seed),
                &scope,
                mneme_memory::SourceOptions {
                    bytes,
                    media_type: "text/plain",
                    entity: Some(entity),
                    path_hint: Some(path),
                },
            )
            .map_err(|err| err.to_string())
        };
        let (src_a_draft, src_a_blob) = mk_src(0x11, b"Primary measurement A", e1, "notes/a.txt")?;
        let (src_x_draft, src_x_blob) =
            mk_src(0x12, b"Independent measurement X", e2, "notes/x.txt")?;
        commit_records(
            &mut ws,
            &scope,
            "seed-entities-sources",
            vec![
                entity_draft(0x01, &scope, "SubjectAlpha"),
                entity_draft(0x02, &scope, "SubjectBeta"),
                src_a_draft,
                src_x_draft,
            ],
            vec![src_a_blob, src_x_blob],
        )?;

        let mk_ev = |seed: u8, assertion: RecordId, src_seed: u8, anchor: &str| {
            mneme_memory::build_evidence(
                rid(seed),
                rev(seed),
                &scope,
                mneme_memory::EvidenceOptions {
                    assertion,
                    source: rid(src_seed),
                    source_revision: rev(src_seed),
                    span: None,
                    anchor: Some(anchor),
                    relation: mneme_memory::SupportRelation::Supports,
                    origin: Origin::AuthoredStatement,
                    ancestry: &[],
                },
            )
        };
        let ref_a = [Reference::local(rid(0x21), RecordKind::Evidence)];
        let ref_x = [Reference::local(rid(0x22), RecordKind::Evidence)];
        let (auth, inf) = (Origin::AuthoredStatement, Origin::Inference);
        commit_records(
            &mut ws,
            &scope,
            "propose-assertions",
            vec![
                mk_ev(0x21, a_id, 0x11, "primary-measurement-a"),
                mk_ev(0x22, x_id, 0x12, "independent-measurement-x"),
                proposed_assertion(0x31, &scope, e1, "base-hypothesis", "enabled", auth, &ref_a),
                proposed_assertion(
                    0x34,
                    &scope,
                    e2,
                    "independent-backup",
                    "confirmed",
                    auth,
                    &ref_x,
                ),
                proposed_assertion(0x32, &scope, e1, "derived-step-1", "holds", inf, &[]),
                proposed_assertion(0x33, &scope, e1, "derived-step-2", "holds", inf, &[]),
                proposed_assertion(0x35, &scope, e1, "resilient-conclusion", "safe", inf, &[]),
            ],
            Vec::new(),
        )?;

        accept_assertion(&mut ws, &scope, a_id, 0x41, 0x51, &[], "accept-a")?;
        accept_assertion(&mut ws, &scope, x_id, 0x44, 0x54, &[], "accept-x")?;
        accept_assertion(
            &mut ws,
            &scope,
            b_id,
            0x42,
            0x52,
            &[Reference::local(a_id, RecordKind::Assertion)],
            "accept-b",
        )?;
        accept_assertion(
            &mut ws,
            &scope,
            c_id,
            0x43,
            0x53,
            &[Reference::local(b_id, RecordKind::Assertion)],
            "accept-c",
        )?;
        accept_assertion(&mut ws, &scope, d_id, 0x45, 0x55, &[], "accept-d")?;

        let eval_rev = ws.current_revision().map_err(|err| err.to_string())?;
        let mk_deriv = |seed: u8, conclusion: RecordId, premise: RecordId, rule: &str| {
            mneme_memory::build_derivation(
                rid(seed),
                rev(seed),
                &scope,
                mneme_memory::DerivationOptions {
                    conclusion,
                    premises: &[Reference::local(premise, RecordKind::Assertion)],
                    rule_id: rule,
                    rule_version: 1,
                    evaluation_revision: eval_rev,
                    completeness: "complete",
                },
            )
        };
        commit_records(
            &mut ws,
            &scope,
            "commit-derivations",
            vec![
                mk_deriv(0x61, b_id, a_id, "rule-a-to-b"),
                mk_deriv(0x62, c_id, b_id, "rule-b-to-c"),
                mk_deriv(0x63, d_id, a_id, "rule-a-to-d"),
                mk_deriv(0x64, d_id, x_id, "rule-x-to-d"),
            ],
            Vec::new(),
        )?;

        let rev_before = ws.current_revision().map_err(|err| err.to_string())?;
        let seq_before = ws.current_sequence().map_err(|err| err.to_string())?;
        drop(ws);

        let result = compute_counterfactual(&CounterfactualArgs {
            root: root.clone(),
            scope: scope.to_string(),
            assume_false: a_id.to_hex(),
            at: None,
            max_ancestry_nodes: None,
        })?;
        assert_eq!(result["readOnly"], true);
        assert_eq!(result["target"]["recordId"], a_id.to_hex());

        let extract_ids = |key: &str| -> Result<std::collections::BTreeSet<String>, String> {
            Ok(result[key]
                .as_array()
                .ok_or_else(|| format!("{key} should be array"))?
                .iter()
                .filter_map(|item| item["recordId"].as_str().map(str::to_owned))
                .collect())
        };
        let collapsed = extract_ids("collapsedAssertions")?;
        assert!(collapsed.contains(&b_id.to_hex()));
        assert!(collapsed.contains(&c_id.to_hex()));
        assert!(!collapsed.contains(&d_id.to_hex()));
        assert!(!collapsed.contains(&x_id.to_hex()));

        let surviving = extract_ids("survivingWithAltSupport")?;
        assert!(surviving.contains(&d_id.to_hex()));
        assert!(!surviving.contains(&x_id.to_hex()));

        let decisions = extract_ids("affectedDecisions")?;
        assert!(decisions.contains(&rid(0x41).to_hex()));
        assert!(decisions.contains(&rid(0x42).to_hex()));
        assert!(decisions.contains(&rid(0x43).to_hex()));
        assert!(!decisions.contains(&rid(0x44).to_hex()));

        assert_eq!(result["kernelContractionPlan"]["committed"], false);
        assert_eq!(
            result["kernelContractionPlan"]["incisedPremises"],
            serde_json::json!([a_id.to_hex()])
        );

        let ws_after = open_read_only_workspace(&root)?;
        assert_eq!(
            ws_after.current_revision().map_err(|err| err.to_string())?,
            rev_before
        );
        assert_eq!(
            ws_after.current_sequence().map_err(|err| err.to_string())?,
            seq_before
        );
        Ok(())
    }
}
