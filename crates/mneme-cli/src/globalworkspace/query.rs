//! Narrow Global-Workspace read port (`mneme.global-workspace-bundle.v1`).
//!
//! Queries one pinned committed revision, filters strictly through active
//! non-retracted beliefs at the requested point-in-time, attaches explicit
//! conflict and recent-retraction flags, and strictly bounds both returned item
//! count and serialized byte length.

use std::collections::{BTreeMap, BTreeSet};

use crate::globalworkspace::{
    GLOBAL_WORKSPACE_BUNDLE_SCHEMA, NON_CLAIMS_STATEMENT, SourceRef, WorkspaceError,
    collect_eligible_source_refs, render_claim_value, usize_to_u64,
};

/// Whether explicitly disputed assertions are included alongside accepted beliefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisputedPolicy {
    Exclude,
    Include,
}

/// Input parameters for one bounded Global-Workspace epistemic query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceQueryRequest {
    pub query: String,
    pub scope: Option<mneme_core::ScopeId>,
    pub at: mneme_core::Timestamp,
    pub max_items: u64,
    pub max_bytes: u64,
    pub disputed_policy: DisputedPolicy,
    pub actor: String,
}

/// Hard budget accounting emitted in every workspace bundle.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceBudget {
    pub max_items: u64,
    pub max_bytes: u64,
    pub items_returned: u64,
    pub serialized_bytes: u64,
    pub truncated_by_items: bool,
    pub truncated_by_bytes: bool,
}

/// Aggregate epistemic signals for the queried scope(s) and instant.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EpistemicSummary {
    pub total_active_matches: u64,
    pub retracted_or_superseded_excluded: u64,
    pub provisional_excluded: u64,
    pub conflicted_items: u64,
    pub items_with_recent_retractions: u64,
}

/// Explicit active-claim conflict marker attached to a workspace item.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ConflictFlag {
    pub kind: String,
    pub conflicting_claim_id: String,
    pub subject_id: String,
    pub predicate: String,
}

/// Metadata-only marker noting a retracted/superseded related claim or withdrawn source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct RecentRetractionFlag {
    pub kind: String,
    pub retracted_claim_id: Option<String>,
    pub retracted_source_id: Option<String>,
    pub subject_id: String,
    pub predicate: String,
    pub recorded_at: String,
}

/// Explicit valid-time window of an active claim.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ValidTimeInfo {
    pub kind: String,
    pub start: Option<String>,
    pub end: Option<String>,
}

/// One active, non-retracted, source-attributed claim in the narrow workspace bundle.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceClaimItem {
    pub claim_id: String,
    pub revision_id: String,
    pub subject_id: String,
    pub predicate: String,
    pub claim_text: String,
    pub stance: String,
    pub lifecycle: String,
    pub scope: String,
    pub timestamp: String,
    pub valid_time: ValidTimeInfo,
    pub score: f64,
    pub text_truncated: bool,
    pub source_refs: Vec<SourceRef>,
    pub conflict_flags: Vec<ConflictFlag>,
    pub recent_retraction_flags: Vec<RecentRetractionFlag>,
}

/// Compact deterministic JSON bundle (`mneme.global-workspace-bundle.v1`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceBundle {
    pub schema: String,
    pub non_claims: String,
    pub workspace_revision: String,
    pub eligibility_generation: u64,
    pub query: String,
    pub scope: Option<String>,
    pub at: String,
    pub budget: WorkspaceBudget,
    pub epistemic_summary: EpistemicSummary,
    pub items: Vec<WorkspaceClaimItem>,
}

/// Verified bundle paired with its exact compact UTF-8 JSON bytes (`<= max_bytes`).
#[derive(Clone, Debug, PartialEq)]
pub struct BoundedWorkspaceBundle {
    pub bundle: WorkspaceBundle,
    pub serialized_json: String,
}

#[derive(Clone)]
struct RetractedMeta {
    claim_id: String,
    kind: &'static str,
    recorded_at: String,
}

struct RecallScores {
    assertions: BTreeMap<mneme_core::RecordId, f64>,
    sources: BTreeMap<mneme_core::RecordId, f64>,
}

/// Execute one bounded Global-Workspace epistemic query against a committed Mneme workspace.
pub fn workspace_query(
    workspace: &mut mneme_store::Workspace,
    request: &WorkspaceQueryRequest,
) -> Result<BoundedWorkspaceBundle, WorkspaceError> {
    if request.actor.trim().is_empty() {
        return Err(WorkspaceError::InvalidInput(
            "actor must be non-empty".to_owned(),
        ));
    }

    let suppressions = workspace
        .active_suppressions()
        .map_err(|error| WorkspaceError::Store(error.to_string()))?;

    let view = {
        let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        memory
            .view()
            .map_err(|error| WorkspaceError::Memory(error.to_string()))?
    };

    let revision = view.revision();
    let eligibility_generation = view.snapshot().eligibility_generation;
    let target_scopes = resolve_target_scopes(&view, request.scope.as_ref());
    let scope_set: BTreeSet<mneme_core::ScopeId> = target_scopes.iter().cloned().collect();
    let include_disputed = matches!(request.disputed_policy, DisputedPolicy::Include);

    // Run Mneme's real deterministic lexical recall over the exact pinned revision
    // when a non-empty query string is supplied.
    let recall_scores = collect_recall_scores(
        workspace,
        request,
        revision,
        &target_scopes,
        request.disputed_policy,
    )?;

    // Collect entity labels for lexical matching against subject names.
    let entity_labels = collect_entity_labels(&view, &scope_set);

    // Scan all assertions in the queried scopes to count excluded retracted/provisional
    // claims and build metadata-only recent-retraction lookups (never leaking text).
    let all_assertions = view
        .assertions()
        .map_err(|error| WorkspaceError::Memory(error.to_string()))?;
    let mut retracted_or_superseded_excluded: u64 = 0;
    let mut provisional_excluded: u64 = 0;
    let mut retracted_by_subject_pred: BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    > = BTreeMap::new();
    let mut withdrawn_sources: BTreeSet<mneme_core::RecordId> = suppressions
        .iter()
        .map(|suppression| suppression.target)
        .collect();

    for assertion in &all_assertions {
        if !scope_set.contains(&assertion.record.scope) {
            continue;
        }
        let is_suppressed = view.suppression_for(&assertion.record).is_some()
            || view.is_withdrawn(assertion.record.record_id);
        match assertion.lifecycle {
            mneme_core::Lifecycle::Proposed => {
                provisional_excluded = provisional_excluded.saturating_add(1);
            }
            mneme_core::Lifecycle::Retracted => {
                retracted_or_superseded_excluded =
                    retracted_or_superseded_excluded.saturating_add(1);
                record_retracted_meta(
                    &view,
                    assertion,
                    "related_claim_retracted",
                    &mut retracted_by_subject_pred,
                    &mut withdrawn_sources,
                );
            }
            mneme_core::Lifecycle::Superseded => {
                retracted_or_superseded_excluded =
                    retracted_or_superseded_excluded.saturating_add(1);
                record_retracted_meta(
                    &view,
                    assertion,
                    "related_claim_superseded",
                    &mut retracted_by_subject_pred,
                    &mut withdrawn_sources,
                );
            }
            mneme_core::Lifecycle::Accepted | mneme_core::Lifecycle::Disputed => {
                let (eligible_refs, _) = collect_eligible_source_refs(&view, assertion);
                let evidence_ineligible =
                    !assertion.evidence.is_empty() && eligible_refs.is_empty();
                if is_suppressed || evidence_ineligible {
                    retracted_or_superseded_excluded =
                        retracted_or_superseded_excluded.saturating_add(1);
                    record_retracted_meta(
                        &view,
                        assertion,
                        "related_claim_retracted",
                        &mut retracted_by_subject_pred,
                        &mut withdrawn_sources,
                    );
                }
            }
        }
    }

    // Build active conflict map from Mneme's native conflict engine at `request.at`.
    let conflict_map = collect_conflict_map(&view, &target_scopes, request.at)?;

    // Query active, non-retracted beliefs strictly through `view.current_beliefs`.
    let query_trimmed = request.query.trim();
    let query_lower = query_trimmed.to_lowercase();
    let query_terms: BTreeSet<String> = mneme_recall::lexical_terms(query_trimmed)
        .into_iter()
        .collect();

    let mut ranked: Vec<(f64, i64, WorkspaceClaimItem)> = Vec::new();
    for scope in &target_scopes {
        let belief_view = mneme_memory::BeliefView {
            scope: scope.clone(),
            at: request.at,
            include_hypothetical: false,
            include_disputed,
        };
        let active_beliefs = view
            .current_beliefs(&belief_view)
            .map_err(|error| WorkspaceError::Memory(error.to_string()))?;

        for assertion in active_beliefs {
            // Defense-in-depth guard: never leak retracted, superseded, provisional, or suppressed claims.
            if !is_active_lifecycle(assertion.lifecycle, request.disputed_policy) {
                continue;
            }
            if assertion.superseded_by.is_some()
                || view.suppression_for(&assertion.record).is_some()
                || view.is_withdrawn(assertion.record.record_id)
            {
                continue;
            }

            let (source_refs, withdrawn_claim_sources) =
                collect_eligible_source_refs(&view, &assertion);
            // If the assertion cited evidence and none remains eligible, exclude it.
            if !assertion.evidence.is_empty() && source_refs.is_empty() {
                continue;
            }

            let claim_text = render_claim_value(&assertion.value);
            let subject_label = entity_labels
                .get(&assertion.subject)
                .map(String::as_str)
                .unwrap_or("");

            let score = compute_claim_score(
                query_trimmed,
                &query_lower,
                &query_terms,
                &assertion,
                &claim_text,
                subject_label,
                &source_refs,
                &recall_scores,
            );
            if !query_trimmed.is_empty() && score <= 0.0 {
                continue;
            }

            let mut conflict_flags = conflict_map
                .get(&assertion.record.record_id)
                .cloned()
                .unwrap_or_default();
            if assertion.lifecycle == mneme_core::Lifecycle::Disputed {
                conflict_flags.push(ConflictFlag {
                    kind: "disputed_lifecycle".to_owned(),
                    conflicting_claim_id: assertion.record.record_id.to_hex(),
                    subject_id: assertion.subject.to_hex(),
                    predicate: assertion.predicate.clone(),
                });
            }
            conflict_flags.sort();
            conflict_flags.dedup();

            let recent_retraction_flags = build_retraction_flags(
                &assertion,
                &source_refs,
                &withdrawn_claim_sources,
                &retracted_by_subject_pred,
                &withdrawn_sources,
            );

            let recorded_ts = assertion.record.recorded.at();
            let item = WorkspaceClaimItem {
                claim_id: assertion.record.record_id.to_hex(),
                revision_id: assertion.record.revision_id.to_hex(),
                subject_id: assertion.subject.to_hex(),
                predicate: assertion.predicate.clone(),
                claim_text,
                stance: stance_name(assertion.stance).to_owned(),
                lifecycle: assertion.lifecycle.symbol().to_owned(),
                scope: assertion.record.scope.to_string(),
                timestamp: recorded_ts.to_rfc3339(),
                valid_time: valid_time_info(assertion.valid_time),
                score,
                text_truncated: false,
                source_refs,
                conflict_flags,
                recent_retraction_flags,
            };
            ranked.push((score, recorded_ts.nanos(), item));
        }
    }

    // Deterministic total ordering: score desc, recorded timestamp desc, claim_id asc.
    ranked.sort_by(|left, right| {
        right
            .0
            .total_cmp(&left.0)
            .then_with(|| right.1.cmp(&left.1))
            .then_with(|| left.2.claim_id.cmp(&right.2.claim_id))
    });

    let total_active_matches = usize_to_u64(ranked.len())?;
    let max_items_clamped = request.max_items.min(total_active_matches);
    let max_items_usize = usize::try_from(max_items_clamped).map_err(|_| {
        WorkspaceError::InvalidInput("max_items exceeds platform usize range".to_owned())
    })?;
    let truncated_by_items = total_active_matches > request.max_items;
    let items: Vec<WorkspaceClaimItem> = ranked
        .into_iter()
        .take(max_items_usize)
        .map(|(_, _, item)| item)
        .collect();

    let mut bundle = WorkspaceBundle {
        schema: GLOBAL_WORKSPACE_BUNDLE_SCHEMA.to_owned(),
        non_claims: NON_CLAIMS_STATEMENT.to_owned(),
        workspace_revision: revision.to_hex(),
        eligibility_generation,
        query: request.query.clone(),
        scope: request.scope.as_ref().map(ToString::to_string),
        at: request.at.to_rfc3339(),
        budget: WorkspaceBudget {
            max_items: request.max_items,
            max_bytes: request.max_bytes,
            items_returned: usize_to_u64(items.len())?,
            serialized_bytes: 0,
            truncated_by_items,
            truncated_by_bytes: false,
        },
        epistemic_summary: EpistemicSummary {
            total_active_matches,
            retracted_or_superseded_excluded,
            provisional_excluded,
            conflicted_items: 0,
            items_with_recent_retractions: 0,
        },
        items,
    };

    pack_bundle_within_budget(&mut bundle, request.max_bytes)
}

fn resolve_target_scopes(
    view: &mneme_memory::View,
    explicit_scope: Option<&mneme_core::ScopeId>,
) -> Vec<mneme_core::ScopeId> {
    if let Some(scope) = explicit_scope {
        return vec![scope.clone()];
    }
    let scopes: BTreeSet<mneme_core::ScopeId> = view
        .snapshot()
        .records
        .iter()
        .filter(|record| record.scope.class() != mneme_core::ScopeClass::Hypothesis)
        .map(|record| record.scope.clone())
        .collect();
    scopes.into_iter().collect()
}

fn collect_recall_scores(
    workspace: &mut mneme_store::Workspace,
    request: &WorkspaceQueryRequest,
    revision: mneme_core::WorkspaceRevisionId,
    scopes: &[mneme_core::ScopeId],
    disputed_policy: DisputedPolicy,
) -> Result<RecallScores, WorkspaceError> {
    let include_disputed = matches!(disputed_policy, DisputedPolicy::Include);
    let mut assertions: BTreeMap<mneme_core::RecordId, f64> = BTreeMap::new();
    let mut sources: BTreeMap<mneme_core::RecordId, f64> = BTreeMap::new();
    if request.query.trim().is_empty() || scopes.is_empty() {
        return Ok(RecallScores {
            assertions,
            sources,
        });
    }

    let mut recall_service = mneme_recall::Service::new(workspace);
    for scope in scopes {
        let mut recall_req = mneme_recall::Request::lexical(
            request.actor.clone(),
            scope.clone(),
            revision,
            request.at,
            request.query.clone(),
        );
        recall_req.access = mneme_memory::Access::Operator;
        recall_req.include_disputed = include_disputed;
        recall_req.include_hypothetical = false;
        recall_req.max_items = 256;
        recall_req.max_context_bytes = 262_144;
        recall_req.max_quote_bytes = 4096;
        recall_req.max_time_ms = 5_000;

        let response = recall_service
            .recall(recall_req)
            .map_err(|error| WorkspaceError::Recall(error.to_string()))?;

        for candidate in response.candidates {
            let candidate_score = if candidate.score.is_finite() && candidate.score > 0.0 {
                candidate.score
            } else {
                0.0
            };
            if let Some(assertion_id) = candidate.assertion {
                let entry = assertions.entry(assertion_id).or_insert(0.0);
                *entry = (*entry).max(candidate_score);
            }
            if let Some(source_id) = candidate.source {
                let entry = sources.entry(source_id).or_insert(0.0);
                *entry = (*entry).max(candidate_score);
            }
        }
    }

    Ok(RecallScores {
        assertions,
        sources,
    })
}

fn collect_entity_labels(
    view: &mneme_memory::View,
    scopes: &BTreeSet<mneme_core::ScopeId>,
) -> BTreeMap<mneme_core::RecordId, String> {
    let mut labels = BTreeMap::new();
    for record in &view.snapshot().records {
        if record.kind != mneme_core::RecordKind::Entity || !scopes.contains(&record.scope) {
            continue;
        }
        if let Some(label) = record
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
        {
            labels.insert(record.record_id, label.to_owned());
        }
    }
    labels
}

fn record_retracted_meta(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    kind: &'static str,
    by_subject_pred: &mut BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
    withdrawn_sources: &mut BTreeSet<mneme_core::RecordId>,
) {
    by_subject_pred
        .entry((
            assertion.record.scope.clone(),
            assertion.subject,
            assertion.predicate.clone(),
        ))
        .or_default()
        .push(RetractedMeta {
            claim_id: assertion.record.record_id.to_hex(),
            kind,
            recorded_at: assertion.record.recorded.at().to_rfc3339(),
        });
    for evidence_id in &assertion.evidence {
        if let Ok(evidence) = view.evidence(*evidence_id) {
            let source_suppressed = view.is_withdrawn(evidence.source)
                || view.source(evidence.source).ok().is_some_and(|source| {
                    view.suppression_for(&source.record).is_some()
                        || source.availability == mneme_memory::SourceAvailability::Erased
                });
            if view.is_withdrawn(*evidence_id)
                || view.suppression_for(&evidence.record).is_some()
                || source_suppressed
            {
                withdrawn_sources.insert(evidence.source);
            }
        }
    }
}

fn collect_conflict_map(
    view: &mneme_memory::View,
    scopes: &[mneme_core::ScopeId],
    at: mneme_core::Timestamp,
) -> Result<BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>, WorkspaceError> {
    let mut map: BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>> = BTreeMap::new();
    for scope in scopes {
        let belief = mneme_memory::BeliefView {
            scope: scope.clone(),
            at,
            include_hypothetical: false,
            include_disputed: true,
        };
        // Only genuinely active beliefs (those with valid non-withdrawn evidence basis)
        // participate in active conflicts; retracted or source-withdrawn claims do not.
        let active_ids: BTreeSet<mneme_core::RecordId> = view
            .current_beliefs(&belief)
            .map_err(|error| WorkspaceError::Memory(error.to_string()))?
            .into_iter()
            .filter(|assertion| {
                let (eligible_refs, _) = collect_eligible_source_refs(view, assertion);
                assertion.evidence.is_empty() || !eligible_refs.is_empty()
            })
            .map(|assertion| assertion.record.record_id)
            .collect();

        let groups = view
            .conflicts(&belief)
            .map_err(|error| WorkspaceError::Memory(error.to_string()))?;
        for group in groups {
            let active_group: Vec<&mneme_memory::AssertionView> = group
                .assertions
                .iter()
                .filter(|assertion| active_ids.contains(&assertion.record.record_id))
                .collect();
            for left in &active_group {
                for right in &active_group {
                    if left.record.record_id == right.record.record_id {
                        continue;
                    }
                    let kind = match (left.stance, right.stance) {
                        (mneme_memory::Stance::Affirm, mneme_memory::Stance::Deny)
                        | (mneme_memory::Stance::Deny, mneme_memory::Stance::Affirm) => {
                            "affirm_deny_conflict"
                        }
                        _ => "active_value_conflict",
                    };
                    map.entry(left.record.record_id)
                        .or_default()
                        .push(ConflictFlag {
                            kind: kind.to_owned(),
                            conflicting_claim_id: right.record.record_id.to_hex(),
                            subject_id: group.subject.to_hex(),
                            predicate: group.predicate.clone(),
                        });
                }
            }
        }
    }
    Ok(map)
}

fn build_retraction_flags(
    assertion: &mneme_memory::AssertionView,
    source_refs: &[SourceRef],
    withdrawn_claim_sources: &[mneme_core::RecordId],
    retracted_by_subject_pred: &BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
    withdrawn_sources: &BTreeSet<mneme_core::RecordId>,
) -> Vec<RecentRetractionFlag> {
    let mut flags = Vec::new();
    let claim_hex = assertion.record.record_id.to_hex();
    let subject_hex = assertion.subject.to_hex();

    if let Some(entries) = retracted_by_subject_pred.get(&(
        assertion.record.scope.clone(),
        assertion.subject,
        assertion.predicate.clone(),
    )) {
        for meta in entries {
            if meta.claim_id == claim_hex {
                continue;
            }
            flags.push(RecentRetractionFlag {
                kind: meta.kind.to_owned(),
                retracted_claim_id: Some(meta.claim_id.clone()),
                retracted_source_id: None,
                subject_id: subject_hex.clone(),
                predicate: assertion.predicate.clone(),
                recorded_at: meta.recorded_at.clone(),
            });
        }
    }

    let recorded_at = assertion.record.recorded.at().to_rfc3339();
    for source_id in withdrawn_claim_sources {
        flags.push(RecentRetractionFlag {
            kind: "related_source_retracted".to_owned(),
            retracted_claim_id: None,
            retracted_source_id: Some(source_id.to_hex()),
            subject_id: subject_hex.clone(),
            predicate: assertion.predicate.clone(),
            recorded_at: recorded_at.clone(),
        });
    }

    for source_ref in source_refs {
        if let Ok(source_id) = mneme_core::RecordId::from_hex(&source_ref.source_id)
            && withdrawn_sources.contains(&source_id)
        {
            flags.push(RecentRetractionFlag {
                kind: "related_source_retracted".to_owned(),
                retracted_claim_id: None,
                retracted_source_id: Some(source_ref.source_id.clone()),
                subject_id: subject_hex.clone(),
                predicate: assertion.predicate.clone(),
                recorded_at: recorded_at.clone(),
            });
        }
    }

    flags.sort();
    flags.dedup();
    flags
}

fn is_active_lifecycle(lifecycle: mneme_core::Lifecycle, disputed_policy: DisputedPolicy) -> bool {
    match lifecycle {
        mneme_core::Lifecycle::Accepted => true,
        mneme_core::Lifecycle::Disputed => matches!(disputed_policy, DisputedPolicy::Include),
        mneme_core::Lifecycle::Proposed
        | mneme_core::Lifecycle::Superseded
        | mneme_core::Lifecycle::Retracted => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_claim_score(
    query_trimmed: &str,
    query_lower: &str,
    query_terms: &BTreeSet<String>,
    assertion: &mneme_memory::AssertionView,
    claim_text: &str,
    subject_label: &str,
    source_refs: &[SourceRef],
    recall_scores: &RecallScores,
) -> f64 {
    if query_trimmed.is_empty() {
        return 1.0;
    }

    let mut score = recall_scores
        .assertions
        .get(&assertion.record.record_id)
        .copied()
        .unwrap_or(0.0);

    for source_ref in source_refs {
        if let Ok(source_id) = mneme_core::RecordId::from_hex(&source_ref.source_id)
            && let Some(src_score) = recall_scores.sources.get(&source_id)
        {
            score += *src_score;
        }
    }

    let combined_text = format!("{subject_label} {} {claim_text}", assertion.predicate);
    if !query_terms.is_empty() {
        let doc_terms: BTreeSet<String> = mneme_recall::lexical_terms(&combined_text)
            .into_iter()
            .collect();
        let matched = query_terms
            .iter()
            .filter(|term| doc_terms.contains(*term))
            .count();
        if matched > 0 {
            score += (matched as f64) / (query_terms.len() as f64);
        }
    }

    if !query_lower.is_empty() && combined_text.to_lowercase().contains(query_lower) {
        score += 0.25;
    }

    round_score(score)
}

fn round_score(score: f64) -> f64 {
    if !score.is_finite() || score <= 0.0 {
        return 0.0;
    }
    (score * 1_000_000.0).round() / 1_000_000.0
}

fn stance_name(stance: mneme_memory::Stance) -> &'static str {
    match stance {
        mneme_memory::Stance::Affirm => "affirm",
        mneme_memory::Stance::Deny => "deny",
        mneme_memory::Stance::Hypothesis => "hypothesis",
    }
}

fn valid_time_info(valid_time: mneme_core::ValidTime) -> ValidTimeInfo {
    match valid_time {
        mneme_core::ValidTime::Unknown => ValidTimeInfo {
            kind: "unknown".to_owned(),
            start: None,
            end: None,
        },
        mneme_core::ValidTime::Bounded { start, end } => ValidTimeInfo {
            kind: "bounded".to_owned(),
            start: start.map(mneme_core::Timestamp::to_rfc3339),
            end: end.map(mneme_core::Timestamp::to_rfc3339),
        },
    }
}

/// Strictly enforce `bundle.items.len() <= max_items` and
/// `serialized_json.len() <= max_bytes` with exact `serialized_bytes` fixed-point accounting.
fn pack_bundle_within_budget(
    bundle: &mut WorkspaceBundle,
    max_bytes: u64,
) -> Result<BoundedWorkspaceBundle, WorkspaceError> {
    loop {
        refresh_bundle_counts(bundle)?;
        let serialized = stabilize_serialized_bytes(bundle)?;
        let current_len = usize_to_u64(serialized.len())?;

        if current_len <= max_bytes {
            return Ok(BoundedWorkspaceBundle {
                bundle: bundle.clone(),
                serialized_json: serialized,
            });
        }

        if bundle.items.len() > 1 {
            bundle.items.pop();
            bundle.budget.truncated_by_bytes = true;
            continue;
        }

        if let Some(item) = bundle.items.first_mut() {
            let excess = current_len.saturating_sub(max_bytes);
            if let Some(shortened) = shrink_claim_text(&item.claim_text, excess) {
                item.claim_text = shortened;
                item.text_truncated = true;
                bundle.budget.truncated_by_bytes = true;
                continue;
            }
            bundle.items.clear();
            bundle.budget.truncated_by_bytes = true;
            continue;
        }

        return Err(WorkspaceError::BudgetTooSmall {
            min_bytes: current_len,
            max_bytes,
        });
    }
}

fn refresh_bundle_counts(bundle: &mut WorkspaceBundle) -> Result<(), WorkspaceError> {
    bundle.budget.items_returned = usize_to_u64(bundle.items.len())?;
    let conflicted = bundle
        .items
        .iter()
        .filter(|item| !item.conflict_flags.is_empty())
        .count();
    let with_retractions = bundle
        .items
        .iter()
        .filter(|item| !item.recent_retraction_flags.is_empty())
        .count();
    bundle.epistemic_summary.conflicted_items = usize_to_u64(conflicted)?;
    bundle.epistemic_summary.items_with_recent_retractions = usize_to_u64(with_retractions)?;
    Ok(())
}

/// Converge `bundle.budget.serialized_bytes` so it equals the exact UTF-8 byte length
/// of the emitted compact JSON.
fn stabilize_serialized_bytes(bundle: &mut WorkspaceBundle) -> Result<String, WorkspaceError> {
    let mut rendered = serde_json::to_string(bundle)
        .map_err(|error| WorkspaceError::Serialization(error.to_string()))?;
    for _ in 0..8 {
        let len = usize_to_u64(rendered.len())?;
        if bundle.budget.serialized_bytes == len {
            return Ok(rendered);
        }
        bundle.budget.serialized_bytes = len;
        rendered = serde_json::to_string(bundle)
            .map_err(|error| WorkspaceError::Serialization(error.to_string()))?;
    }
    let final_len = usize_to_u64(rendered.len())?;
    bundle.budget.serialized_bytes = final_len;
    serde_json::to_string(bundle).map_err(|error| WorkspaceError::Serialization(error.to_string()))
}

/// Shorten `text` on a valid UTF-8 boundary, preserving at least 4 bytes plus `"..."`.
fn shrink_claim_text(text: &str, excess_bytes: u64) -> Option<String> {
    let current_bytes = u64::try_from(text.len()).ok()?;
    let min_keep: u64 = 7; // at least 4 content bytes + "..."
    if current_bytes <= min_keep {
        return None;
    }
    let reduction = excess_bytes.max(1);
    let target_total = current_bytes.saturating_sub(reduction);
    if target_total < min_keep {
        return None;
    }
    let target_prefix = usize::try_from(target_total.saturating_sub(3)).ok()?;
    let mut cut = target_prefix.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    if cut < 4 {
        return None;
    }
    let candidate = format!("{}...", &text[..cut]);
    if candidate.len() >= text.len() {
        return None;
    }
    Some(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrink_claim_text_respects_utf8_boundaries() {
        let text = "Service alpha requires TLS 1.3 — verified on port 8443";
        let shortened = shrink_claim_text(text, 12);
        assert!(shortened.is_some());
        if let Some(value) = shortened {
            assert!(value.ends_with("..."));
            assert!(value.len() < text.len());
        }
    }

    #[test]
    fn pack_bundle_rejects_impossibly_small_budget() {
        let mut bundle = WorkspaceBundle {
            schema: GLOBAL_WORKSPACE_BUNDLE_SCHEMA.to_owned(),
            non_claims: NON_CLAIMS_STATEMENT.to_owned(),
            workspace_revision: "0".repeat(64),
            eligibility_generation: 0,
            query: "test".to_owned(),
            scope: Some("project:demo".to_owned()),
            at: "2026-11-24T18:00:00Z".to_owned(),
            budget: WorkspaceBudget {
                max_items: 4,
                max_bytes: 32,
                items_returned: 0,
                serialized_bytes: 0,
                truncated_by_items: false,
                truncated_by_bytes: false,
            },
            epistemic_summary: EpistemicSummary {
                total_active_matches: 0,
                retracted_or_superseded_excluded: 0,
                provisional_excluded: 0,
                conflicted_items: 0,
                items_with_recent_retractions: 0,
            },
            items: Vec::new(),
        };
        let result = pack_bundle_within_budget(&mut bundle, 32);
        assert!(matches!(result, Err(WorkspaceError::BudgetTooSmall { .. })));
    }
}
