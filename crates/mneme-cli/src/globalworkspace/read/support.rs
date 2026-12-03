//! Policy, abstention, and accounting types reported beside bounded query claims.

/// Whether explicitly disputed assertions are included alongside accepted beliefs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisputedPolicy {
    Exclude,
    Include,
}

/// Opt-in ranking policy for Global-Workspace queries.
///
/// Deliberately closed: salience computation maps every variant explicitly, so
/// a new policy must decide its activation semantics at that site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
// Each admitted ranking policy must name an explicit ranking path.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum RankingPolicy {
    /// Legacy lexical score with LIFO recorded-timestamp tie-breaking.
    #[default]
    Default,
    /// Snapshot-pure ACT-R/FSRS base-level activation salience computed purely
    /// from ancestry-root-deduplicated committed timestamps `<= request.at`.
    SalienceActR,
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
