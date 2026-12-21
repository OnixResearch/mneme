//! Capability #2: Interactive Counterfactuals — "Assume False" Hansson
//! contraction blast radius and "Why Not?" explain-missing model.
//!
//! Every function opens the workspace strictly read-only
//! (`Workspace::open_read_only`), never commits any barrier or record, and
//! bounds ancestry, explanation, and result sizes.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::{bounded_usize, load_scoped_view_at, open_read_only};
use crate::model::UiError;

/// Default maximum items per list in an [`AssumeFalseReport`].
pub const DEFAULT_MAX_ITEMS: u32 = 128;
/// Hard ceiling on items per list in an [`AssumeFalseReport`].
pub const MAX_COUNTERFACTUAL_ITEMS: u32 = 512;
/// Default ancestry node budget for Hansson kernel enumeration.
pub const DEFAULT_ANCESTRY_BUDGET: u64 = 100_000;
/// Hard ceiling on ancestry node budget.
pub const MAX_ANCESTRY_BUDGET: u64 = 500_000;
/// Default work budget for a Datalog Why-Not query.
pub const DEFAULT_WHY_NOT_WORK: u64 = 50_000;
/// Hard ceiling on work budget for a Datalog Why-Not query.
pub const MAX_WHY_NOT_WORK: u64 = 200_000;
/// Default explanation depth for a Datalog Why-Not query.
pub const DEFAULT_WHY_NOT_DEPTH: u32 = 8;
/// Hard ceiling on explanation depth.
pub const MAX_WHY_NOT_DEPTH: u32 = 32;
/// Default reason limit for a Datalog Why-Not query.
pub const DEFAULT_WHY_NOT_REASONS: u32 = 32;
/// Hard ceiling on reason limit.
pub const MAX_WHY_NOT_REASONS: u32 = 128;

const EXPLAIN_NODE_CAP: usize = 64;
const EXPLAIN_EXCERPT_BYTES: usize = 512;

/// Request for [`assume_false`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssumeFalseRequest {
    pub root: PathBuf,
    pub scope: mneme_core::ScopeId,
    pub target: mneme_core::RecordId,
    pub max_ancestry_nodes: Option<u64>,
    pub max_items: u32,
}

/// Concise summary of one assertion affected by an "Assume False" contraction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterfactualAssertionSummary {
    pub record_id: mneme_core::RecordId,
    pub subject: mneme_core::RecordId,
    pub predicate: String,
    pub value: String,
    pub lifecycle: String,
    pub reason: String,
}

/// Assertion that stays grounded via an independent surviving support set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurvivingAssertionSummary {
    pub record_id: mneme_core::RecordId,
    pub subject: mneme_core::RecordId,
    pub predicate: String,
    pub value: String,
    pub surviving_roots: Vec<String>,
}

/// Decision in scope that rests on the contracted target or a collapsed claim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AffectedDecisionSummary {
    pub record_id: mneme_core::RecordId,
    pub kind: String,
    pub actor: String,
    pub outcome: String,
    pub rationale: String,
    pub target_assertion: mneme_core::RecordId,
}

/// Epistemic entrenchment metadata for one candidate premise in `B ⊥ φ`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntrenchmentEntry {
    pub record_id: mneme_core::RecordId,
    pub origin_tier: String,
    pub root_count: u64,
    pub is_incised: bool,
}

/// Structured summary of the Hansson kernel-contraction plan from
/// `mneme-retention`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelContractionSummary {
    pub kernels: Vec<Vec<mneme_core::RecordId>>,
    pub incised_premises: Vec<mneme_core::RecordId>,
    pub entrenchment: Vec<EntrenchmentEntry>,
    pub invalidated_derivations: Vec<mneme_core::RecordId>,
    pub surviving_derivations: Vec<mneme_core::RecordId>,
    pub visited_nodes: u64,
    pub limitations: Vec<String>,
}

/// Strictly read-only blast radius of assuming one assertion false.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssumeFalseReport {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub scope: mneme_core::ScopeId,
    pub target: CounterfactualAssertionSummary,
    pub collapsed_assertions: Vec<CounterfactualAssertionSummary>,
    pub surviving_with_alt_support: Vec<SurvivingAssertionSummary>,
    pub affected_decisions: Vec<AffectedDecisionSummary>,
    pub kernel_plan: KernelContractionSummary,
    pub truncated: bool,
}

/// Run a non-mutating Hansson kernel contraction ("Assume False") on
/// `request.target` and return its downstream blast radius, surviving
/// alternative-support claims, and affected decisions.
pub fn assume_false(request: &AssumeFalseRequest) -> Result<AssumeFalseReport, UiError> {
    let mut workspace = open_read_only(&request.root)?;
    let base_revision = workspace.current_revision()?;
    let view = load_scoped_view_at(&workspace, &request.scope, Some(base_revision))?;
    let target_assertion = scoped_assertion(&view, request.target, &request.scope)?;

    let budget = request
        .max_ancestry_nodes
        .unwrap_or(DEFAULT_ANCESTRY_BUDGET)
        .clamp(1, MAX_ANCESTRY_BUDGET);
    let max_items = bounded_usize(
        request.max_items,
        DEFAULT_MAX_ITEMS,
        MAX_COUNTERFACTUAL_ITEMS,
    );

    let rev_request = mneme_retention::contraction::RevisionRequest {
        actor: "explore-counterfactual".to_owned(),
        scope: request.scope.clone(),
        base_revision,
        idempotency_key: format!(
            "explore-assume-false-{}-{}",
            request.target.to_hex(),
            base_revision.to_hex()
        ),
        contract_targets: vec![request.target],
        proposed: None,
        policy: mneme_retention::Policy::default(),
        max_ancestry_nodes: Some(budget),
    };

    let rev_plan = mneme_retention::Engine::new(&mut workspace)
        .plan_revision(rev_request)
        .map_err(|error| UiError::State(format!("counterfactual contraction failed: {error}")))?;

    let incised_set: BTreeSet<mneme_core::RecordId> =
        rev_plan.report.incised_premises.iter().copied().collect();
    let invalidated_derivations: BTreeSet<mneme_core::RecordId> = rev_plan
        .plan
        .invalidated_derivations
        .iter()
        .copied()
        .collect();

    let mut collapsed_ids: BTreeSet<mneme_core::RecordId> =
        rev_plan.plan.retracted_assertions.iter().copied().collect();
    collapsed_ids.insert(request.target);

    // Also inspect derivations in scope so any assertion whose only active
    // derivations depend on `collapsed_ids` is accounted for even when the
    // target was proposed rather than already accepted.
    propagate_derivation_collapse(&view, &request.scope, &mut collapsed_ids);

    let mut truncated = false;
    let mut collapsed_assertions = Vec::new();
    for id in &collapsed_ids {
        if *id == request.target {
            continue;
        }
        if collapsed_assertions.len() >= max_items {
            truncated = true;
            break;
        }
        if let Ok(assertion) = scoped_assertion(&view, *id, &request.scope) {
            let reason = if incised_set.contains(id) {
                "selected by entrenchment incision".to_owned()
            } else {
                "loses all grounded support when target is contracted".to_owned()
            };
            collapsed_assertions.push(assertion_summary(&assertion, reason));
        }
    }

    let (surviving_with_alt_support, surviving_cut) = collect_surviving_with_alt_support(
        &view,
        &request.scope,
        &rev_plan,
        &collapsed_ids,
        &incised_set,
        &invalidated_derivations,
        max_items,
    );
    truncated = truncated || surviving_cut;

    let (affected_decisions, decisions_cut) = collect_affected_decisions(
        &view,
        &request.scope,
        &collapsed_ids,
        &incised_set,
        max_items,
    );
    truncated = truncated || decisions_cut;

    let kernel_plan = KernelContractionSummary {
        kernels: rev_plan.report.kernels,
        incised_premises: rev_plan.report.incised_premises,
        entrenchment: rev_plan
            .report
            .entrenchment
            .into_iter()
            .map(|entry| EntrenchmentEntry {
                record_id: entry.record_id,
                origin_tier: format_origin_tier(&entry.origin),
                root_count: entry.root_count,
                is_incised: entry.incised,
            })
            .collect(),
        invalidated_derivations: rev_plan.plan.invalidated_derivations,
        surviving_derivations: rev_plan.report.surviving_derivations,
        visited_nodes: rev_plan.report.visited_nodes,
        limitations: rev_plan.plan.limitations,
    };

    Ok(AssumeFalseReport {
        revision: base_revision,
        scope: request.scope.clone(),
        target: assertion_summary(&target_assertion, "assumed false".to_owned()),
        collapsed_assertions,
        surviving_with_alt_support,
        affected_decisions,
        kernel_plan,
        truncated,
    })
}

fn scoped_assertion(
    view: &mneme_memory::View,
    id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<mneme_memory::AssertionView, UiError> {
    let assertion = view.assertion(id)?;
    if assertion.record.scope != *scope {
        return Err(UiError::Denied);
    }
    if view
        .suppression_for(&assertion.record)
        .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Forgotten)
    {
        return Err(UiError::Denied);
    }
    Ok(assertion)
}

fn assertion_summary(
    assertion: &mneme_memory::AssertionView,
    reason: String,
) -> CounterfactualAssertionSummary {
    CounterfactualAssertionSummary {
        record_id: assertion.record.record_id,
        subject: assertion.subject,
        predicate: assertion.predicate.clone(),
        value: mneme_core::text::render(&assertion.value),
        lifecycle: assertion.lifecycle.symbol().to_owned(),
        reason,
    }
}

fn propagate_derivation_collapse(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    collapsed: &mut BTreeSet<mneme_core::RecordId>,
) {
    let derivations: Vec<mneme_memory::DerivationView> = view
        .snapshot()
        .records
        .iter()
        .filter(|record| {
            record.scope == *scope && record.kind == mneme_core::RecordKind::Derivation
        })
        .filter_map(|record| mneme_memory::DerivationView::parse(record.clone()).ok())
        .collect();

    let mut by_conclusion: std::collections::BTreeMap<
        mneme_core::RecordId,
        Vec<&mneme_memory::DerivationView>,
    > = std::collections::BTreeMap::new();
    for deriv in &derivations {
        by_conclusion
            .entry(deriv.conclusion)
            .or_default()
            .push(deriv);
    }

    // Bounded fixed point over conclusions that depend purely on derivations.
    for _ in 0..=by_conclusion.len() {
        let mut changed = false;
        for (&conclusion, group) in &by_conclusion {
            if collapsed.contains(&conclusion) {
                continue;
            }
            let Ok(assertion) = view.assertion(conclusion) else {
                continue;
            };
            if !assertion.evidence.is_empty() {
                continue;
            }
            let all_hit = group.iter().all(|deriv| {
                deriv
                    .premises
                    .iter()
                    .any(|premise| collapsed.contains(premise))
            });
            if all_hit && collapsed.insert(conclusion) {
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

fn collect_surviving_with_alt_support(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    rev_plan: &mneme_retention::contraction::RevisionPlan,
    collapsed: &BTreeSet<mneme_core::RecordId>,
    incised: &BTreeSet<mneme_core::RecordId>,
    invalidated_derivations: &BTreeSet<mneme_core::RecordId>,
    max_items: usize,
) -> (Vec<SurvivingAssertionSummary>, bool) {
    let mut candidate_ids: BTreeSet<mneme_core::RecordId> =
        rev_plan.plan.surviving_assertions.iter().copied().collect();

    // Also include conclusions of derivations that touched any collapsed or
    // invalidated node, yet are not themselves collapsed.
    for record in &view.snapshot().records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Derivation {
            continue;
        }
        let Ok(deriv) = mneme_memory::DerivationView::parse(record.clone()) else {
            continue;
        };
        let touches_collapsed = invalidated_derivations.contains(&record.record_id)
            || deriv
                .premises
                .iter()
                .any(|premise| collapsed.contains(premise) || incised.contains(premise));
        if touches_collapsed && !collapsed.contains(&deriv.conclusion) {
            candidate_ids.insert(deriv.conclusion);
        }
    }

    let policy = mneme_memory::Policy {
        max_explanation_nodes: EXPLAIN_NODE_CAP,
        max_excerpt_bytes: EXPLAIN_EXCERPT_BYTES,
    };

    let mut surviving = Vec::new();
    let mut truncated = false;
    for id in candidate_ids {
        if collapsed.contains(&id) {
            continue;
        }
        if surviving.len() >= max_items {
            truncated = true;
            break;
        }
        let Ok(assertion) = scoped_assertion(view, id, scope) else {
            continue;
        };
        let surviving_roots = surviving_support_roots(view, id, collapsed, incised, policy);
        if !surviving_roots.is_empty() {
            surviving.push(SurvivingAssertionSummary {
                record_id: id,
                subject: assertion.subject,
                predicate: assertion.predicate,
                value: mneme_core::text::render(&assertion.value),
                surviving_roots,
            });
        }
    }

    (surviving, truncated)
}

fn surviving_support_roots(
    view: &mneme_memory::View,
    assertion_id: mneme_core::RecordId,
    collapsed: &BTreeSet<mneme_core::RecordId>,
    incised: &BTreeSet<mneme_core::RecordId>,
    policy: mneme_memory::Policy,
) -> Vec<String> {
    let Ok(explanation) = view.explain(assertion_id, policy) else {
        return Vec::new();
    };
    let mut roots = BTreeSet::new();
    for support_set in &explanation.minimal_supports {
        let intact = support_set
            .iter()
            .all(|item| !collapsed.contains(item) && !incised.contains(item));
        if intact && !support_set.is_empty() {
            for item in support_set {
                roots.insert(item.to_hex());
            }
        }
    }
    if roots.is_empty() {
        for evidence in &explanation.evidence {
            if !collapsed.contains(&evidence.evidence)
                && !incised.contains(&evidence.evidence)
                && !incised.contains(&evidence.source)
            {
                roots.insert(evidence.source.to_hex());
            }
        }
    }
    roots.into_iter().take(16).collect()
}

fn collect_affected_decisions(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    collapsed: &BTreeSet<mneme_core::RecordId>,
    incised: &BTreeSet<mneme_core::RecordId>,
    max_items: usize,
) -> (Vec<AffectedDecisionSummary>, bool) {
    let mut decisions = Vec::new();
    let mut truncated = false;
    for record in &view.snapshot().records {
        if record.scope != *scope || record.kind != mneme_core::RecordKind::Decision {
            continue;
        }
        if view
            .suppression_for(record)
            .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Forgotten)
        {
            continue;
        }
        let Ok(decision) = mneme_memory::DecisionView::parse(record.clone()) else {
            continue;
        };
        let depends = collapsed.contains(&decision.target)
            || decision.related.iter().any(|id| collapsed.contains(id))
            || decision.evidence.iter().any(|id| incised.contains(id));
        if !depends {
            continue;
        }
        if decisions.len() >= max_items {
            truncated = true;
            break;
        }
        decisions.push(AffectedDecisionSummary {
            record_id: decision.record.record_id,
            kind: decision.decision_kind.name().to_owned(),
            actor: decision.actor,
            outcome: decision.outcome,
            rationale: decision.rationale,
            target_assertion: decision.target,
        });
    }
    decisions.sort_by_key(|decision| decision.record_id.to_hex());
    (decisions, truncated)
}

fn format_origin_tier(tier: &impl std::fmt::Debug) -> String {
    let raw = format!("{tier:?}");
    match raw.as_str() {
        "ModelExtraction" => "model-extraction".to_owned(),
        "Imported" => "imported".to_owned(),
        "Authored" => "authored".to_owned(),
        _ => raw.to_ascii_lowercase(),
    }
}

/// Request for [`explain_why_not`].
#[derive(Clone, Debug)]
pub struct WhyNotRequest {
    pub root: PathBuf,
    pub scope: mneme_core::ScopeId,
    pub actor: String,
    pub revision: Option<mneme_core::WorkspaceRevisionId>,
    pub bundle: mneme_datalog::RuleBundle,
    pub predicate: String,
    pub terms: Vec<mneme_core::Value>,
    pub max_work: u64,
    pub max_depth: u32,
    pub max_reasons: u32,
}

/// Explorer-friendly summary of one recursive Datalog Why-Not cause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhyNotReasonSummary {
    pub kind: String,
    pub rule_id: Option<String>,
    pub predicate: Option<String>,
    pub terms: Vec<String>,
    pub detail: String,
    pub blocker_epistemic: Option<String>,
    pub causes: Vec<WhyNotReasonSummary>,
}

/// Strictly read-only explanation of why a Datalog atom was (or was not)
/// derived in `scope`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhyNotReport {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub scope: mneme_core::ScopeId,
    pub predicate: String,
    pub terms: Vec<String>,
    pub status: String,
    pub build_status: String,
    pub is_derived: bool,
    pub present_epistemic: Option<String>,
    pub missing_witnesses: Vec<WhyNotReasonSummary>,
    pub undefeated_defeaters: Vec<WhyNotReasonSummary>,
    pub blocking_rules: Vec<String>,
    pub all_reasons: Vec<WhyNotReasonSummary>,
    pub exhaustive: bool,
    pub truncated: bool,
    pub work: u64,
}

/// Evaluate `request.bundle` strictly read-only (`publish: false`) and explain
/// why `(request.predicate, request.terms)` is absent or derived.
pub fn explain_why_not(request: &WhyNotRequest) -> Result<WhyNotReport, UiError> {
    if request.predicate.trim().is_empty() {
        return Err(UiError::State(
            "why-not predicate must not be empty".to_owned(),
        ));
    }
    let mut workspace = open_read_only(&request.root)?;
    let revision = match request.revision {
        Some(rev) => rev,
        None => workspace.current_revision()?,
    };
    let max_work = if request.max_work == 0 {
        DEFAULT_WHY_NOT_WORK
    } else {
        request.max_work.min(MAX_WHY_NOT_WORK)
    };
    let max_depth = if request.max_depth == 0 {
        DEFAULT_WHY_NOT_DEPTH
    } else {
        request.max_depth.min(MAX_WHY_NOT_DEPTH)
    };
    let max_reasons = if request.max_reasons == 0 {
        DEFAULT_WHY_NOT_REASONS
    } else {
        request.max_reasons.min(MAX_WHY_NOT_REASONS)
    };

    let datalog_limits = mneme_datalog::Limits {
        max_work,
        ..mneme_datalog::Limits::default()
    };
    let build_request = mneme_datalog::BuildRequest {
        actor: if request.actor.trim().is_empty() {
            "explore-why-not".to_owned()
        } else {
            request.actor.clone()
        },
        scope: request.scope.clone(),
        revision,
        bundle: request.bundle.clone(),
        limits: datalog_limits,
        publish: false,
        incomplete_extents: BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::scopes([request.scope.clone()]),
        at: None,
    };

    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(build_request)
        .map_err(|error| UiError::State(format!("datalog build failed: {error}")))?;
    let explain_request = mneme_datalog::ExplainMissingRequest {
        predicate: request.predicate.clone(),
        terms: request.terms.clone(),
        limits: mneme_datalog::ExplainLimits {
            max_work,
            max_depth,
            max_reasons,
        },
        allow_stale: request.revision.is_some(),
        cancellation: None,
    };
    let explanation = service
        .explain_missing_build(&build, explain_request)
        .map_err(|error| UiError::State(format!("explain-missing failed: {error}")))?;

    let mut missing_witnesses = Vec::new();
    let mut undefeated_defeaters = Vec::new();
    let mut blocking_rules = BTreeSet::new();
    let all_reasons: Vec<WhyNotReasonSummary> = explanation
        .reasons
        .iter()
        .map(|reason| {
            classify_reason(
                reason,
                &mut missing_witnesses,
                &mut undefeated_defeaters,
                &mut blocking_rules,
                0,
            );
            summarize_reason(reason, 0)
        })
        .collect();

    Ok(WhyNotReport {
        revision: explanation.served_revision,
        scope: request.scope.clone(),
        predicate: explanation.predicate,
        terms: explanation
            .terms
            .iter()
            .map(mneme_core::text::render)
            .collect(),
        status: explanation.status.name().to_owned(),
        build_status: explanation.build_status.name().to_owned(),
        is_derived: explanation.status == mneme_datalog::MissingStatus::Present,
        present_epistemic: explanation
            .present_epistemic
            .map(|status| status.name().to_owned()),
        missing_witnesses,
        undefeated_defeaters,
        blocking_rules: blocking_rules.into_iter().collect(),
        all_reasons,
        exhaustive: explanation.exhaustive,
        truncated: explanation.truncated,
        work: explanation.work,
    })
}

fn classify_reason(
    root: &mneme_datalog::MissingReason,
    missing_witnesses: &mut Vec<WhyNotReasonSummary>,
    undefeated_defeaters: &mut Vec<WhyNotReasonSummary>,
    blocking_rules: &mut BTreeSet<String>,
    root_depth: u32,
) {
    let mut stack = vec![(root, root_depth)];
    while let Some((reason, depth)) = stack.pop() {
        if depth > MAX_WHY_NOT_DEPTH {
            continue;
        }
        if let Some(rule_id) = reason.rule_id.as_ref() {
            blocking_rules.insert(rule_id.clone());
        }
        match reason.kind {
            mneme_datalog::MissingReasonKind::MissingBaseFact
            | mneme_datalog::MissingReasonKind::MissingDerivedFact
            | mneme_datalog::MissingReasonKind::MissingExistentialMatch => {
                missing_witnesses.push(summarize_reason(reason, depth));
            }
            mneme_datalog::MissingReasonKind::BlockingNegation => {
                undefeated_defeaters.push(summarize_reason(reason, depth));
            }
            mneme_datalog::MissingReasonKind::UnmetConstraint
            | mneme_datalog::MissingReasonKind::HeadMismatch
            | mneme_datalog::MissingReasonKind::NoDefiningRules
            | mneme_datalog::MissingReasonKind::BudgetCutoff
            | mneme_datalog::MissingReasonKind::Cycle => {}
        }
        let next_depth = depth.saturating_add(1);
        for cause in reason.causes.iter().rev() {
            stack.push((cause, next_depth));
        }
    }
}

fn summarize_reason(root: &mneme_datalog::MissingReason, root_depth: u32) -> WhyNotReasonSummary {
    enum Step<'a> {
        Visit(&'a mneme_datalog::MissingReason, u32),
        Build(&'a mneme_datalog::MissingReason, usize),
    }

    let mut stack = vec![Step::Visit(root, root_depth)];
    let mut completed: Vec<WhyNotReasonSummary> = Vec::new();
    while let Some(step) = stack.pop() {
        match step {
            Step::Visit(reason, depth) => {
                let child_count = if depth >= MAX_WHY_NOT_DEPTH {
                    0
                } else {
                    reason.causes.len()
                };
                stack.push(Step::Build(reason, child_count));
                if child_count > 0 {
                    let next_depth = depth.saturating_add(1);
                    for cause in reason.causes.iter().rev() {
                        stack.push(Step::Visit(cause, next_depth));
                    }
                }
            }
            Step::Build(reason, child_count) => {
                let split_at = completed.len().saturating_sub(child_count);
                let causes = completed.split_off(split_at);
                completed.push(WhyNotReasonSummary {
                    kind: reason.kind.name().to_owned(),
                    rule_id: reason.rule_id.clone(),
                    predicate: reason.predicate.clone(),
                    terms: reason.terms.iter().map(render_term).collect(),
                    detail: reason.detail.clone(),
                    blocker_epistemic: reason
                        .blocker_epistemic
                        .map(|status| status.name().to_owned()),
                    causes,
                });
            }
        }
    }
    match completed.pop() {
        Some(summary) => summary,
        None => WhyNotReasonSummary {
            kind: root.kind.name().to_owned(),
            rule_id: root.rule_id.clone(),
            predicate: root.predicate.clone(),
            terms: root.terms.iter().map(render_term).collect(),
            detail: root.detail.clone(),
            blocker_epistemic: root
                .blocker_epistemic
                .map(|status| status.name().to_owned()),
            causes: Vec::new(),
        },
    }
}

fn render_term(term: &mneme_datalog::Term) -> String {
    match term {
        mneme_datalog::Term::Variable(name) => format!("?{name}"),
        mneme_datalog::Term::Constant(value) => mneme_core::text::render(value),
    }
}
