//! Oracle-free metamorphic and Ternary Logic Partitioning (TLP) verification suites.
//!
//! Covers eight algebraic invariants across `mneme-recall`, `mneme-datalog`
//! (including worst-case optimal Free Join and multi-vault federation), and
//! `mneme code index` over deterministic seeded workspaces without hand-authored
//! gold answers.

pub mod codeindex;
pub mod datalog;
pub mod recall;

/// Fixed timestamp used by deterministic metamorphic workspaces.
pub(crate) const FIXED_TIME_NANOS: i64 = 10_000;

/// Default seed budget per relation so the combined suite exceeds 100 seeded
/// workspaces while completing well under the 15-second verification budget.
pub const DEFAULT_RECALL_NONINTERFERENCE_SEEDS: u64 = 20;
pub const DEFAULT_RECALL_COMMUTATION_SEEDS: u64 = 16;
pub const DEFAULT_RECALL_MONOTONIC_SEEDS: u64 = 16;
pub const DEFAULT_DATALOG_PERMUTATION_SEEDS: u64 = 20;
pub const DEFAULT_DATALOG_TLP_SEEDS: u64 = 20;
pub const DEFAULT_DATALOG_FEDERATION_SEEDS: u64 = 12;
pub const DEFAULT_CODE_INCREMENTAL_SEEDS: u64 = 6;
pub const DEFAULT_CODE_TRIVIA_SEEDS: u64 = 6;

/// Deterministic SplitMix64 generator for reproducible seeded workspaces.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SeededRng {
    state: u64,
}

impl SeededRng {
    pub(crate) fn new(seed: u64) -> Self {
        const SEED_SALT: u64 = 0x9E37_79B9_7F4A_7C15;
        SeededRng {
            state: seed.wrapping_add(SEED_SALT),
        }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        const INCREMENT: u64 = 0x9E37_79B9_7F4A_7C15;
        const MUL_A: u64 = 0xBF58_476D_1CE4_E5B9;
        const MUL_B: u64 = 0x94D0_49BB_1331_11EB;
        const SHIFT_A: u32 = 30;
        const SHIFT_B: u32 = 27;
        const SHIFT_C: u32 = 31;

        self.state = self.state.wrapping_add(INCREMENT);
        let mut z = self.state;
        z = (z ^ (z >> SHIFT_A)).wrapping_mul(MUL_A);
        z = (z ^ (z >> SHIFT_B)).wrapping_mul(MUL_B);
        z ^ (z >> SHIFT_C)
    }

    pub(crate) fn range_usize(&mut self, bounds: std::ops::Range<usize>) -> usize {
        let low = bounds.start;
        if bounds.end <= low {
            return low;
        }
        let span = bounds.end.saturating_sub(low);
        let bound = u16::try_from(span).ok();
        let position = match bound {
            Some(limit) => {
                // The nonzero u16 divisor bounds its remainder to two bytes.
                let [lo, hi, ..] = self.next_u64().rem_euclid(u64::from(limit)).to_le_bytes();
                usize::from(u16::from_le_bytes([lo, hi]))
            }
            None => 0,
        };
        low.saturating_add(position)
    }

    pub(crate) fn range_i64(&mut self, bounds: std::ops::Range<i64>) -> i64 {
        let low = bounds.start;
        if bounds.end <= low {
            return low;
        }
        let span = bounds.end.abs_diff(low);
        let Some(position) = self.next_u64().checked_rem(span) else {
            return low;
        };
        low.wrapping_add_unsigned(position)
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for remaining in (2..=items.len()).rev() {
            let swap_idx = self.range_usize(0..remaining);
            items.swap(remaining.saturating_sub(1), swap_idx);
        }
    }

    pub(crate) fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let index = self.range_usize(0..items.len());
        &items[index]
    }
}

/// Summary of running one metamorphic relation across a range of seeds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelationReport {
    pub relation: &'static str,
    pub seeds_run: u64,
}

/// Fault-injection selector for negative metamorphic self-tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultInjection {
    None,
    /// Inject a scope-filter leak (foreign-scope documents pollute target scope).
    ScopeFilterLeak,
    /// Inject a commit-order / batch-drop defect.
    BatchDrop,
    /// Inject a retraction/tombstone bypass defect.
    TombstoneBypass,
    /// Inject a Free Join / variable-column-order transposition fault.
    JoinColumnSwap,
    /// Inject a TLP boundary comparison defect (`>` instead of `>=`).
    TlpBoundaryDrop,
    /// Inject a federation shard-omission defect.
    FederationShardDrop,
}

/// Parse a `<class>:<local>` scope label.
pub(crate) fn scope_label(label: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = label
        .split_once(':')
        .ok_or_else(|| format!("scope label {label:?} must be <class>:<local>"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("scope label {label:?} names an unknown scope class"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|_| format!("scope label {label:?} has an invalid local name"))
}

/// Deterministically synthesize a 16-byte record identifier from a tag and index.
pub(crate) fn seeded_record_id(seed: u64, tag: u8, ordinal: u32) -> mneme_core::RecordId {
    let mut bytes = [0_u8; 16];
    bytes[0..8].copy_from_slice(&seed.to_be_bytes());
    bytes[8] = tag;
    bytes[12..16].copy_from_slice(&ordinal.to_be_bytes());
    mneme_core::RecordId::from_bytes(bytes)
}

/// Deterministically synthesize a 16-byte revision identifier from a tag and index.
pub(crate) fn seeded_revision_id(seed: u64, tag: u8, ordinal: u32) -> mneme_core::RevisionId {
    let mut bytes = [0_u8; 16];
    bytes[0..8].copy_from_slice(&seed.to_be_bytes());
    bytes[8] = tag;
    bytes[9] = 0xA5;
    bytes[12..16].copy_from_slice(&ordinal.to_be_bytes());
    mneme_core::RevisionId::from_bytes(bytes)
}

/// Create a deterministic in-temp workspace with a fixed clock and no I/O faults.
pub(crate) fn fresh_workspace() -> Result<(tempfile::TempDir, mneme_store::Workspace), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let workspace = mneme_store::Workspace::create(
        temp.path(),
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(FIXED_TIME_NANOS),
            )),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    Ok((temp, workspace))
}

/// The entity type and label that one entity payload carries.
#[derive(Clone, Copy)]
pub(crate) struct EntityText<'a> {
    pub(crate) entity_type: &'a str,
    pub(crate) label: &'a str,
}

/// Construct an entity payload with type and label.
pub(crate) fn entity_payload(text: EntityText<'_>) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(text.entity_type),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(text.label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ])
}

/// Construct a relation payload between two entities.
pub(crate) fn relation_payload(
    relation_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(relation_type),
        ),
        (
            mneme_core::Symbol::from("from"),
            mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
        ),
        (
            mneme_core::Symbol::from("to"),
            mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ])
}

/// Build an inclusive byte span covering `text`.
pub(crate) fn full_text_span(text: &str) -> Result<mneme_core::SourceSpan, String> {
    let len = u64::try_from(text.len()).map_err(|_| "text length overflow".to_owned())?;
    let end = len
        .checked_sub(1)
        .ok_or_else(|| "cannot build span for empty text".to_owned())?;
    mneme_core::SourceSpan::new(0, end).map_err(|error| error.to_owned())
}

/// The stable identifiers one registered metamorphic suite reports under.
struct SuiteRegistration<'a> {
    id: &'a str,
    capability: &'a str,
}

fn dispatch_suite(
    registration: SuiteRegistration<'_>,
    fixtures: &[crate::cases::ResolvedFixture],
    run_case: fn(&crate::cases::Case) -> Result<(), String>,
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::with_capacity(fixtures.len());
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, registration.id)?;
        for case in &cases {
            outcomes.push(crate::suites::finish(case, run_case(case)));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        registration.id,
        registration.capability,
        outcomes,
    ))
}

fn run_recall_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "foreign-scope-non-interference" => recall::verify_foreign_scope_non_interference(
            DEFAULT_RECALL_NONINTERFERENCE_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        "commit-order-commutation" => recall::verify_commit_order_commutation(
            DEFAULT_RECALL_COMMUTATION_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        "monotonic-boost-and-retraction" => recall::verify_monotonic_boost_and_retraction(
            DEFAULT_RECALL_MONOTONIC_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        other => Err(format!("unknown metamorphic/recall case {other}")),
    }
}

fn run_datalog_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "permutation-and-alpha-renaming" => datalog::verify_permutation_and_alpha_renaming(
            DEFAULT_DATALOG_PERMUTATION_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        "ternary-logic-partitioning" => datalog::verify_ternary_logic_partitioning(
            DEFAULT_DATALOG_TLP_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        "federation-sharding-invariance" => datalog::verify_federation_sharding_invariance(
            DEFAULT_DATALOG_FEDERATION_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        other => Err(format!("unknown metamorphic/datalog case {other}")),
    }
}

fn run_code_index_case(case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "incremental-full-confluence" => codeindex::verify_incremental_full_confluence(
            DEFAULT_CODE_INCREMENTAL_SEEDS,
            FaultInjection::None,
        )
        .map(|_| ()),
        "trivia-invariance" => {
            codeindex::verify_trivia_invariance(DEFAULT_CODE_TRIVIA_SEEDS, FaultInjection::None)
                .map(|_| ())
        }
        other => Err(format!("unknown metamorphic/code-index case {other}")),
    }
}

/// Registered suite entrypoint for `metamorphic/recall`.
pub fn recall_suite(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    dispatch_suite(
        SuiteRegistration {
            id: "metamorphic/recall",
            capability: "metamorphic-recall",
        },
        fixtures,
        run_recall_case,
    )
}

/// Registered suite entrypoint for `metamorphic/datalog`.
pub fn datalog_suite(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    dispatch_suite(
        SuiteRegistration {
            id: "metamorphic/datalog",
            capability: "metamorphic-datalog",
        },
        fixtures,
        run_datalog_case,
    )
}

/// Registered suite entrypoint for `metamorphic/code-index`.
pub fn code_index_suite(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    dispatch_suite(
        SuiteRegistration {
            id: "metamorphic/code-index",
            capability: "metamorphic-code-index",
        },
        fixtures,
        run_code_index_case,
    )
}
