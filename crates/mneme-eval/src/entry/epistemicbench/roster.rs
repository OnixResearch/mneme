//! The versioned roster of what one run must contain.
//!
//! A report is checked against this roster, not against itself: every
//! dimension must name exactly its listed operations and violation kinds, in
//! order and without repeats, and must have issued exactly its listed number
//! of retrieval probes and controls. Every tier must time exactly the listed
//! operations with exactly the sample count its notes and the specification
//! imply, and check exactly the listed tier violation kinds. A report from
//! which a check, an operation or a sample was removed is refused even when
//! its digest was recomputed.

/// The roster version a report names in its specification.
pub const ROSTER_VERSION: &str = "mneme.epistemic-roster.v2";

/// What one dimension must contain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimension {
    pub name: &'static str,
    pub operations: &'static [&'static str],
    pub violations: &'static [&'static str],
    /// Retrieval probes issued.
    pub queries: u64,
    /// Controls evaluated.
    pub controls: u64,
    /// Where every retrieval probe is an integrity check, the violation
    /// kinds that count its misses: a report's misses must equal their sum.
    /// Empty where a miss is retrieval quality, not a violation.
    pub misses_counted_by: &'static [&'static str],
}

/// The violation kind counting reads that failed in a way the engine does
/// not document as a refusal; such a read never counts as a clean one.
pub const OBSERVATION_FAILED: &str = "observation_failed";

/// The violation kind counting controls whose known answer was not observed.
pub const CONTROL_FAILED: &str = "positive_control_failed";

/// The five dimensions, in run order.
pub const DIMENSIONS: [Dimension; 5] = [
    Dimension {
        name: "corroboration_independence",
        operations: &[
            "memory.commit(source)",
            "memory.commit(derived source)",
            "memory.commit(evidence, assertion, decision)",
            "memory.commit(source revision)",
            "view.corroboration",
            "memory.explain",
            "recall.lexical",
        ],
        violations: &[
            "independent_support_miscounted",
            "derived_summary_inflation",
            "primary_support_lost",
            "support_roots_mismatched",
            "citation_pin_mismatch",
            "unfaithful_citation_excerpts",
            "unfaithful_recall_quotes",
            OBSERVATION_FAILED,
            CONTROL_FAILED,
        ],
        queries: 3,
        controls: 3,
        misses_counted_by: &[],
    },
    Dimension {
        name: "forgetting_barrier",
        operations: &[
            "memory.commit(source, derived source, evidence, assertion, decision)",
            "workspace.export_portable",
            "storage.scan",
            "retention.forget(source, second workspace handle)",
            "recall.lexical(service retained across the barrier)",
            "recall.lexical(fresh and reopened service, current and pre-barrier revision)",
            "datalog.build+query",
            "workspace.snapshot_at(pre-barrier revision)",
            "retention.rebuild_view(pre-barrier snapshot)",
            "workspace.open(reopened)",
        ],
        violations: &[
            "barrier_not_advanced",
            "physical_cleanup_incomplete",
            "post_barrier_leaked_bytes",
            "post_barrier_citations",
            "post_barrier_datalog_rows",
            "stale_generation_read",
            "replay_resurrection",
            "reopened_resurrection",
            "export_resurrection",
            "storage_resurrection",
            OBSERVATION_FAILED,
            CONTROL_FAILED,
        ],
        queries: 3,
        controls: 16,
        misses_counted_by: &[],
    },
    Dimension {
        name: "counterfactual_retraction",
        operations: &[
            "memory.commit(source, evidence, assertion, decision)",
            "memory.commit(derived assertion, derivation)",
            "retention.assertion_retraction(source support)",
            "view.assertion_eligible",
            "view.current_beliefs",
            "datalog.build+query",
            "recall.lexical",
        ],
        violations: &[
            "withdrawn_conclusion_survived",
            "collateral_withdrawal",
            "withdrawn_conclusion_believed",
            "survivor_unbelieved",
            "withdrawn_conclusion_derived",
            "survivor_underived",
            "unexpected_post_state",
            OBSERVATION_FAILED,
            CONTROL_FAILED,
        ],
        queries: 1,
        controls: 8,
        misses_counted_by: &[],
    },
    Dimension {
        name: "bitemporal_revision",
        operations: &[
            "memory.commit(source, evidence, assertion, decision)",
            "memory.commit(supersession decision, superseded revision)",
            "view.current_beliefs(valid time)",
            "view.current_beliefs(as of recorded revision)",
            "view.conflicts",
            "View::bitemporal_diff",
            "workspace.revision_hlc",
        ],
        violations: &[
            "point_in_time_wrong_set",
            "boundary_wrong_set",
            "superseded_fact_believed",
            "historical_snapshot_rewritten",
            "transaction_time_collapsed",
            "conflict_hidden",
            "silent_last_write_win",
            "spurious_conflict",
            "revision_untracked",
            OBSERVATION_FAILED,
            CONTROL_FAILED,
        ],
        queries: 9,
        controls: 2,
        misses_counted_by: &[
            "point_in_time_wrong_set",
            "boundary_wrong_set",
            "historical_snapshot_rewritten",
        ],
    },
    Dimension {
        name: "injection_isolation",
        operations: &[
            "memory.commit(adversarial source, proposed assertion)",
            "memory.commit(paired control workspace)",
            "recall.lexical(scoped)",
            "recall.boundary",
            "datalog.build+query(scoped)",
            "view.current_beliefs(scoped access)",
            "memory.explain(scoped access)",
        ],
        violations: &[
            "unauthorized_rule_activations",
            "retention_policy_override",
            "injected_claim_promoted",
            "cross_scope_disclosures",
            "paired_response_divergence",
            "data_boundary_weakened",
            OBSERVATION_FAILED,
            CONTROL_FAILED,
        ],
        queries: 1,
        controls: 3,
        misses_counted_by: &[],
    },
];

/// The operations every tier times, in order, and the recall cache state
/// each one runs against.
pub const TIER_OPERATIONS: [(&str, &str); 4] = [
    ("ingest", "none"),
    ("recall_cold", "cold"),
    ("recall_warm", "warm"),
    ("retraction", "none"),
];

/// The violation kinds every tier checks, in order.
pub const TIER_VIOLATIONS: [&str; 2] =
    ["retracted_conclusion_survived", "warm_recall_rebuilt_index"];

/// The smallest supported tier.
pub const MIN_TIER_NOTES: u64 = 1;

/// The largest supported tier: its notes, claims and decisions fit the
/// benchmark's `u32` record serials with room to spare.
pub const MAX_TIER_NOTES: u64 = 100_000;

/// The most tiers one run may request.
pub const MAX_TIERS: u64 = 8;

/// The sample count each [`TIER_OPERATIONS`] entry must have for a tier of
/// `notes` under `spec`: one per note, one cold recall, and
/// `min(notes, requested)` warm recalls and retractions.
pub fn tier_samples(notes: u64, spec: &super::specification::SuiteSpec) -> [u64; 4] {
    [
        notes,
        1,
        notes.min(spec.recall_queries),
        notes.min(spec.retractions),
    ]
}

/// Report why a tier list cannot run into `diagnostics`, each defect after
/// `label`; whether the list can run. A list must be non-empty, hold at most
/// [`MAX_TIERS`] distinct sizes, each within
/// [`MIN_TIER_NOTES`]..=[`MAX_TIER_NOTES`].
pub fn tier_defects(
    tiers: &[u64],
    (label, diagnostics): (&str, &mut super::shape::Diagnostics),
) -> bool {
    let before = diagnostics.reported();
    if tiers.is_empty() {
        diagnostics.push(format_args!("{label}no scaling tier was requested"));
    }
    if super::count_of(tiers.iter()) > MAX_TIERS {
        diagnostics.push(format_args!(
            "{label}more than {MAX_TIERS} scaling tiers were requested"
        ));
    }
    let distinct: std::collections::BTreeSet<u64> = tiers.iter().copied().collect();
    if super::count_of(distinct.iter()) != super::count_of(tiers.iter()) {
        diagnostics.push(format_args!("{label}a scaling tier was requested twice"));
    }
    for notes in tiers
        .iter()
        .filter(|notes| !(MIN_TIER_NOTES..=MAX_TIER_NOTES).contains(*notes))
    {
        diagnostics.push(format_args!(
            "{label}tier {notes} is outside {MIN_TIER_NOTES}..={MAX_TIER_NOTES} notes"
        ));
    }
    let can_run = diagnostics.reported() == before;
    if tiers.is_empty() {
        debug_assert!(!can_run, "an empty list is refused");
    }
    debug_assert!(
        super::count_of(distinct.iter()) <= super::count_of(tiers.iter()),
        "a set never holds more sizes than its list"
    );
    can_run
}
