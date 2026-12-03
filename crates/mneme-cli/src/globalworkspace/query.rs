//! Narrow Global-Workspace read port (`mneme.global-workspace-bundle.v1`).
//!
//! Queries one pinned committed revision, filters strictly through active
//! non-retracted beliefs at the requested point-in-time, attaches explicit
//! conflict and recent-retraction flags, and strictly bounds both returned item
//! count and serialized byte length. A final eligibility recheck rejects stale
//! results; it does not keep the generation fixed during delivery.

fn serialization_error(error: impl std::fmt::Display) -> crate::globalworkspace::WorkspaceError {
    crate::globalworkspace::WorkspaceError::Serialization(error.to_string())
}

/// Whether explicitly disputed assertions are included alongside accepted beliefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisputedPolicy {
    Exclude,
    Include,
}

/// Opt-in ranking policy for Global-Workspace queries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RankingPolicy {
    /// Legacy lexical score with LIFO recorded-timestamp tie-breaking.
    #[default]
    Default,
    /// Snapshot-pure ACT-R/FSRS base-level activation salience computed purely
    /// from ancestry-root-deduplicated committed timestamps `<= request.at`.
    SalienceActR,
}

/// Optional extensions for [`workspace_query_with_options`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkspaceQueryOptions {
    pub ranking_policy: RankingPolicy,
    pub calibration: Option<mneme_recall::CalibrationConfig>,
}

/// Statistical abstention signal derived from an opt-in Conformal Risk Control profile.
///
/// Statistical abstention indicates insufficient pre-RRF score support under the
/// calibrated profile; it NEVER establishes factual absence (`absence_established`
/// is always `false`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AbstentionSignal {
    pub abstained: bool,
    pub profile_digest: String,
    pub threshold: f64,
    pub top_pre_rrf_score: f64,
    pub omitted_below_threshold: u64,
    pub absence_established: bool,
}

/// ACT-R/FSRS salience scale `Delta_0 = 1 day` in nanoseconds.
const SALIENCE_SCALE_NANOS: f64 = 86_400_000_000_000.0;
/// Minimum normalized age floor `epsilon = 1.0` (1 day, matching FSRS day-scale
/// stability) preventing unbounded spikes for just-written single notes.
const SALIENCE_AGE_FLOOR: f64 = 1.0;
/// ACT-R power-law decay exponent `-0.5`.
const SALIENCE_DECAY: f64 = -0.5;
/// Bounded salience prior fusion weight for non-empty lexical queries.
const SALIENCE_PRIOR_WEIGHT: f64 = 0.15;
/// Fallback activation when a claim has zero events `<= request.at`.
const SALIENCE_EMPTY_ACTIVATION: f64 = -10.0;
/// Bounded explanation walk limit for resolving evidence ancestry roots.
const SALIENCE_EXPLAIN_NODES: usize = 4096;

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

/// Read-only Subjective Logic binomial opinion `{ b, d, u, a, conflict }` projected
/// from exact `RootIdentity`-partitioned rational evidence counts.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceOpinion {
    pub b: f64,
    pub d: f64,
    pub u: f64,
    pub a: f64,
    pub conflict: f64,
}

impl Default for WorkspaceOpinion {
    fn default() -> Self {
        let vacuous = mneme_memory::Opinion::vacuous();
        WorkspaceOpinion {
            b: vacuous.b(),
            d: vacuous.d(),
            u: vacuous.u(),
            a: vacuous.a(),
            conflict: vacuous.conflict(),
        }
    }
}

/// Read-only ASPIC+ grounded argumentation verdict attached to a workspace claim.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkspaceArgumentationVerdict {
    pub status: String,
    #[serde(skip_serializing_if = "Vec::is_empty", default = "Vec::new")]
    pub defeats: Vec<String>,
}

impl Default for WorkspaceArgumentationVerdict {
    fn default() -> Self {
        WorkspaceArgumentationVerdict {
            status: "in".to_owned(),
            defeats: Vec::new(),
        }
    }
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salience_activation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub independent_event_count: Option<u64>,
    pub text_truncated: bool,
    pub source_refs: Vec<crate::globalworkspace::SourceRef>,
    pub conflict_flags: Vec<ConflictFlag>,
    pub recent_retraction_flags: Vec<RecentRetractionFlag>,
    #[serde(default)]
    pub argumentation: WorkspaceArgumentationVerdict,
    #[serde(default)]
    pub opinion: WorkspaceOpinion,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abstention_signal: Option<AbstentionSignal>,
    pub items: Vec<WorkspaceClaimItem>,
}

/// Verified bundle paired with its exact compact UTF-8 JSON bytes (`<= max_bytes`).
#[derive(Clone, Debug, PartialEq)]
pub struct BoundedWorkspaceBundle {
    pub bundle: WorkspaceBundle,
    pub serialized_json: String,
}

impl BoundedWorkspaceBundle {
    /// Recheck a packed result against the same workspace before deferred release.
    ///
    /// This is a point-in-time eligibility check, not a lock spanning delivery
    /// or a guarantee that the pinned revision is still the head. Discard the
    /// entire result if the check fails.
    pub fn recheck_eligibility(
        &self,
        workspace: &mneme_store::Workspace,
    ) -> Result<(), crate::globalworkspace::WorkspaceError> {
        recheck_eligibility(workspace, self.bundle.eligibility_generation)
    }
}

#[derive(Clone)]
struct RetractedMeta {
    claim_id: String,
    kind: &'static str,
    recorded_at: String,
}

#[derive(Default)]
struct RecallScores {
    assertions: std::collections::BTreeMap<mneme_core::RecordId, f64>,
    sources: std::collections::BTreeMap<mneme_core::RecordId, f64>,
    pre_rrf_assertions: std::collections::BTreeMap<mneme_core::RecordId, f64>,
    pre_rrf_sources: std::collections::BTreeMap<mneme_core::RecordId, f64>,
    recall_omitted_below_threshold: u64,
}

struct ClaimScoreInput<'a> {
    query_trimmed: &'a str,
    query_lower: &'a str,
    query_terms: &'a std::collections::BTreeSet<String>,
    assertion: &'a mneme_memory::AssertionView,
    claim_text: &'a str,
    subject_label: &'a str,
    source_refs: &'a [crate::globalworkspace::SourceRef],
    recall_scores: &'a RecallScores,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SalienceEventKey {
    Acceptance(mneme_core::RecordId),
    EvidenceRoot(mneme_core::RecordId, mneme_core::RevisionId),
    Episode(mneme_core::RecordId),
}

struct SalienceMetrics {
    activation: f64,
    prior: f64,
    independent_event_count: u64,
}

type EpisodeRefMap = std::collections::BTreeMap<mneme_core::RecordId, Vec<(SalienceEventKey, i64)>>;

/// Pinned revision and resolved policy shared by every phase of one query.
struct PinnedPolicySnapshot {
    view: mneme_memory::View,
    revision: mneme_core::WorkspaceRevisionId,
    eligibility_generation: u64,
    target_scopes: Vec<mneme_core::ScopeId>,
    scope_set: std::collections::BTreeSet<mneme_core::ScopeId>,
    should_include_disputed: bool,
    suppressions: Vec<mneme_store::RetentionSuppression>,
}

/// Metadata-only selection inputs shared by ranking and materialization.
struct CandidateSelection {
    recall_scores: RecallScores,
    entity_labels: std::collections::BTreeMap<mneme_core::RecordId, String>,
    episode_refs: EpisodeRefMap,
    assertion_count: usize,
    exclusions: LifecycleExclusions,
    conflict_map: std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
}

/// Lifecycle scan totals with metadata-only retraction indexes.
struct LifecycleExclusions {
    retracted_or_superseded_excluded: u64,
    provisional_excluded: u64,
    retracted_by_subject_pred: std::collections::BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
    withdrawn_sources: std::collections::BTreeSet<mneme_core::RecordId>,
}

/// One filtered, scored claim held until the report window is materialized.
struct RankedClaim {
    score: f64,
    recorded_at: mneme_core::Timestamp,
    claim_id: String,
    assertion: mneme_memory::AssertionView,
    claim_text: String,
    source_refs: Vec<crate::globalworkspace::SourceRef>,
    withdrawn_claim_sources: Vec<mneme_core::RecordId>,
    salience: Option<SalienceMetrics>,
    epistemics: ClaimEpistemics,
}

struct ClaimEpistemics {
    argumentation: WorkspaceArgumentationVerdict,
    opinion: WorkspaceOpinion,
}

/// Completed ranking pass plus the calibration counters reported in abstention.
struct RankedClaims {
    claims: Vec<RankedClaim>,
    top_pre_rrf_score: f64,
    omitted_below_threshold: u64,
}

/// Bounded item window selected from the full ranked set.
struct ReportWindow {
    total_active_matches: u64,
    max_items_usize: usize,
    truncated_by_items: bool,
}

/// Term filters shared by every scored claim in one ranking pass.
struct TermFilters<'a> {
    trimmed: &'a str,
    lower: &'a str,
    terms: &'a std::collections::BTreeSet<String>,
}

/// Read-only context for ranking one scope's active beliefs.
struct RankingContext<'a> {
    snapshot: &'a PinnedPolicySnapshot,
    selection: &'a CandidateSelection,
    request: &'a WorkspaceQueryRequest,
    options: &'a WorkspaceQueryOptions,
    filters: TermFilters<'a>,
}

/// Read-only context for materializing ranked claims into wire items.
struct MaterializationContext<'a> {
    conflict_map: &'a std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    retracted_by_subject_pred: &'a std::collections::BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
    withdrawn_sources: &'a std::collections::BTreeSet<mneme_core::RecordId>,
}

/// Subject fields shared by every retraction flag built for one claim.
struct RetractionFlagTag<'a> {
    subject_id: &'a str,
    predicate: &'a str,
}

/// The two instants bounding one evidence root's salience event.
#[derive(Clone, Copy)]
struct SalienceTiming {
    at_nanos: i64,
    evidence_nanos: i64,
}

/// Assembly inputs for one bounded workspace bundle.
struct BundleInputs<'a> {
    snapshot: &'a PinnedPolicySnapshot,
    request: &'a WorkspaceQueryRequest,
    window: &'a ReportWindow,
    exclusions: &'a LifecycleExclusions,
    items: Vec<WorkspaceClaimItem>,
    abstention_signal: Option<AbstentionSignal>,
}

/// Execute one bounded Global-Workspace epistemic query against a committed Mneme workspace.
/// Rechecks eligibility after packing; see [`BoundedWorkspaceBundle::recheck_eligibility`].
pub fn workspace_query(
    workspace: &mut mneme_store::Workspace,
    request: &WorkspaceQueryRequest,
) -> Result<BoundedWorkspaceBundle, crate::globalworkspace::WorkspaceError> {
    workspace_query_with_options(workspace, request, &WorkspaceQueryOptions::default())
}

/// Execute one bounded Global-Workspace epistemic query with explicit ranking
/// policy (`RankingPolicy::SalienceActR`) and/or opt-in Conformal Risk Control
/// calibration (`WorkspaceQueryOptions::calibration`). Rechecks eligibility after packing.
pub fn workspace_query_with_options(
    workspace: &mut mneme_store::Workspace,
    request: &WorkspaceQueryRequest,
    options: &WorkspaceQueryOptions,
) -> Result<BoundedWorkspaceBundle, crate::globalworkspace::WorkspaceError> {
    let snapshot = snapshot_pinned_policy(workspace, request)?;
    let selection = select_candidates(workspace, &snapshot, request, options)?;
    let ranking = rank_active_claims(&snapshot, &selection, request, options)?;
    let pinned = snapshot.eligibility_generation;
    let packed = materialize_workspace_bundle(&snapshot, &selection, ranking, request, options);
    recheck_eligibility(workspace, pinned)?;
    packed
}

/// Pin the committed revision and resolve the scopes and policies once per query.
fn snapshot_pinned_policy(
    workspace: &mut mneme_store::Workspace,
    request: &WorkspaceQueryRequest,
) -> Result<PinnedPolicySnapshot, crate::globalworkspace::WorkspaceError> {
    if request.actor.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "actor must be non-empty".to_owned(),
        ));
    }

    let view = {
        let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        memory.view().map_err(memory_error)?
    };

    let revision = view.revision();
    let eligibility_generation = view.snapshot().eligibility_generation;
    let suppressions = workspace.active_suppressions().map_err(store_error)?;
    let target_scopes = resolve_target_scopes(&view, request.scope.as_ref());
    let scope_set: std::collections::BTreeSet<mneme_core::ScopeId> =
        target_scopes.iter().cloned().collect();
    debug_assert!(
        request.scope.is_some()
            || scope_set
                .iter()
                .all(|scope| scope.class() != mneme_core::ScopeClass::Hypothesis)
    );
    debug_assert_eq!(scope_set.len(), target_scopes.len());
    Ok(PinnedPolicySnapshot {
        view,
        revision,
        eligibility_generation,
        target_scopes,
        scope_set,
        should_include_disputed: matches!(request.disputed_policy, DisputedPolicy::Include),
        suppressions,
    })
}

/// Select every metadata-only input the ranking pass needs for this revision.
fn select_candidates(
    workspace: &mut mneme_store::Workspace,
    snapshot: &PinnedPolicySnapshot,
    request: &WorkspaceQueryRequest,
    options: &WorkspaceQueryOptions,
) -> Result<CandidateSelection, crate::globalworkspace::WorkspaceError> {
    let recall_scores = collect_recall_scores(
        workspace,
        RecallInput {
            request,
            revision: snapshot.revision,
            scopes: &snapshot.target_scopes,
            disputed_policy: request.disputed_policy,
            calibration: options.calibration.as_ref(),
        },
    )?;
    let entity_labels = collect_entity_labels(&snapshot.view, &snapshot.scope_set);
    let episode_refs =
        collect_ranked_episode_refs(&snapshot.view, &snapshot.scope_set, request, options);
    let all_assertions = snapshot.view.assertions().map_err(memory_error)?;
    let assertion_count = all_assertions.len();
    let exclusions = collect_lifecycle_exclusions(
        &snapshot.view,
        &snapshot.scope_set,
        &snapshot.suppressions,
        &all_assertions,
    );
    let conflict_map = collect_conflict_map(&snapshot.view, &snapshot.target_scopes, request.at)?;
    debug_assert!(
        episode_refs.is_empty() || matches!(options.ranking_policy, RankingPolicy::SalienceActR)
    );
    debug_assert_eq!(snapshot.scope_set.len(), snapshot.target_scopes.len());
    Ok(CandidateSelection {
        recall_scores,
        entity_labels,
        episode_refs,
        assertion_count,
        exclusions,
        conflict_map,
    })
}

/// Pre-index referencing episodes `<= request.at` only for ACT-R salience.
fn collect_ranked_episode_refs(
    view: &mneme_memory::View,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
    request: &WorkspaceQueryRequest,
    options: &WorkspaceQueryOptions,
) -> EpisodeRefMap {
    if matches!(options.ranking_policy, RankingPolicy::SalienceActR) {
        collect_episode_references(view, scopes, request.at)
    } else {
        std::collections::BTreeMap::new()
    }
}

/// Count excluded lifecycle states and build metadata-only retraction indexes.
fn collect_lifecycle_exclusions(
    view: &mneme_memory::View,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
    suppressions: &[mneme_store::RetentionSuppression],
    assertions: &[mneme_memory::AssertionView],
) -> LifecycleExclusions {
    let mut exclusions = seed_lifecycle_exclusions(suppressions);
    for assertion in assertions {
        if scopes.contains(&assertion.record.scope) {
            classify_assertion(view, assertion, &mut exclusions);
        }
    }
    debug_assert!(
        exclusions
            .retracted_by_subject_pred
            .values()
            .all(|entries| !entries.is_empty())
    );
    exclusions
}

fn seed_lifecycle_exclusions(
    suppressions: &[mneme_store::RetentionSuppression],
) -> LifecycleExclusions {
    LifecycleExclusions {
        retracted_or_superseded_excluded: 0,
        provisional_excluded: 0,
        retracted_by_subject_pred: std::collections::BTreeMap::new(),
        withdrawn_sources: suppressions
            .iter()
            .map(|suppression| suppression.target)
            .collect(),
    }
}

fn classify_assertion(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    exclusions: &mut LifecycleExclusions,
) {
    match assertion.lifecycle {
        mneme_core::Lifecycle::Proposed => {
            exclusions.provisional_excluded = exclusions.provisional_excluded.saturating_add(1);
        }
        mneme_core::Lifecycle::Retracted => {
            exclude_related_claim(view, assertion, "related_claim_retracted", exclusions);
        }
        mneme_core::Lifecycle::Superseded => {
            exclude_related_claim(view, assertion, "related_claim_superseded", exclusions);
        }
        mneme_core::Lifecycle::Accepted | mneme_core::Lifecycle::Disputed => {
            if is_lifecycle_excluded(view, assertion) {
                exclude_related_claim(view, assertion, "related_claim_retracted", exclusions);
            }
        }
    }
}

fn is_lifecycle_excluded(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> bool {
    let is_suppressed = view.suppression_for(&assertion.record).is_some()
        || view.is_withdrawn(assertion.record.record_id);
    is_suppressed || !evidence_basis_eligible(view, assertion)
}

fn exclude_related_claim(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    kind: &'static str,
    exclusions: &mut LifecycleExclusions,
) {
    exclusions.retracted_or_superseded_excluded = exclusions
        .retracted_or_superseded_excluded
        .saturating_add(1);
    record_retracted_meta(
        view,
        assertion,
        kind,
        &mut exclusions.retracted_by_subject_pred,
        &mut exclusions.withdrawn_sources,
    );
}

/// Score and order every active belief in the pinned scopes.
fn rank_active_claims(
    snapshot: &PinnedPolicySnapshot,
    selection: &CandidateSelection,
    request: &WorkspaceQueryRequest,
    options: &WorkspaceQueryOptions,
) -> Result<RankedClaims, crate::globalworkspace::WorkspaceError> {
    let query_trimmed = request.query.trim();
    let query_lower = query_trimmed.to_lowercase();
    let query_terms: std::collections::BTreeSet<String> =
        mneme_recall::lexical_terms(query_trimmed)
            .into_iter()
            .collect();
    let context = RankingContext {
        snapshot,
        selection,
        request,
        options,
        filters: TermFilters {
            trimmed: query_trimmed,
            lower: &query_lower,
            terms: &query_terms,
        },
    };
    let mut ranking = RankedClaims {
        claims: Vec::with_capacity(selection.assertion_count),
        top_pre_rrf_score: 0.0,
        omitted_below_threshold: selection.recall_scores.recall_omitted_below_threshold,
    };
    for scope in &snapshot.target_scopes {
        rank_scope_candidates(&context, scope, &mut ranking)?;
    }
    ranking.claims.sort_by(compare_ranked_claims);
    debug_assert!(
        ranking
            .claims
            .windows(2)
            .all(|pair| compare_ranked_claims(&pair[0], &pair[1]).is_le())
    );
    debug_assert!(ranking.claims.iter().all(|claim| claim.score.is_finite()));
    Ok(ranking)
}

fn rank_scope_candidates(
    context: &RankingContext<'_>,
    scope: &mneme_core::ScopeId,
    ranking: &mut RankedClaims,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    let belief_view = mneme_memory::BeliefView {
        scope: scope.clone(),
        at: context.request.at,
        include_hypothetical: false,
        include_disputed: context.snapshot.should_include_disputed,
    };
    for assertion in context
        .snapshot
        .view
        .current_beliefs(&belief_view)
        .map_err(memory_error)?
    {
        evaluate_claim(context, assertion, ranking)?;
    }
    Ok(())
}

fn evaluate_claim(
    context: &RankingContext<'_>,
    assertion: mneme_memory::AssertionView,
    ranking: &mut RankedClaims,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if !is_active_lifecycle(assertion.lifecycle, context.request.disputed_policy) {
        return Ok(());
    }
    let Some((source_refs, withdrawn_claim_sources)) =
        eligible_claim_sources(&context.snapshot.view, &assertion)
    else {
        return Ok(());
    };
    score_claim(
        context,
        assertion,
        source_refs,
        withdrawn_claim_sources,
        ranking,
    )
}

/// Defense-in-depth eligibility filter before a claim can consume ranking work.
fn eligible_claim_sources(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> Option<(
    Vec<crate::globalworkspace::SourceRef>,
    Vec<mneme_core::RecordId>,
)> {
    if assertion.superseded_by.is_some()
        || view.suppression_for(&assertion.record).is_some()
        || view.is_withdrawn(assertion.record.record_id)
    {
        return None;
    }
    let (source_refs, withdrawn_claim_sources) =
        crate::globalworkspace::collect_eligible_source_refs(view, assertion);
    if !assertion.evidence.is_empty() && source_refs.is_empty() {
        return None;
    }
    Some((source_refs, withdrawn_claim_sources))
}

fn score_claim(
    context: &RankingContext<'_>,
    assertion: mneme_memory::AssertionView,
    source_refs: Vec<crate::globalworkspace::SourceRef>,
    withdrawn_claim_sources: Vec<mneme_core::RecordId>,
    ranking: &mut RankedClaims,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    let claim_text = crate::globalworkspace::render_claim_value(&assertion.value);
    let subject_label = context
        .selection
        .entity_labels
        .get(&assertion.subject)
        .map(String::as_str)
        .unwrap_or("");
    let score_input = ClaimScoreInput {
        query_trimmed: context.filters.trimmed,
        query_lower: context.filters.lower,
        query_terms: context.filters.terms,
        assertion: &assertion,
        claim_text: &claim_text,
        subject_label,
        source_refs: &source_refs,
        recall_scores: &context.selection.recall_scores,
    };
    let base_score = compute_claim_score(&score_input);
    if !context.filters.trimmed.is_empty() && base_score <= 0.0 {
        return Ok(());
    }
    if !passes_calibration_gate(context, &score_input, ranking) {
        return Ok(());
    }
    let salience = salience_for(context, &assertion);
    let score = match &salience {
        None => base_score,
        Some(metrics) if context.filters.trimmed.is_empty() => round_score(metrics.prior),
        Some(metrics) => round_score(base_score + SALIENCE_PRIOR_WEIGHT * metrics.prior),
    };
    debug_assert!(score.is_finite());
    debug_assert_eq!(
        salience.is_some(),
        matches!(context.options.ranking_policy, RankingPolicy::SalienceActR)
    );
    // A malformed opinion must fail the same query regardless of the item budget.
    let epistemics = claim_epistemics(&context.snapshot.view, assertion.record.record_id)?;
    let recorded_at = assertion.record.recorded.at();
    ranking.claims.push(RankedClaim {
        score,
        recorded_at,
        claim_id: assertion.record.record_id.to_hex(),
        assertion,
        claim_text,
        source_refs,
        withdrawn_claim_sources,
        salience,
        epistemics,
    });
    Ok(())
}

fn claim_epistemics(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
) -> Result<ClaimEpistemics, crate::globalworkspace::WorkspaceError> {
    let argumentation = claim_argumentation(view, claim)?;
    let raw_opinion = view.opinion(claim).map_err(memory_error)?;
    Ok(ClaimEpistemics {
        argumentation,
        opinion: WorkspaceOpinion {
            b: raw_opinion.b(),
            d: raw_opinion.d(),
            u: raw_opinion.u(),
            a: raw_opinion.a(),
            conflict: raw_opinion.conflict(),
        },
    })
}

fn passes_calibration_gate(
    context: &RankingContext<'_>,
    score_input: &ClaimScoreInput<'_>,
    ranking: &mut RankedClaims,
) -> bool {
    let Some(calibration) = &context.options.calibration else {
        return true;
    };
    if context.filters.trimmed.is_empty() {
        return true;
    }
    let pre_rrf = compute_claim_pre_rrf_score(score_input);
    ranking.top_pre_rrf_score = ranking.top_pre_rrf_score.max(pre_rrf);
    if pre_rrf < calibration.score_threshold() {
        ranking.omitted_below_threshold = ranking.omitted_below_threshold.saturating_add(1);
        return false;
    }
    true
}

fn salience_for(
    context: &RankingContext<'_>,
    assertion: &mneme_memory::AssertionView,
) -> Option<SalienceMetrics> {
    match context.options.ranking_policy {
        RankingPolicy::Default => None,
        RankingPolicy::SalienceActR => Some(compute_salience_actr(
            &context.snapshot.view,
            assertion,
            &context.selection.episode_refs,
            context.request.at,
        )),
    }
}

/// Deterministic total ordering: score desc, recorded timestamp desc, claim_id asc.
fn compare_ranked_claims(left: &RankedClaim, right: &RankedClaim) -> std::cmp::Ordering {
    right
        .score
        .total_cmp(&left.score)
        .then_with(|| right.recorded_at.nanos().cmp(&left.recorded_at.nanos()))
        .then_with(|| left.claim_id.cmp(&right.claim_id))
}

/// Bound the report window, materialize selected items, and pack the bundle.
fn materialize_workspace_bundle(
    snapshot: &PinnedPolicySnapshot,
    selection: &CandidateSelection,
    ranking: RankedClaims,
    request: &WorkspaceQueryRequest,
    options: &WorkspaceQueryOptions,
) -> Result<BoundedWorkspaceBundle, crate::globalworkspace::WorkspaceError> {
    let RankedClaims {
        claims,
        top_pre_rrf_score,
        omitted_below_threshold,
    } = ranking;
    let window = select_report_window(claims.len(), request)?;
    let context = materialization_context(selection);
    let items: Vec<WorkspaceClaimItem> = claims
        .into_iter()
        .take(window.max_items_usize)
        .map(|claim| materialize_claim(&context, claim))
        .collect();
    let abstention_signal =
        build_abstention_signal(options, &items, top_pre_rrf_score, omitted_below_threshold);
    let bundle_inputs = BundleInputs {
        snapshot,
        request,
        window: &window,
        exclusions: &selection.exclusions,
        items,
        abstention_signal,
    };
    let bundle = build_workspace_bundle(bundle_inputs)?;
    debug_assert_eq!(bundle.budget.truncated_by_items, window.truncated_by_items);
    debug_assert!(bundle.items.len() <= window.max_items_usize);
    pack_bundle_within_budget(bundle, request.max_bytes)
}

fn select_report_window(
    ranked_len: usize,
    request: &WorkspaceQueryRequest,
) -> Result<ReportWindow, crate::globalworkspace::WorkspaceError> {
    let total_active_matches = crate::globalworkspace::usize_to_u64(ranked_len)?;
    let max_items_clamped = request.max_items.min(total_active_matches);
    let max_items_usize = usize::try_from(max_items_clamped).map_err(|_| {
        crate::globalworkspace::WorkspaceError::InvalidInput(
            "max_items exceeds platform usize range".to_owned(),
        )
    })?;
    Ok(ReportWindow {
        total_active_matches,
        max_items_usize,
        truncated_by_items: total_active_matches > request.max_items,
    })
}

fn materialization_context(selection: &CandidateSelection) -> MaterializationContext<'_> {
    MaterializationContext {
        conflict_map: &selection.conflict_map,
        retracted_by_subject_pred: &selection.exclusions.retracted_by_subject_pred,
        withdrawn_sources: &selection.exclusions.withdrawn_sources,
    }
}

/// Materialize one ranked claim with its evidence flags, verdict, and opinion.
fn materialize_claim(
    context: &MaterializationContext<'_>,
    claim: RankedClaim,
) -> WorkspaceClaimItem {
    let RankedClaim {
        score,
        recorded_at,
        claim_id,
        assertion,
        claim_text,
        source_refs,
        withdrawn_claim_sources,
        salience,
        epistemics,
    } = claim;
    let conflict_flags = build_conflict_flags(context.conflict_map, &assertion);
    let recent_retraction_flags = build_retraction_flags(
        &assertion,
        &source_refs,
        &withdrawn_claim_sources,
        context.retracted_by_subject_pred,
        context.withdrawn_sources,
    );
    debug_assert!(conflict_flags.windows(2).all(|pair| pair[0] < pair[1]));
    debug_assert!(
        recent_retraction_flags
            .windows(2)
            .all(|pair| pair[0] < pair[1])
    );
    WorkspaceClaimItem {
        claim_id,
        revision_id: assertion.record.revision_id.to_hex(),
        subject_id: assertion.subject.to_hex(),
        predicate: assertion.predicate.clone(),
        claim_text,
        stance: stance_text(assertion.stance),
        lifecycle: lifecycle_text(assertion.lifecycle),
        scope: scope_text(&assertion.record.scope),
        timestamp: recorded_at.to_rfc3339(),
        valid_time: valid_time_info(assertion.valid_time),
        score,
        salience_activation: salience.as_ref().map(|metrics| metrics.activation),
        independent_event_count: salience
            .as_ref()
            .map(|metrics| metrics.independent_event_count),
        text_truncated: false,
        source_refs,
        conflict_flags,
        recent_retraction_flags,
        argumentation: epistemics.argumentation,
        opinion: epistemics.opinion,
    }
}

fn build_conflict_flags(
    conflict_map: &std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    assertion: &mneme_memory::AssertionView,
) -> Vec<ConflictFlag> {
    let mut flags = conflict_map
        .get(&assertion.record.record_id)
        .cloned()
        .unwrap_or_default();
    if assertion.lifecycle == mneme_core::Lifecycle::Disputed {
        flags.push(disputed_conflict_flag(assertion));
    }
    flags.sort();
    flags.dedup();
    flags
}

fn build_abstention_signal(
    options: &WorkspaceQueryOptions,
    items: &[WorkspaceClaimItem],
    top_pre_rrf_score: f64,
    omitted_below_threshold: u64,
) -> Option<AbstentionSignal> {
    options
        .calibration
        .as_ref()
        .map(|calibration| AbstentionSignal {
            abstained: items.is_empty(),
            profile_digest: calibration.profile_digest.clone(),
            threshold: calibration.score_threshold(),
            top_pre_rrf_score: round_score(top_pre_rrf_score),
            omitted_below_threshold,
            // Statistical abstention is NEVER factual absence.
            absence_established: false,
        })
}

fn build_workspace_bundle(
    inputs: BundleInputs<'_>,
) -> Result<WorkspaceBundle, crate::globalworkspace::WorkspaceError> {
    let items_returned = inputs.items.len();
    Ok(WorkspaceBundle {
        schema: crate::globalworkspace::GLOBAL_WORKSPACE_BUNDLE_SCHEMA.to_owned(),
        non_claims: crate::globalworkspace::NON_CLAIMS_STATEMENT.to_owned(),
        workspace_revision: inputs.snapshot.revision.to_hex(),
        eligibility_generation: inputs.snapshot.eligibility_generation,
        query: inputs.request.query.clone(),
        scope: inputs.request.scope.as_ref().map(ToString::to_string),
        at: inputs.request.at.to_rfc3339(),
        budget: build_workspace_budget(inputs.request, inputs.window, items_returned)?,
        epistemic_summary: build_epistemic_summary(inputs.window, inputs.exclusions),
        abstention_signal: inputs.abstention_signal,
        items: inputs.items,
    })
}

fn build_workspace_budget(
    request: &WorkspaceQueryRequest,
    window: &ReportWindow,
    items_len: usize,
) -> Result<WorkspaceBudget, crate::globalworkspace::WorkspaceError> {
    Ok(WorkspaceBudget {
        max_items: request.max_items,
        max_bytes: request.max_bytes,
        items_returned: crate::globalworkspace::usize_to_u64(items_len)?,
        serialized_bytes: 0,
        truncated_by_items: window.truncated_by_items,
        truncated_by_bytes: false,
    })
}

fn build_epistemic_summary(
    window: &ReportWindow,
    exclusions: &LifecycleExclusions,
) -> EpistemicSummary {
    EpistemicSummary {
        total_active_matches: window.total_active_matches,
        retracted_or_superseded_excluded: exclusions.retracted_or_superseded_excluded,
        provisional_excluded: exclusions.provisional_excluded,
        conflicted_items: 0,
        items_with_recent_retractions: 0,
    }
}

fn recheck_eligibility(
    workspace: &mneme_store::Workspace,
    pinned: u64,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    // Read-only handles can use SQLite's immutable mode when opened without a
    // live WAL. Reopen so a WAL created since the original open is visible.
    let current = if workspace.is_read_only() {
        mneme_store::Workspace::open_read_only(workspace.root(), read_only_config())
            .and_then(|live| live.eligibility_generation())
    } else {
        workspace.eligibility_generation()
    }
    .map_err(store_error)?;
    if current != pinned {
        return Err(crate::globalworkspace::WorkspaceError::StaleEligibility { pinned, current });
    }
    Ok(())
}

fn read_only_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn store_error(error: mneme_store::Failure) -> crate::globalworkspace::WorkspaceError {
    match error {
        mneme_store::Failure::BarrierAdvanced { pinned, current } => {
            crate::globalworkspace::WorkspaceError::StaleEligibility { pinned, current }
        }
        other => crate::globalworkspace::WorkspaceError::Store(other.to_string()),
    }
}

fn memory_error(error: mneme_memory::EvidenceError) -> crate::globalworkspace::WorkspaceError {
    match error {
        mneme_memory::EvidenceError::Store(error) => store_error(error),
        other => crate::globalworkspace::WorkspaceError::Memory(other.to_string()),
    }
}

fn recall_error(error: mneme_recall::QueryError) -> crate::globalworkspace::WorkspaceError {
    match error {
        mneme_recall::QueryError::BarrierAdvanced { pinned, current } => {
            crate::globalworkspace::WorkspaceError::StaleEligibility { pinned, current }
        }
        mneme_recall::QueryError::Store(error) => store_error(error),
        mneme_recall::QueryError::Engine(error) => memory_error(error),
        other => crate::globalworkspace::WorkspaceError::Recall(other.to_string()),
    }
}

fn resolve_target_scopes(
    view: &mneme_memory::View,
    explicit_scope: Option<&mneme_core::ScopeId>,
) -> Vec<mneme_core::ScopeId> {
    if let Some(scope) = explicit_scope {
        return vec![scope.clone()];
    }
    let scopes: std::collections::BTreeSet<mneme_core::ScopeId> = view
        .snapshot()
        .records
        .iter()
        .filter(|record| record.scope.class() != mneme_core::ScopeClass::Hypothesis)
        .map(|record| record.scope.clone())
        .collect();
    scopes.into_iter().collect()
}

struct RecallInput<'a> {
    request: &'a WorkspaceQueryRequest,
    revision: mneme_core::WorkspaceRevisionId,
    scopes: &'a [mneme_core::ScopeId],
    disputed_policy: DisputedPolicy,
    calibration: Option<&'a mneme_recall::CalibrationConfig>,
}

fn collect_recall_scores(
    workspace: &mut mneme_store::Workspace,
    query: RecallInput<'_>,
) -> Result<RecallScores, crate::globalworkspace::WorkspaceError> {
    let mut scores = RecallScores::default();
    if query.request.query.trim().is_empty() || query.scopes.is_empty() {
        return Ok(scores);
    }

    let score_mode = query.calibration.and_then(|cfg| cfg.score_mode);
    let mut recall_service = mneme_recall::Service::new(workspace);
    for scope in query.scopes {
        let recall_req = recall_request(&query, scope);
        let response = recall_service.recall(recall_req).map_err(recall_error)?;
        merge_recall_candidates(&response, score_mode, &mut scores)?;
    }

    Ok(scores)
}

fn recall_request(query: &RecallInput<'_>, scope: &mneme_core::ScopeId) -> mneme_recall::Request {
    let mut request = mneme_recall::Request::lexical(
        query.request.actor.clone(),
        scope.clone(),
        query.revision,
        query.request.at,
        query.request.query.clone(),
    );
    configure_recall_request(&mut request, query.calibration, query.disputed_policy);
    request
}

fn configure_recall_request(
    request: &mut mneme_recall::Request,
    calibration: Option<&mneme_recall::CalibrationConfig>,
    disputed_policy: DisputedPolicy,
) {
    request.access = mneme_memory::Access::Operator;
    request.include_disputed = matches!(disputed_policy, DisputedPolicy::Include);
    request.include_hypothetical = false;
    request.max_items = 256;
    request.max_context_bytes = 262_144;
    request.max_quote_bytes = 4096;
    request.max_time_ms = 5_000;
    request.calibration = calibration.cloned();
}

fn merge_recall_candidates(
    response: &mneme_recall::Response,
    score_mode: Option<mneme_recall::Mode>,
    scores: &mut RecallScores,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    let omitted = response
        .omissions
        .iter()
        .filter(|omission| omission.reason == "below-conformal-threshold")
        .count();
    scores.recall_omitted_below_threshold = scores
        .recall_omitted_below_threshold
        .saturating_add(crate::globalworkspace::usize_to_u64(omitted)?);

    for candidate in &response.candidates {
        merge_recall_candidate(candidate, score_mode, scores);
    }
    Ok(())
}

fn merge_recall_candidate(
    candidate: &mneme_recall::Candidate,
    score_mode: Option<mneme_recall::Mode>,
    scores: &mut RecallScores,
) {
    let candidate_score = normalized_candidate_score(candidate);
    let pre_rrf = mneme_recall::pre_rrf_normalized_score(candidate, score_mode);
    if let Some(assertion_id) = candidate.assertion {
        update_best(&mut scores.assertions, assertion_id, candidate_score);
        update_best(&mut scores.pre_rrf_assertions, assertion_id, pre_rrf);
    }
    if let Some(source_id) = candidate.source {
        update_best(&mut scores.sources, source_id, candidate_score);
        update_best(&mut scores.pre_rrf_sources, source_id, pre_rrf);
    }
}

fn normalized_candidate_score(candidate: &mneme_recall::Candidate) -> f64 {
    if candidate.score.is_finite() && candidate.score > 0.0 {
        candidate.score
    } else {
        0.0
    }
}

fn update_best(
    scores: &mut std::collections::BTreeMap<mneme_core::RecordId, f64>,
    record_id: mneme_core::RecordId,
    value: f64,
) {
    let entry = scores.entry(record_id).or_insert(0.0);
    *entry = (*entry).max(value);
}

fn compute_claim_pre_rrf_score(input: &ClaimScoreInput<'_>) -> f64 {
    let mut best = input
        .recall_scores
        .pre_rrf_assertions
        .get(&input.assertion.record.record_id)
        .copied()
        .unwrap_or(0.0);
    for source_ref in input.source_refs {
        if let Ok(source_id) = mneme_core::RecordId::from_hex(&source_ref.source_id)
            && let Some(&src_score) = input.recall_scores.pre_rrf_sources.get(&source_id)
        {
            best = best.max(src_score);
        }
    }
    if best > 0.0 || input.query_terms.is_empty() {
        return best;
    }
    pre_rrf_fallback_coverage(input)
}

fn pre_rrf_fallback_coverage(input: &ClaimScoreInput<'_>) -> f64 {
    // Fallback when recall omitted candidates before reaching globalworkspace:
    // conservative pre-RRF term coverage ratio in [0, 1] only if recall did not
    // already supply a score for this claim or its sources.
    let combined_text = format!(
        "{} {} {}",
        input.subject_label, input.assertion.predicate, input.claim_text
    );
    let matched = matched_term_count(input.query_terms, &combined_text);
    if matched == 0 {
        0.0
    } else {
        // Scale down below production BM25F so recall-omitted stopword matches
        // cannot bypass an abstention threshold.
        ((matched as f64) / (input.query_terms.len() as f64)) * 0.5
    }
}

fn collect_episode_references(
    view: &mneme_memory::View,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
    at: mneme_core::Timestamp,
) -> EpisodeRefMap {
    let t_at = at.nanos();
    let mut map: EpisodeRefMap = std::collections::BTreeMap::new();
    for record in &view.snapshot().records {
        let Some((episode, ep_ts)) = episode_event_time(view, scopes, record, t_at) else {
            continue;
        };
        let event_key = episode_event_key(view, &episode, record.record_id);
        for &target_id in &episode.related {
            map.entry(target_id).or_default().push((event_key, ep_ts));
        }
    }
    map
}

fn episode_event_time(
    view: &mneme_memory::View,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
    record: &mneme_core::RecordEnvelope,
    t_at: i64,
) -> Option<(mneme_memory::EpisodeView, i64)> {
    if record.kind != mneme_core::RecordKind::Episode || !scopes.contains(&record.scope) {
        return None;
    }
    if view.suppression_for(record).is_some() || view.is_withdrawn(record.record_id) {
        return None;
    }
    let ep_ts = record.recorded.at().nanos();
    if ep_ts > t_at {
        return None;
    }
    let episode = mneme_memory::EpisodeView::parse(record.clone()).ok()?;
    Some((episode, ep_ts))
}

fn episode_event_key(
    view: &mneme_memory::View,
    episode: &mneme_memory::EpisodeView,
    episode_id: mneme_core::RecordId,
) -> SalienceEventKey {
    episode
        .source
        .and_then(|src_id| view.record(src_id).ok())
        .and_then(|src_rec| {
            let pin = mneme_core::SourcePin::new(src_rec.record_id, src_rec.revision_id);
            let roots = view.source_roots(pin).ok()?;
            let &(root_id, root_rev) = roots.iter().next()?;
            Some(SalienceEventKey::EvidenceRoot(root_id, root_rev))
        })
        .unwrap_or(SalienceEventKey::Episode(episode_id))
}

/// Acceptance decision timestamp for `decision_id`, when the decision record is
/// present, active, and an acceptance.
fn accepted_decision_event(
    view: &mneme_memory::View,
    decision_id: mneme_core::RecordId,
) -> Option<i64> {
    let decision_record = view.record(decision_id).ok()?;
    if view.suppression_for(decision_record).is_some() || view.is_withdrawn(decision_id) {
        return None;
    }
    let decision = mneme_memory::DecisionView::parse(decision_record.clone()).ok()?;
    if decision.decision_kind != mneme_memory::DecisionKind::Acceptance {
        return None;
    }
    Some(decision.record.recorded.at().nanos())
}

fn compute_salience_actr(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    episode_refs: &EpisodeRefMap,
    at: mneme_core::Timestamp,
) -> SalienceMetrics {
    let t_at = at.nanos();
    let mut events: std::collections::BTreeMap<SalienceEventKey, i64> =
        std::collections::BTreeMap::new();
    record_acceptance_event(view, assertion, t_at, &mut events);
    record_evidence_events(view, assertion, t_at, &mut events);
    record_episode_events(episode_refs, assertion, t_at, &mut events);
    salience_metrics_from_events(t_at, &events)
}

/// Record the acceptance decision timestamp `<= t_at`, preferring the decision record.
fn record_acceptance_event(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    t_at: i64,
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
) {
    if let Some((decision_id, ts)) = accepted_acceptance_event(view, assertion, t_at) {
        record_earliest_event(events, SalienceEventKey::Acceptance(decision_id), ts);
        return;
    }
    let recorded = assertion.record.recorded.at().nanos();
    if recorded <= t_at {
        record_earliest_event(
            events,
            SalienceEventKey::Acceptance(assertion.record.record_id),
            recorded,
        );
    }
}

fn accepted_acceptance_event(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    t_at: i64,
) -> Option<(mneme_core::RecordId, i64)> {
    let decision_id = assertion.decision?;
    let ts = accepted_decision_event(view, decision_id)?;
    if ts > t_at {
        return None;
    }
    Some((decision_id, ts))
}

/// Record ancestry-root-deduplicated supporting Evidence timestamps `<= t_at`.
fn record_evidence_events(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    t_at: i64,
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
) {
    let Ok(explanation) = view.explain(
        assertion.record.record_id,
        mneme_memory::Policy {
            max_explanation_nodes: SALIENCE_EXPLAIN_NODES,
            max_excerpt_bytes: 0,
        },
    ) else {
        return;
    };
    for item in &explanation.evidence {
        record_evidence_item(view, item, t_at, events);
    }
}

fn record_evidence_item(
    view: &mneme_memory::View,
    item: &mneme_memory::EvidenceExplanation,
    t_at: i64,
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
) {
    let Some(evidence_ts) = supporting_evidence_timestamp(view, item) else {
        return;
    };
    if evidence_ts > t_at {
        return;
    }
    let timing = SalienceTiming {
        at_nanos: t_at,
        evidence_nanos: evidence_ts,
    };
    record_evidence_roots(view, &item.ancestry_roots, timing, events);
}

fn supporting_evidence_timestamp(
    view: &mneme_memory::View,
    item: &mneme_memory::EvidenceExplanation,
) -> Option<i64> {
    if item.inaccessible || !item.eligible || item.withdrawn {
        return None;
    }
    let evidence = view.evidence(item.evidence).ok()?;
    if evidence.relation != mneme_memory::SupportRelation::Supports {
        return None;
    }
    Some(evidence.record.recorded.at().nanos())
}

fn record_evidence_roots(
    view: &mneme_memory::View,
    roots: &std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RevisionId)>,
    timing: SalienceTiming,
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
) {
    for &(root_id, root_rev) in roots {
        record_ancestry_root_event(view, root_id, root_rev, timing, events);
    }
}

fn record_ancestry_root_event(
    view: &mneme_memory::View,
    root_id: mneme_core::RecordId,
    root_rev: mneme_core::RevisionId,
    timing: SalienceTiming,
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
) {
    let root_ts = view
        .source_at(root_id, root_rev)
        .map(|source| source.record.recorded.at().nanos())
        .unwrap_or(timing.evidence_nanos);
    if root_ts > timing.at_nanos {
        return;
    }
    let canonical_ts = root_ts.min(timing.evidence_nanos);
    record_earliest_event(
        events,
        SalienceEventKey::EvidenceRoot(root_id, root_rev),
        canonical_ts,
    );
}

/// Record referencing Episodes committed `<= t_at`.
fn record_episode_events(
    episode_refs: &EpisodeRefMap,
    assertion: &mneme_memory::AssertionView,
    t_at: i64,
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
) {
    let Some(episode_events) = episode_refs.get(&assertion.record.record_id) else {
        return;
    };
    for &(key, ts) in episode_events {
        if ts <= t_at {
            record_earliest_event(events, key, ts);
        }
    }
}

fn salience_metrics_from_events(
    t_at: i64,
    events: &std::collections::BTreeMap<SalienceEventKey, i64>,
) -> SalienceMetrics {
    debug_assert!(events.values().all(|event_ts| *event_ts <= t_at));
    let independent_event_count = events.len() as u64;
    if events.is_empty() {
        return SalienceMetrics {
            activation: SALIENCE_EMPTY_ACTIVATION,
            prior: activation_prior(SALIENCE_EMPTY_ACTIVATION),
            independent_event_count: 0,
        };
    }
    let mut sum = 0.0_f64;
    for &event_ts in events.values() {
        let delta_nanos = t_at.saturating_sub(event_ts) as f64;
        let scaled_age = (delta_nanos / SALIENCE_SCALE_NANOS).max(SALIENCE_AGE_FLOOR);
        sum += scaled_age.powf(SALIENCE_DECAY);
    }
    let activation = sum.ln();
    debug_assert!(activation.is_finite());
    SalienceMetrics {
        activation,
        prior: activation_prior(activation),
        independent_event_count,
    }
}

fn activation_prior(activation: f64) -> f64 {
    1.0 / (1.0 + (-activation).exp())
}

fn record_earliest_event(
    events: &mut std::collections::BTreeMap<SalienceEventKey, i64>,
    key: SalienceEventKey,
    ts: i64,
) {
    let slot = events.entry(key).or_insert(ts);
    if ts < *slot {
        *slot = ts;
    }
}

fn collect_entity_labels(
    view: &mneme_memory::View,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    view.snapshot()
        .records
        .iter()
        .filter(|record| {
            record.kind == mneme_core::RecordKind::Entity && scopes.contains(&record.scope)
        })
        .filter_map(entity_label)
        .collect()
}

fn entity_label(record: &mneme_core::RecordEnvelope) -> Option<(mneme_core::RecordId, String)> {
    let label = record
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)?;
    Some((record.record_id, label.to_owned()))
}

fn record_retracted_meta(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    kind: &'static str,
    by_subject_pred: &mut std::collections::BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
    withdrawn_sources: &mut std::collections::BTreeSet<mneme_core::RecordId>,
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
    record_withdrawn_evidence(view, assertion, withdrawn_sources);
}

fn record_withdrawn_evidence(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    withdrawn_sources: &mut std::collections::BTreeSet<mneme_core::RecordId>,
) {
    for evidence_id in &assertion.evidence {
        if let Ok(evidence) = view.evidence(*evidence_id)
            && evidence_withdrawn(view, *evidence_id, &evidence)
        {
            withdrawn_sources.insert(evidence.source);
        }
    }
}

fn evidence_withdrawn(
    view: &mneme_memory::View,
    evidence_id: mneme_core::RecordId,
    evidence: &mneme_memory::EvidenceView,
) -> bool {
    let is_source_suppressed = view.is_withdrawn(evidence.source)
        || view.source(evidence.source).ok().is_some_and(|source| {
            view.suppression_for(&source.record).is_some()
                || source.availability == mneme_memory::SourceAvailability::Erased
        });
    view.is_withdrawn(evidence_id)
        || view.suppression_for(&evidence.record).is_some()
        || is_source_suppressed
}

fn collect_conflict_map(
    view: &mneme_memory::View,
    scopes: &[mneme_core::ScopeId],
    at: mneme_core::Timestamp,
) -> Result<
    std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    crate::globalworkspace::WorkspaceError,
> {
    let mut map: std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>> =
        std::collections::BTreeMap::new();
    for scope in scopes {
        collect_scope_conflicts(view, scope, at, &mut map)?;
    }
    Ok(map)
}

fn collect_scope_conflicts(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    map: &mut std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    let belief = mneme_memory::BeliefView {
        scope: scope.clone(),
        at,
        include_hypothetical: false,
        include_disputed: true,
    };
    let active_ids = active_conflict_ids(view, &belief)?;
    for group in view.conflicts(&belief).map_err(memory_error)? {
        append_group_conflicts(map, &group, &active_ids);
    }
    Ok(())
}

/// Only genuinely active beliefs (valid non-withdrawn evidence basis) conflict.
fn active_conflict_ids(
    view: &mneme_memory::View,
    belief: &mneme_memory::BeliefView,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, crate::globalworkspace::WorkspaceError>
{
    Ok(view
        .current_beliefs(belief)
        .map_err(memory_error)?
        .into_iter()
        .filter(|assertion| evidence_basis_eligible(view, assertion))
        .map(|assertion| assertion.record.record_id)
        .collect())
}

fn evidence_basis_eligible(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> bool {
    let (eligible_refs, _) = crate::globalworkspace::collect_eligible_source_refs(view, assertion);
    assertion.evidence.is_empty() || !eligible_refs.is_empty()
}

fn append_group_conflicts(
    map: &mut std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    group: &mneme_memory::ConflictGroup,
    active_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
) {
    let active_group: Vec<&mneme_memory::AssertionView> = group
        .assertions
        .iter()
        .filter(|assertion| active_ids.contains(&assertion.record.record_id))
        .collect();
    append_pair_conflicts(map, group, &active_group);
    append_defeat_conflicts(map, group, active_ids);
}

fn append_pair_conflicts(
    map: &mut std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    group: &mneme_memory::ConflictGroup,
    active_group: &[&mneme_memory::AssertionView],
) {
    for left in active_group {
        for right in active_group {
            if left.record.record_id == right.record.record_id {
                continue;
            }
            push_pair_conflict(map, group, left, right);
        }
    }
}

fn push_pair_conflict(
    map: &mut std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    group: &mneme_memory::ConflictGroup,
    left: &mneme_memory::AssertionView,
    right: &mneme_memory::AssertionView,
) {
    map.entry(left.record.record_id)
        .or_default()
        .push(ConflictFlag {
            kind: flag_kind_text(conflict_kind(left.stance, right.stance)),
            conflicting_claim_id: right.record.record_id.to_hex(),
            subject_id: group.subject.to_hex(),
            predicate: group.predicate.clone(),
        });
}

fn conflict_kind(left: mneme_memory::Stance, right: mneme_memory::Stance) -> &'static str {
    match (left, right) {
        (mneme_memory::Stance::Affirm, mneme_memory::Stance::Deny)
        | (mneme_memory::Stance::Deny, mneme_memory::Stance::Affirm) => "affirm_deny_conflict",
        _ => "active_value_conflict",
    }
}

fn append_defeat_conflicts(
    map: &mut std::collections::BTreeMap<mneme_core::RecordId, Vec<ConflictFlag>>,
    group: &mneme_memory::ConflictGroup,
    active_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
) {
    for defeat in &group.argumentation.defeats {
        if defeat.kind == mneme_memory::DefeatKind::Undercut && active_ids.contains(&defeat.target)
        {
            map.entry(defeat.target).or_default().push(ConflictFlag {
                kind: flag_kind_text("challenged_evidence"),
                conflicting_claim_id: defeat.attacker.to_hex(),
                subject_id: group.subject.to_hex(),
                predicate: group.predicate.clone(),
            });
        }
    }
}

fn flag_kind_text(kind: &str) -> String {
    kind.to_owned()
}

fn build_retraction_flags(
    assertion: &mneme_memory::AssertionView,
    source_refs: &[crate::globalworkspace::SourceRef],
    withdrawn_claim_sources: &[mneme_core::RecordId],
    retracted_by_subject_pred: &std::collections::BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
    withdrawn_sources: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> Vec<RecentRetractionFlag> {
    let claim_key = (
        assertion.record.scope.clone(),
        assertion.subject,
        assertion.predicate.clone(),
    );
    let claim_hex = assertion.record.record_id.to_hex();
    let subject_hex = assertion.subject.to_hex();
    let tag = RetractionFlagTag {
        subject_id: &subject_hex,
        predicate: assertion.predicate.as_str(),
    };
    let mut flags = Vec::with_capacity(retraction_flag_capacity(
        &claim_key,
        source_refs,
        withdrawn_claim_sources,
        retracted_by_subject_pred,
    ));
    push_retracted_claim_flags(
        &mut flags,
        retracted_by_subject_pred.get(&claim_key).map(Vec::as_slice),
        &claim_hex,
        &tag,
    );
    let recorded_at = assertion.record.recorded.at().to_rfc3339();
    push_withdrawn_claim_source_flags(&mut flags, withdrawn_claim_sources, &tag, &recorded_at);
    push_withdrawn_source_ref_flags(
        &mut flags,
        source_refs,
        withdrawn_sources,
        &tag,
        &recorded_at,
    );
    flags.sort();
    flags.dedup();
    debug_assert!(flags.windows(2).all(|pair| pair[0] < pair[1]));
    debug_assert!(flags.iter().all(|flag| flag.subject_id == subject_hex));
    flags
}

fn retraction_flag_capacity(
    claim_key: &(mneme_core::ScopeId, mneme_core::RecordId, String),
    source_refs: &[crate::globalworkspace::SourceRef],
    withdrawn_claim_sources: &[mneme_core::RecordId],
    retracted_by_subject_pred: &std::collections::BTreeMap<
        (mneme_core::ScopeId, mneme_core::RecordId, String),
        Vec<RetractedMeta>,
    >,
) -> usize {
    let retracted_count = retracted_by_subject_pred.get(claim_key).map_or(0, Vec::len);
    retracted_count
        .max(withdrawn_claim_sources.len())
        .max(source_refs.len())
}

fn push_retracted_claim_flags(
    flags: &mut Vec<RecentRetractionFlag>,
    entries: Option<&[RetractedMeta]>,
    claim_hex: &str,
    tag: &RetractionFlagTag<'_>,
) {
    let Some(entries) = entries else {
        return;
    };
    for meta in entries {
        if meta.claim_id == claim_hex {
            continue;
        }
        flags.push(retraction_flag(
            meta.kind,
            Some(meta.claim_id.clone()),
            None,
            meta.recorded_at.clone(),
            tag,
        ));
    }
}

fn push_withdrawn_claim_source_flags(
    flags: &mut Vec<RecentRetractionFlag>,
    withdrawn_claim_sources: &[mneme_core::RecordId],
    tag: &RetractionFlagTag<'_>,
    recorded_at: &str,
) {
    for source_id in withdrawn_claim_sources {
        flags.push(retraction_flag(
            "related_source_retracted",
            None,
            Some(source_id.to_hex()),
            recorded_at.to_owned(),
            tag,
        ));
    }
}

fn push_withdrawn_source_ref_flags(
    flags: &mut Vec<RecentRetractionFlag>,
    source_refs: &[crate::globalworkspace::SourceRef],
    withdrawn_sources: &std::collections::BTreeSet<mneme_core::RecordId>,
    tag: &RetractionFlagTag<'_>,
    recorded_at: &str,
) {
    for source_ref in source_refs {
        if let Ok(source_id) = mneme_core::RecordId::from_hex(&source_ref.source_id)
            && withdrawn_sources.contains(&source_id)
        {
            flags.push(retraction_flag(
                "related_source_retracted",
                None,
                Some(source_ref.source_id.clone()),
                recorded_at.to_owned(),
                tag,
            ));
        }
    }
}

fn retraction_flag(
    kind: &'static str,
    retracted_claim_id: Option<String>,
    retracted_source_id: Option<String>,
    recorded_at: String,
    tag: &RetractionFlagTag<'_>,
) -> RecentRetractionFlag {
    RecentRetractionFlag {
        kind: flag_kind_text(kind),
        retracted_claim_id,
        retracted_source_id,
        subject_id: tag.subject_id.to_owned(),
        predicate: tag.predicate.to_owned(),
        recorded_at,
    }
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

fn disputed_conflict_flag(assertion: &mneme_memory::AssertionView) -> ConflictFlag {
    ConflictFlag {
        kind: "disputed_lifecycle".to_owned(),
        conflicting_claim_id: assertion.record.record_id.to_hex(),
        subject_id: assertion.subject.to_hex(),
        predicate: assertion.predicate.clone(),
    }
}

fn claim_argumentation(
    view: &mneme_memory::View,
    claim_id: mneme_core::RecordId,
) -> Result<WorkspaceArgumentationVerdict, crate::globalworkspace::WorkspaceError> {
    let raw = view.argumentation_verdict(claim_id).map_err(memory_error)?;
    Ok(WorkspaceArgumentationVerdict {
        status: raw.status.name().to_owned(),
        defeats: raw.defeats.iter().map(defeat_label).collect(),
    })
}

fn defeat_label(reason: &mneme_memory::DefeatReason) -> String {
    format!("{}:{}", reason.kind.name(), reason.attacker.to_hex())
}

fn compute_claim_score(input: &ClaimScoreInput<'_>) -> f64 {
    if input.query_trimmed.is_empty() {
        return 1.0;
    }
    let combined_text = format!(
        "{} {} {}",
        input.subject_label, input.assertion.predicate, input.claim_text
    );
    round_score(add_lexical_score(
        input,
        &combined_text,
        recall_claim_score(input),
    ))
}

fn recall_claim_score(input: &ClaimScoreInput<'_>) -> f64 {
    let mut score = input
        .recall_scores
        .assertions
        .get(&input.assertion.record.record_id)
        .copied()
        .unwrap_or(0.0);
    for source_ref in input.source_refs {
        if let Ok(source_id) = mneme_core::RecordId::from_hex(&source_ref.source_id)
            && let Some(src_score) = input.recall_scores.sources.get(&source_id)
        {
            score += *src_score;
        }
    }
    score
}

fn add_lexical_score(input: &ClaimScoreInput<'_>, combined_text: &str, mut score: f64) -> f64 {
    if !input.query_terms.is_empty() {
        let matched = matched_term_count(input.query_terms, combined_text);
        if matched > 0 {
            score += (matched as f64) / (input.query_terms.len() as f64);
        }
    }
    if !input.query_lower.is_empty() && combined_text.to_lowercase().contains(input.query_lower) {
        score += 0.25;
    }
    score
}

fn matched_term_count(query_terms: &std::collections::BTreeSet<String>, text: &str) -> usize {
    let doc_terms: std::collections::BTreeSet<String> =
        mneme_recall::lexical_terms(text).into_iter().collect();
    query_terms
        .iter()
        .filter(|term| doc_terms.contains(*term))
        .count()
}

fn round_score(score: f64) -> f64 {
    if !score.is_finite() || score <= 0.0 {
        return 0.0;
    }
    (score * 1_000_000.0).round() / 1_000_000.0
}

fn stance_text(stance: mneme_memory::Stance) -> String {
    match stance {
        mneme_memory::Stance::Affirm => "affirm".to_owned(),
        mneme_memory::Stance::Deny => "deny".to_owned(),
        mneme_memory::Stance::Hypothesis => "hypothesis".to_owned(),
    }
}

fn lifecycle_text(lifecycle: mneme_core::Lifecycle) -> String {
    lifecycle.symbol().to_owned()
}

fn scope_text(scope: &mneme_core::ScopeId) -> String {
    scope.to_string()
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
    mut bundle: WorkspaceBundle,
    max_bytes: u64,
) -> Result<BoundedWorkspaceBundle, crate::globalworkspace::WorkspaceError> {
    loop {
        refresh_bundle_counts(&mut bundle)?;
        let serialized = stabilize_serialized_bytes(&mut bundle)?;
        let current_len = crate::globalworkspace::usize_to_u64(serialized.len())?;

        if current_len <= max_bytes {
            return Ok(BoundedWorkspaceBundle {
                bundle,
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

        return Err(crate::globalworkspace::WorkspaceError::BudgetTooSmall {
            min_bytes: current_len,
            max_bytes,
        });
    }
}

fn refresh_bundle_counts(
    bundle: &mut WorkspaceBundle,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    bundle.budget.items_returned = crate::globalworkspace::usize_to_u64(bundle.items.len())?;
    let conflicted = conflicted_item_count(&bundle.items);
    let with_retractions = retracted_item_count(&bundle.items);
    bundle.epistemic_summary.conflicted_items = crate::globalworkspace::usize_to_u64(conflicted)?;
    bundle.epistemic_summary.items_with_recent_retractions =
        crate::globalworkspace::usize_to_u64(with_retractions)?;
    if let Some(signal) = bundle.abstention_signal.as_mut() {
        signal.abstained = bundle.items.is_empty();
        signal.absence_established = false;
    }
    Ok(())
}

fn conflicted_item_count(items: &[WorkspaceClaimItem]) -> usize {
    items
        .iter()
        .filter(|item| !item.conflict_flags.is_empty())
        .count()
}

fn retracted_item_count(items: &[WorkspaceClaimItem]) -> usize {
    items
        .iter()
        .filter(|item| !item.recent_retraction_flags.is_empty())
        .count()
}

/// Converge `bundle.budget.serialized_bytes` so it equals the exact UTF-8 byte length
/// of the emitted compact JSON.
fn stabilize_serialized_bytes(
    bundle: &mut WorkspaceBundle,
) -> Result<String, crate::globalworkspace::WorkspaceError> {
    let mut rendered = serde_json::to_string(bundle).map_err(serialization_error)?;
    for _ in 0..8 {
        let len = crate::globalworkspace::usize_to_u64(rendered.len())?;
        if bundle.budget.serialized_bytes == len {
            return Ok(rendered);
        }
        bundle.budget.serialized_bytes = len;
        rendered = serde_json::to_string(bundle).map_err(serialization_error)?;
    }
    let final_len = crate::globalworkspace::usize_to_u64(rendered.len())?;
    bundle.budget.serialized_bytes = final_len;
    serde_json::to_string(bundle).map_err(serialization_error)
}

/// Shorten `text` on a valid UTF-8 boundary, preserving at least 4 bytes plus `"..."`.
fn shrink_claim_text(text: &str, excess_bytes: u64) -> Option<String> {
    let cut = shrink_prefix_len(text, excess_bytes)?;
    if cut < 4 {
        return None;
    }
    let candidate = format!("{}...", &text[..cut]);
    if candidate.len() >= text.len() {
        return None;
    }
    Some(candidate)
}

fn shrink_prefix_len(text: &str, excess_bytes: u64) -> Option<usize> {
    let current_bytes = u64::try_from(text.len()).ok()?;
    let min_keep: u64 = 7; // at least 4 content bytes + "..."
    if current_bytes <= min_keep {
        return None;
    }
    let target_total = current_bytes.saturating_sub(excess_bytes.max(1));
    if target_total < min_keep {
        return None;
    }
    let target_prefix = usize::try_from(target_total.saturating_sub(3)).ok()?;
    Some(utf8_prefix_len(text, target_prefix))
}

fn utf8_prefix_len(text: &str, max_len: usize) -> usize {
    let mut cut = max_len.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut = cut.saturating_sub(1);
    }
    cut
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
        let bundle = WorkspaceBundle {
            schema: crate::globalworkspace::GLOBAL_WORKSPACE_BUNDLE_SCHEMA.to_owned(),
            non_claims: crate::globalworkspace::NON_CLAIMS_STATEMENT.to_owned(),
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
            abstention_signal: None,
            items: Vec::new(),
        };
        let result = pack_bundle_within_budget(bundle, 32);
        assert!(matches!(
            result,
            Err(crate::globalworkspace::WorkspaceError::BudgetTooSmall { .. })
        ));
    }
}
