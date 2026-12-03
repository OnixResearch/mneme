//! Bounded Global-Workspace retrieval and provisional-consolidation interface
//! (`OnixResearch/mneme#83`, honoring `#71` and `#17`).
//!
//! Strictly framed as a durable external memory and truth-maintenance interface
//! for fast recurrent/agent loops, with zero consciousness or sentience claims.

pub mod consolidation;
pub mod query;

use sha2::Digest as _;

pub use consolidation::{
    ConsolidationReviewReceipt, ProposeConsolidationRequest, ProvisionalConsolidationInput,
    ProvisionalConsolidationReceipt, ReviewAction, ReviewConsolidationRequest,
    propose_consolidation, review_consolidation,
};
pub use query::{
    AbstentionSignal, BoundedWorkspaceBundle, ConflictFlag, DisputedPolicy, EpistemicSummary,
    RankingPolicy, RecentRetractionFlag, ValidTimeInfo, WorkspaceArgumentationVerdict,
    WorkspaceBudget, WorkspaceBundle, WorkspaceClaimItem, WorkspaceOpinion, WorkspaceQueryOptions,
    WorkspaceQueryRequest, workspace_query, workspace_query_with_options,
};

/// Schema identifier for bounded Global-Workspace read bundles.
pub const GLOBAL_WORKSPACE_BUNDLE_SCHEMA: &str = "mneme.global-workspace-bundle.v1";

/// Schema identifier for provisional consolidation submission receipts.
pub const PROVISIONAL_PROPOSAL_RECEIPT_SCHEMA: &str = "mneme.provisional-consolidation-receipt.v1";

/// Schema identifier for the retained canonical provenance source blob.
pub const PROVISIONAL_SOURCE_SCHEMA: &str = "mneme.provisional-consolidation-source.v1";

/// Schema identifier for consolidation review (`validate` / `promote` / `reject`) receipts.
pub const CONSOLIDATION_REVIEW_RECEIPT_SCHEMA: &str = "mneme.consolidation-review-receipt.v1";

/// Explicit engineering non-claims marker emitted in every workspace bundle.
pub const NON_CLAIMS_STATEMENT: &str =
    "durable_external_memory_and_truth_maintenance_only_no_sentience_claims";

/// Default assertion predicate for provisional consolidation claims.
pub const DEFAULT_PREDICATE: &str = "workspace-claim";

/// Maximum accepted byte length for one provisional claim text.
pub const MAX_CLAIM_TEXT_BYTES: u64 = 65_536;

/// Source attribution reference attached to returned workspace claims and validation receipts.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SourceRef {
    pub evidence_id: String,
    pub source_id: String,
    pub source_revision: String,
    pub availability: String,
    pub content_digest: Option<String>,
}

/// Errors produced by the Global-Workspace read and provisional-consolidation write ports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceError {
    InvalidInput(String),
    BudgetTooSmall {
        min_bytes: u64,
        max_bytes: u64,
    },
    /// The result must be discarded because its eligibility generation is stale.
    StaleEligibility {
        pinned: u64,
        current: u64,
    },
    NotFound(String),
    PolicyRefused(String),
    Store(String),
    Memory(String),
    Recall(String),
    Serialization(String),
}

impl std::fmt::Display for WorkspaceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WorkspaceError::InvalidInput(message) => write!(formatter, "invalid input: {message}"),
            WorkspaceError::BudgetTooSmall {
                min_bytes,
                max_bytes,
            } => write!(
                formatter,
                "max_bytes ({max_bytes}) is smaller than the minimal workspace bundle ({min_bytes} bytes)"
            ),
            WorkspaceError::StaleEligibility { pinned, current } => write!(
                formatter,
                "workspace eligibility generation changed from {pinned} to {current}; rerun the query"
            ),
            WorkspaceError::NotFound(message) => write!(formatter, "not found: {message}"),
            WorkspaceError::PolicyRefused(message) => {
                write!(formatter, "policy refused: {message}")
            }
            WorkspaceError::Store(message) => write!(formatter, "store error: {message}"),
            WorkspaceError::Memory(message) => write!(formatter, "memory error: {message}"),
            WorkspaceError::Recall(message) => write!(formatter, "recall error: {message}"),
            WorkspaceError::Serialization(message) => {
                write!(formatter, "serialization error: {message}")
            }
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// Parse one `<class>:<local>` scope identifier.
pub fn parse_scope_id(text: &str) -> Result<mneme_core::ScopeId, WorkspaceError> {
    let (class, local) = text.split_once(':').ok_or_else(|| {
        WorkspaceError::InvalidInput(format!("scope {text:?} must use <class>:<local> syntax"))
    })?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| WorkspaceError::InvalidInput(format!("unknown scope class {class:?}")))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| WorkspaceError::InvalidInput(message.to_owned()))
}

/// Deterministically derive a 16-byte `RecordId` from a domain-separated key.
pub(crate) fn deterministic_record_id(tag: &str) -> mneme_core::RecordId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RecordId::from_bytes(bytes)
}

/// Deterministically derive a 16-byte `RevisionId` from a domain-separated key.
pub(crate) fn deterministic_revision_id(tag: &str) -> mneme_core::RevisionId {
    let digest = sha2::Sha256::digest(tag.as_bytes());
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    mneme_core::RevisionId::from_bytes(bytes)
}

/// Render an assertion's value into concise human-readable text.
pub(crate) fn render_claim_value(value: &mneme_core::Value) -> String {
    if let Some(text) = value.as_string() {
        return text.to_owned();
    }
    if let Some(symbol) = value.as_symbol() {
        return symbol.as_str().to_owned();
    }
    serde_json::to_string(&mneme_core::encode_value(value)).unwrap_or_default()
}

/// Whether one evidence source is currently active and retained.
fn is_source_eligible(view: &mneme_memory::View, source: &mneme_memory::SourceView) -> bool {
    if view.suppression_for(&source.record).is_some() || view.is_withdrawn(source.record.record_id)
    {
        return false;
    }
    source.availability != mneme_memory::SourceAvailability::Erased
        && view
            .source_roots(mneme_core::SourcePin::new(
                source.record.record_id,
                source.record.revision_id,
            ))
            .is_ok()
}

enum EvidenceEligibility {
    Eligible(SourceRef),
    Withdrawn(Vec<mneme_core::RecordId>),
}

/// Collect active, non-withdrawn source attribution references for one assertion.
///
/// Evidence whose backing source OR any transitive `ancestry` record is
/// withdrawn, suppressed, erased, or (for an ancestor assertion) not currently
/// `Accepted` with eligible support is treated as ineligible.
pub(crate) fn collect_eligible_source_refs(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> (Vec<SourceRef>, Vec<mneme_core::RecordId>) {
    let mut refs = Vec::with_capacity(assertion.evidence.len());
    let mut withdrawn_sources = Vec::with_capacity(assertion.evidence.len());
    for evidence_id in &assertion.evidence {
        match evidence_eligibility(view, *evidence_id) {
            Some(EvidenceEligibility::Eligible(source_ref)) => refs.push(source_ref),
            Some(EvidenceEligibility::Withdrawn(record_ids)) => {
                withdrawn_sources.extend(record_ids)
            }
            None => {}
        }
    }
    sort_source_refs(&mut refs);
    sort_record_ids(&mut withdrawn_sources);
    (refs, withdrawn_sources)
}

fn sort_source_refs(refs: &mut [SourceRef]) {
    refs.sort_by(|left, right| {
        left.source_id
            .cmp(&right.source_id)
            .then_with(|| left.evidence_id.cmp(&right.evidence_id))
    });
}

fn sort_record_ids(ids: &mut Vec<mneme_core::RecordId>) {
    ids.sort();
    ids.dedup();
}

fn evidence_eligibility(
    view: &mneme_memory::View,
    evidence_id: mneme_core::RecordId,
) -> Option<EvidenceEligibility> {
    let evidence = view.evidence(evidence_id).ok()?;
    if evidence.relation != mneme_memory::SupportRelation::Supports {
        return None;
    }
    if view.is_withdrawn(evidence_id) || view.suppression_for(&evidence.record).is_some() {
        return Some(EvidenceEligibility::Withdrawn(vec![evidence.source]));
    }
    Some(source_eligibility(view, &evidence))
}

fn source_eligibility(
    view: &mneme_memory::View,
    evidence: &mneme_memory::EvidenceView,
) -> EvidenceEligibility {
    let Ok(source) = view.evidence_source(evidence) else {
        return EvidenceEligibility::Withdrawn(vec![evidence.source]);
    };
    if !is_source_eligible(view, &source) {
        return EvidenceEligibility::Withdrawn(vec![source.record.record_id]);
    }
    let ancestry = check_ancestry_eligible(view, &evidence.ancestry);
    if !ancestry.eligible {
        return EvidenceEligibility::Withdrawn(ancestry.withdrawn_sources);
    }
    EvidenceEligibility::Eligible(evidence_source_ref(evidence, &source))
}

fn evidence_source_ref(
    evidence: &mneme_memory::EvidenceView,
    source: &mneme_memory::SourceView,
) -> SourceRef {
    SourceRef {
        evidence_id: evidence.record.record_id.to_hex(),
        source_id: source.record.record_id.to_hex(),
        source_revision: source.record.revision_id.to_hex(),
        availability: source.availability.name().to_owned(),
        content_digest: source.digest().map(|digest| digest.to_hex()),
    }
}

/// Result of transitively checking an evidence record's declared `ancestry`.
pub(crate) struct AncestryEligibility {
    pub(crate) eligible: bool,
    pub(crate) withdrawn_sources: Vec<mneme_core::RecordId>,
}

/// Transitively verify that every record in `ancestors` is currently eligible:
/// non-withdrawn, non-suppressed, non-erased, and (for ancestor assertions)
/// `Lifecycle::Accepted` with a valid acceptance decision and eligible basis.
pub(crate) fn check_ancestry_eligible(
    view: &mneme_memory::View,
    ancestors: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> AncestryEligibility {
    const MAX_WALK_NODES: usize = 4096;
    let mut stack: Vec<mneme_core::RecordId> = ancestors.iter().copied().collect();
    let mut visited: std::collections::BTreeSet<mneme_core::RecordId> =
        std::collections::BTreeSet::new();
    let mut withdrawn_sources = Vec::with_capacity(ancestors.len());
    let mut is_eligible = true;

    while let Some(record_id) = stack.pop() {
        if !visited.insert(record_id) {
            continue;
        }
        if visited.len() > MAX_WALK_NODES {
            is_eligible = false;
            break;
        }
        let Some(envelope) = view
            .snapshot()
            .records
            .iter()
            .find(|record| record.record_id == record_id)
        else {
            is_eligible = false;
            continue;
        };
        if view.is_withdrawn(record_id) || view.suppression_for(envelope).is_some() {
            is_eligible = false;
            if envelope.kind == mneme_core::RecordKind::SourceRevision {
                withdrawn_sources.push(record_id);
            }
            continue;
        }
        if !walk_ancestry_record(
            view,
            record_id,
            envelope,
            &mut stack,
            &mut withdrawn_sources,
        ) {
            is_eligible = false;
        }
    }

    withdrawn_sources.sort();
    withdrawn_sources.dedup();
    AncestryEligibility {
        eligible: is_eligible,
        withdrawn_sources,
    }
}

/// Follow one already-non-withdrawn ancestry envelope, pushing newly discovered
/// parent records and reporting whether this record itself remains eligible.
fn walk_ancestry_record(
    view: &mneme_memory::View,
    record_id: mneme_core::RecordId,
    envelope: &mneme_core::RecordEnvelope,
    stack: &mut Vec<mneme_core::RecordId>,
    withdrawn_sources: &mut Vec<mneme_core::RecordId>,
) -> bool {
    match envelope.kind {
        mneme_core::RecordKind::SourceRevision => {
            source_revision_eligible(view, record_id, envelope, withdrawn_sources)
        }
        mneme_core::RecordKind::Assertion => {
            walk_ancestor_assertion(view, envelope, stack, withdrawn_sources)
        }
        mneme_core::RecordKind::Evidence => walk_evidence_ancestry(envelope, stack),
        mneme_core::RecordKind::Episode => walk_episode_source(envelope, stack),
        mneme_core::RecordKind::Entity
        | mneme_core::RecordKind::Relation
        | mneme_core::RecordKind::Document
        | mneme_core::RecordKind::Derivation
        | mneme_core::RecordKind::Checkpoint
        | mneme_core::RecordKind::Proposal
        | mneme_core::RecordKind::Decision
        | mneme_core::RecordKind::RetentionDirective
        | mneme_core::RecordKind::DocumentBinding
        | mneme_core::RecordKind::DocumentAnchor
        | mneme_core::RecordKind::Comment
        | mneme_core::RecordKind::RecognitionRun
        | mneme_core::RecordKind::RecognitionSegment => true,
    }
}

fn source_revision_eligible(
    view: &mneme_memory::View,
    record_id: mneme_core::RecordId,
    envelope: &mneme_core::RecordEnvelope,
    withdrawn_sources: &mut Vec<mneme_core::RecordId>,
) -> bool {
    let Ok(source) = mneme_memory::SourceView::parse(envelope.clone()) else {
        return false;
    };
    if source.availability == mneme_memory::SourceAvailability::Erased
        || view
            .source_roots(mneme_core::SourcePin::new(
                source.record.record_id,
                source.record.revision_id,
            ))
            .is_err()
    {
        withdrawn_sources.push(record_id);
        return false;
    }
    true
}

fn walk_ancestor_assertion(
    view: &mneme_memory::View,
    envelope: &mneme_core::RecordEnvelope,
    stack: &mut Vec<mneme_core::RecordId>,
    withdrawn_sources: &mut Vec<mneme_core::RecordId>,
) -> bool {
    let Ok(ancestor) = mneme_memory::AssertionView::parse(envelope.clone()) else {
        return false;
    };
    let is_decision_accepted = view.accepted_decision(&ancestor).unwrap_or(false);
    if ancestor.lifecycle != mneme_core::Lifecycle::Accepted
        || ancestor.superseded_by.is_some()
        || !is_decision_accepted
    {
        return false;
    }
    if ancestor.evidence.is_empty() {
        return true;
    }
    walk_ancestor_evidence(view, &ancestor, stack, withdrawn_sources)
}

fn walk_ancestor_evidence(
    view: &mneme_memory::View,
    ancestor: &mneme_memory::AssertionView,
    stack: &mut Vec<mneme_core::RecordId>,
    withdrawn_sources: &mut Vec<mneme_core::RecordId>,
) -> bool {
    let mut has_supporting_evidence = false;
    for ev_id in &ancestor.evidence {
        let Ok(ev) = view.evidence(*ev_id) else {
            continue;
        };
        if ev.relation != mneme_memory::SupportRelation::Supports {
            continue;
        }
        if view.is_withdrawn(*ev_id) || view.suppression_for(&ev.record).is_some() {
            withdrawn_sources.push(ev.source);
            continue;
        }
        has_supporting_evidence = true;
        stack.push(*ev_id);
    }
    has_supporting_evidence
}

fn walk_evidence_ancestry(
    envelope: &mneme_core::RecordEnvelope,
    stack: &mut Vec<mneme_core::RecordId>,
) -> bool {
    let Ok(ev) = mneme_memory::EvidenceView::parse(envelope.clone()) else {
        return false;
    };
    stack.push(ev.source);
    for parent in ev.ancestry {
        stack.push(parent);
    }
    true
}

fn walk_episode_source(
    envelope: &mneme_core::RecordEnvelope,
    stack: &mut Vec<mneme_core::RecordId>,
) -> bool {
    let Ok(ep) = mneme_memory::EpisodeView::parse(envelope.clone()) else {
        return false;
    };
    if let Some(src) = ep.source {
        stack.push(src);
    }
    true
}

/// Convert `usize` into `u64` without silent fallback.
pub(crate) fn usize_to_u64(value: usize) -> Result<u64, WorkspaceError> {
    u64::try_from(value)
        .map_err(|_| WorkspaceError::InvalidInput("length exceeds u64 range".to_owned()))
}
