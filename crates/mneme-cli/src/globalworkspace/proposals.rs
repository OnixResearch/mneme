//! Provisional consolidation write & review port (`propose -> validate -> promote | reject`).
//!
//! Honors `OnixResearch/mneme#71` and `#83`: external fast-loop discoveries are
//! committed strictly as `proposed` (`status = "provisional"`) assertions backed
//! by a retained canonical provenance source revision and pinned evidence.
//! Nothing here ever auto-promotes a belief.

use sha2::Digest as _;

fn memory_error(error: impl std::fmt::Display) -> crate::globalworkspace::WorkspaceError {
    crate::globalworkspace::WorkspaceError::Memory(error.to_string())
}

fn serialization_error(error: impl std::fmt::Display) -> crate::globalworkspace::WorkspaceError {
    crate::globalworkspace::WorkspaceError::Serialization(error.to_string())
}

fn not_found_error(error: impl std::fmt::Display) -> crate::globalworkspace::WorkspaceError {
    crate::globalworkspace::WorkspaceError::NotFound(error.to_string())
}

fn store_error(error: impl std::fmt::Display) -> crate::globalworkspace::WorkspaceError {
    crate::globalworkspace::WorkspaceError::Store(error.to_string())
}

/// External fast-loop candidate discovery payload submitted to the provisional write port.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProvisionalConsolidationInput {
    pub source_digest: String,
    pub session_id: String,
    pub surprise_score: f64,
    pub claim_text: String,
    pub scope: String,
    pub evidence_refs: Vec<String>,
    pub subject: Option<String>,
    pub predicate: Option<String>,
    pub valid_from: Option<String>,
    pub valid_until: Option<String>,
}

/// Request to commit one provisional consolidation proposal (`status = "provisional"`).
#[derive(Clone, Debug, PartialEq)]
pub struct ProposeConsolidationRequest {
    pub input: ProvisionalConsolidationInput,
    /// Durable proposer identity, recorded verbatim. Authenticated adapters supply their principal.
    pub actor: String,
    pub idempotency_key: Option<String>,
    pub at: mneme_core::Timestamp,
}

/// Receipt emitted after recording one provisional consolidation proposal.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProvisionalConsolidationReceipt {
    pub schema: String,
    pub status: String,
    pub lifecycle: String,
    pub promoted: bool,
    pub proposal_id: String,
    pub revision_id: String,
    pub subject_id: String,
    pub predicate: String,
    pub source_id: String,
    pub source_revision_id: String,
    pub evidence_id: String,
    pub scope: String,
    pub session_id: String,
    pub source_digest: String,
    pub surprise_score: f64,
    pub evidence_refs: Vec<String>,
    pub workspace_revision: String,
    pub replayed: bool,
}

/// Explicit review action over a provisional consolidation proposal.
///
/// This is a closed set: `validate`, `promote`, and `reject` are the complete
/// action policy. Every match over it is deliberately exhaustive so a new
/// action cannot be added without updating each dispatch site; there is no
/// wildcard default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Each review action specifies both its wire label and its lifecycle change.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ReviewAction {
    Validate,
    Promote,
    Reject,
}

struct ReviewLabels {
    name: &'static str,
    rationale: &'static str,
}

impl ReviewAction {
    /// Stable lower-case action name.
    pub const fn name(self) -> &'static str {
        self.labels().name
    }

    /// Rationale recorded when an adapter accepts a request without one.
    pub const fn default_rationale(self) -> &'static str {
        self.labels().rationale
    }

    const fn labels(self) -> ReviewLabels {
        match self {
            Self::Validate => ReviewLabels {
                name: "validate",
                rationale: "read-only provisional consolidation validation",
            },
            Self::Promote => ReviewLabels {
                name: "promote",
                rationale: "explicit operator promotion of validated provisional consolidation proposal",
            },
            Self::Reject => ReviewLabels {
                name: "reject",
                rationale: "explicit operator rejection of provisional consolidation proposal",
            },
        }
    }
}

/// Request to validate, explicitly promote, or reject a provisional proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewConsolidationRequest {
    pub proposal_id: mneme_core::RecordId,
    pub action: ReviewAction,
    /// Durable reviewer identity, recorded verbatim. Authenticated adapters supply their principal.
    pub actor: String,
    pub policy: String,
    pub rationale: String,
    pub at: mneme_core::Timestamp,
    pub idempotency_key: Option<String>,
}

/// Receipt emitted by `validate`, `promote`, or `reject` on a provisional proposal.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConsolidationReviewReceipt {
    pub schema: String,
    pub action: String,
    pub proposal_id: String,
    pub scope: String,
    pub status: String,
    pub lifecycle: String,
    pub valid: bool,
    pub promotable: bool,
    pub has_conflicts: bool,
    pub conflicting_claim_ids: Vec<String>,
    pub issues: Vec<String>,
    pub source_refs: Vec<crate::globalworkspace::SourceRef>,
    pub decision_id: Option<String>,
    pub workspace_revision: String,
    pub mutated: bool,
    pub replayed: bool,
}

/// Canonical retained JSON provenance document stored as a real `SourceRevision` blob.
#[derive(serde::Serialize)]
struct ProvenanceSourceDocument<'a> {
    schema: &'static str,
    session_id: &'a str,
    source_digest: &'a str,
    surprise_score: f64,
    scope: &'a str,
    subject: &'a str,
    predicate: &'a str,
    claim_text: &'a str,
    evidence_refs: &'a [String],
    valid_from: Option<&'a str>,
    valid_until: Option<&'a str>,
}

/// Commit one external fast-loop discovery strictly as a `provisional` (`proposed`) assertion.
///
/// Never promotes the assertion into active beliefs. Validation and ancestry
/// checks run completely before any write, and all records commit atomically in
/// a single workspace transaction.
pub fn propose_consolidation(
    workspace: &mut mneme_store::Workspace,
    request: &ProposeConsolidationRequest,
) -> Result<ProvisionalConsolidationReceipt, crate::globalworkspace::WorkspaceError> {
    validate_proposal_input(&request.input, &request.actor)?;
    let target = ProposalTarget::parse(&request.input)?;
    let validity = ProposalValidity::parse(&request.input, request.at)?;
    let plan = ProposalPlan::prepare(workspace, request, target, validity)?;
    let (records, source_blobs) = plan.record_batch(request)?;
    let (revision, is_replayed) = plan.commit(workspace, request, records, source_blobs)?;
    Ok(plan.receipt(request, revision, is_replayed))
}

/// Scope and predicate identity for one proposal.
struct ProposalTarget {
    scope: mneme_core::ScopeId,
    predicate: String,
}

impl ProposalTarget {
    fn parse(
        input: &ProvisionalConsolidationInput,
    ) -> Result<Self, crate::globalworkspace::WorkspaceError> {
        let scope = crate::globalworkspace::parse_scope_id(&input.scope)?;
        let predicate = proposal_predicate(input)?;
        Ok(ProposalTarget { scope, predicate })
    }
}

fn proposal_predicate(
    input: &ProvisionalConsolidationInput,
) -> Result<String, crate::globalworkspace::WorkspaceError> {
    let predicate = input
        .predicate
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(crate::globalworkspace::DEFAULT_PREDICATE)
        .to_owned();
    validate_predicate(&predicate)?;
    Ok(predicate)
}

/// Parsed valid-time interval together with its canonical retained string bounds.
struct ProposalValidity {
    valid_time: mneme_core::ValidTime,
    valid_from: Option<String>,
    valid_until: Option<String>,
}

impl ProposalValidity {
    fn parse(
        input: &ProvisionalConsolidationInput,
        at: mneme_core::Timestamp,
    ) -> Result<Self, crate::globalworkspace::WorkspaceError> {
        let valid_time = parse_valid_time(input, at)?;
        let (valid_from, valid_until) = match valid_time {
            mneme_core::ValidTime::Bounded { start, end } => (
                start.map(mneme_core::Timestamp::to_rfc3339),
                end.map(mneme_core::Timestamp::to_rfc3339),
            ),
            mneme_core::ValidTime::Unknown => (None, None),
        };
        Ok(ProposalValidity {
            valid_time,
            valid_from,
            valid_until,
        })
    }
}

/// The resolved subject entity for one proposal.
struct ProposalSubject {
    id: mneme_core::RecordId,
    label: String,
    needs_entity_draft: bool,
}

/// Deterministic record and revision identity for one proposal record.
struct RecordIdentity {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
}

/// Suffix policy for one deterministic proposal record identity.
struct IdentitySeed {
    record_suffix: &'static str,
    revision_suffix: &'static str,
}

const ASSERTION_SEED: IdentitySeed = IdentitySeed {
    record_suffix: "assertion",
    revision_suffix: "assertion-rev-1",
};

const SOURCE_SEED: IdentitySeed = IdentitySeed {
    record_suffix: "source",
    revision_suffix: "source-rev-1",
};

const EVIDENCE_SEED: IdentitySeed = IdentitySeed {
    record_suffix: "evidence",
    revision_suffix: "evidence-rev-1",
};

impl RecordIdentity {
    fn derive(proposal_key: &str, seed: IdentitySeed) -> Self {
        let record_id = crate::globalworkspace::deterministic_record_id(&format!(
            "{proposal_key}:{}",
            seed.record_suffix
        ));
        let revision_id = crate::globalworkspace::deterministic_revision_id(&format!(
            "{proposal_key}:{}",
            seed.revision_suffix
        ));
        RecordIdentity {
            record_id,
            revision_id,
        }
    }
}

/// Deterministic identities for the assertion, source, and evidence of one proposal.
struct ProposalIdentifiers {
    assertion: RecordIdentity,
    source: RecordIdentity,
    evidence: RecordIdentity,
}

impl ProposalIdentifiers {
    fn derive(scope: &mneme_core::ScopeId, provenance_hex: &str) -> Self {
        let proposal_key = format!("mneme-gw-proposal-v1:{scope}:{provenance_hex}");
        let assertion = RecordIdentity::derive(&proposal_key, ASSERTION_SEED);
        let source = RecordIdentity::derive(&proposal_key, SOURCE_SEED);
        let evidence = RecordIdentity::derive(&proposal_key, EVIDENCE_SEED);
        ProposalIdentifiers {
            assertion,
            source,
            evidence,
        }
    }
}

/// Canonical provenance bytes and their digest for one proposal.
struct ProposalProvenance {
    bytes: Vec<u8>,
    hex: String,
}

impl ProposalProvenance {
    fn build(
        request: &ProposeConsolidationRequest,
        target: &ProposalTarget,
        subject: &ProposalSubject,
        validity: &ProposalValidity,
    ) -> Result<Self, crate::globalworkspace::WorkspaceError> {
        let scope_text = target.scope.to_string();
        let document = provenance_document(request, target, &scope_text, subject, validity);
        let bytes = serde_json::to_vec(&document).map_err(serialization_error)?;
        let hex = hex_sha256(&bytes);
        Ok(ProposalProvenance { bytes, hex })
    }
}

fn provenance_document<'a>(
    request: &'a ProposeConsolidationRequest,
    target: &'a ProposalTarget,
    scope_text: &'a str,
    subject: &'a ProposalSubject,
    validity: &'a ProposalValidity,
) -> ProvenanceSourceDocument<'a> {
    ProvenanceSourceDocument {
        schema: crate::globalworkspace::PROVISIONAL_SOURCE_SCHEMA,
        session_id: request.input.session_id.trim(),
        source_digest: request.input.source_digest.trim(),
        surprise_score: request.input.surprise_score,
        scope: scope_text,
        subject: &subject.label,
        predicate: &target.predicate,
        claim_text: request.input.claim_text.trim(),
        evidence_refs: &request.input.evidence_refs,
        valid_from: validity.valid_from.as_deref(),
        valid_until: validity.valid_until.as_deref(),
    }
}

/// Snapshot facts needed to preserve the atomic batch shape on idempotent replay.
struct SnapshotFacts {
    prior_sequence: u64,
    is_initial_source_commit: bool,
}

impl SnapshotFacts {
    fn capture(
        snapshot: &mneme_store::Snapshot,
        subject: &ProposalSubject,
        source_id: mneme_core::RecordId,
    ) -> Self {
        let is_initial_source_commit = source_committed_with_subject(snapshot, subject, source_id);
        SnapshotFacts {
            prior_sequence: snapshot.sequence,
            is_initial_source_commit,
        }
    }
}

fn source_committed_with_subject(
    snapshot: &mneme_store::Snapshot,
    subject: &ProposalSubject,
    source_id: mneme_core::RecordId,
) -> bool {
    !subject.needs_entity_draft
        && snapshot
            .records
            .iter()
            .find(|record| record.record_id.eq(&subject.id))
            .zip(
                snapshot
                    .records
                    .iter()
                    .find(|record| record.record_id.eq(&source_id)),
            )
            .is_some_and(|(entity, source)| {
                entity
                    .recorded
                    .revision_order()
                    .eq(&source.recorded.revision_order())
            })
}

/// Prepared deterministic inputs for one provisional proposal commit.
struct ProposalPlan {
    target: ProposalTarget,
    validity: ProposalValidity,
    subject: ProposalSubject,
    provenance: ProposalProvenance,
    ids: ProposalIdentifiers,
    ancestry: Vec<mneme_core::Reference>,
    facts: SnapshotFacts,
}

impl ProposalPlan {
    fn prepare(
        workspace: &mut mneme_store::Workspace,
        request: &ProposeConsolidationRequest,
        target: ProposalTarget,
        validity: ProposalValidity,
    ) -> Result<Self, crate::globalworkspace::WorkspaceError> {
        let view = proposal_view(workspace)?;
        let snapshot = view.snapshot();
        // Run ancestry checks completely BEFORE building or committing any records,
        // guaranteeing zero partial mutations when an upstream reference is refused.
        let ancestry = collect_in_scope_ancestry(&view, &target.scope, &request.input)?;
        let subject = resolve_subject(snapshot, &target.scope, &request.input)?;
        let provenance = ProposalProvenance::build(request, &target, &subject, &validity)?;
        let ids = ProposalIdentifiers::derive(&target.scope, &provenance.hex);
        let facts = SnapshotFacts::capture(snapshot, &subject, ids.source.record_id);
        Ok(ProposalPlan {
            target,
            validity,
            subject,
            provenance,
            ids,
            ancestry,
            facts,
        })
    }

    fn record_batch(
        &self,
        request: &ProposeConsolidationRequest,
    ) -> Result<
        (
            Vec<mneme_store::RecordDraft>,
            Vec<mneme_store::SourceBlobDraft>,
        ),
        crate::globalworkspace::WorkspaceError,
    > {
        let mut records = Vec::new();
        let mut source_blobs = Vec::new();
        if let Some(entity) = self.entity_draft() {
            records.push(entity);
        }
        let (source, blob) = self.source_draft()?;
        records.push(source);
        source_blobs.push(blob);
        records.push(self.evidence_draft()?);
        records.push(self.assertion_draft(request));
        Ok((records, source_blobs))
    }

    fn entity_draft(&self) -> Option<mneme_store::RecordDraft> {
        if !self.subject.needs_entity_draft && !self.facts.is_initial_source_commit {
            return None;
        }
        let entity_rev = crate::globalworkspace::deterministic_revision_id(&format!(
            "mneme-gw-entity-v1:{}:{}:rev-1",
            self.target.scope, self.subject.label
        ));
        Some(build_subject_entity_draft(
            self.subject.id,
            entity_rev,
            &self.target.scope,
            &self.subject.label,
        ))
    }

    fn source_draft(
        &self,
    ) -> Result<
        (mneme_store::RecordDraft, mneme_store::SourceBlobDraft),
        crate::globalworkspace::WorkspaceError,
    > {
        let path_hint = format!(
            "gw/proposals/{}.json",
            self.ids.assertion.record_id.to_hex()
        );
        mneme_memory::build_source(
            self.ids.source.record_id,
            self.ids.source.revision_id,
            &self.target.scope,
            mneme_memory::SourceOptions {
                bytes: &self.provenance.bytes,
                media_type: "application/json",
                entity: Some(self.subject.id),
                path_hint: Some(&path_hint),
            },
        )
        .map_err(memory_error)
    }

    fn evidence_draft(
        &self,
    ) -> Result<mneme_store::RecordDraft, crate::globalworkspace::WorkspaceError> {
        let span = evidence_span(self.provenance.bytes.len())?;
        Ok(mneme_memory::build_evidence(
            self.ids.evidence.record_id,
            self.ids.evidence.revision_id,
            &self.target.scope,
            mneme_memory::EvidenceOptions {
                assertion: self.ids.assertion.record_id,
                source: self.ids.source.record_id,
                source_revision: self.ids.source.revision_id,
                span: Some(span),
                anchor: Some("provisional-consolidation"),
                relation: mneme_memory::SupportRelation::Supports,
                origin: mneme_core::Origin::ModelExtraction,
                ancestry: &self.ancestry,
            },
        ))
    }

    fn assertion_draft(&self, request: &ProposeConsolidationRequest) -> mneme_store::RecordDraft {
        let model_tag = format!("fast-loop:{}", request.input.session_id.trim());
        let prompt_tag = format!(
            "source_digest={},surprise_score={:.6}",
            request.input.source_digest.trim(),
            request.input.surprise_score
        );
        let evidence_ref = mneme_core::Reference::local(
            self.ids.evidence.record_id,
            mneme_core::RecordKind::Evidence,
        );
        self.build_assertion(
            request,
            evidence_ref,
            (model_tag.as_str(), prompt_tag.as_str()),
        )
    }

    fn build_assertion(
        &self,
        request: &ProposeConsolidationRequest,
        evidence_ref: mneme_core::Reference,
        tags: (&str, &str),
    ) -> mneme_store::RecordDraft {
        // `build_proposed_assertion` always sets `lifecycle = proposed`; automatic promotion
        // is structurally impossible on this path (#71).
        mneme_memory::build_proposed_assertion(
            self.ids.assertion.record_id,
            self.ids.assertion.revision_id,
            &self.target.scope,
            mneme_memory::ProposedAssertionOptions {
                subject: self.subject.id,
                predicate: &self.target.predicate,
                value: mneme_core::Value::string(request.input.claim_text.trim()),
                stance: mneme_memory::Stance::Affirm,
                origin: mneme_core::Origin::ModelExtraction,
                asserted_by: &request.actor,
                valid_time: self.validity.valid_time,
                evidence: &[evidence_ref],
                extraction: Some(tags),
                superseded_by: None,
            },
        )
    }

    fn commit(
        &self,
        workspace: &mut mneme_store::Workspace,
        request: &ProposeConsolidationRequest,
        records: Vec<mneme_store::RecordDraft>,
        source_blobs: Vec<mneme_store::SourceBlobDraft>,
    ) -> Result<(mneme_core::WorkspaceRevisionId, bool), crate::globalworkspace::WorkspaceError>
    {
        let idempotency_key = proposal_idempotency_key(request, &self.provenance.hex);
        let mut memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        let outcome = memory
            .commit(mneme_memory::Batch {
                actor: request.actor.clone(),
                scope: self.target.scope.clone(),
                idempotency_key,
                records,
                source_blobs,
                publications: Vec::new(),
            })
            .map_err(memory_error)?;
        let is_replayed = outcome.sequence <= self.facts.prior_sequence;
        Ok((outcome.revision, is_replayed))
    }

    fn receipt(
        self,
        request: &ProposeConsolidationRequest,
        revision: mneme_core::WorkspaceRevisionId,
        is_replayed: bool,
    ) -> ProvisionalConsolidationReceipt {
        ProvisionalConsolidationReceipt {
            schema: crate::globalworkspace::PROVISIONAL_PROPOSAL_RECEIPT_SCHEMA.to_owned(),
            status: "provisional".to_owned(),
            lifecycle: mneme_core::Lifecycle::Proposed.symbol().to_owned(),
            promoted: false,
            proposal_id: self.ids.assertion.record_id.to_hex(),
            revision_id: self.ids.assertion.revision_id.to_hex(),
            subject_id: self.subject.id.to_hex(),
            predicate: self.target.predicate,
            source_id: self.ids.source.record_id.to_hex(),
            source_revision_id: self.ids.source.revision_id.to_hex(),
            evidence_id: self.ids.evidence.record_id.to_hex(),
            scope: self.target.scope.to_string(),
            session_id: request.input.session_id.trim().to_owned(),
            source_digest: request.input.source_digest.trim().to_owned(),
            surprise_score: request.input.surprise_score,
            evidence_refs: request.input.evidence_refs.clone(),
            workspace_revision: revision.to_hex(),
            replayed: is_replayed,
        }
    }
}

fn proposal_view(
    workspace: &mut mneme_store::Workspace,
) -> Result<mneme_memory::View, crate::globalworkspace::WorkspaceError> {
    let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    memory.view().map_err(memory_error)
}

fn evidence_span(
    document_bytes: usize,
) -> Result<mneme_core::SourceSpan, crate::globalworkspace::WorkspaceError> {
    let end_offset_bytes = crate::globalworkspace::usize_to_u64(document_bytes)?
        .checked_sub(1)
        .ok_or_else(|| {
            crate::globalworkspace::WorkspaceError::InvalidInput(
                "provenance document must be non-empty".to_owned(),
            )
        })?;
    mneme_core::SourceSpan::new(0, end_offset_bytes)
        .map_err(|message| crate::globalworkspace::WorkspaceError::InvalidInput(message.to_owned()))
}

fn proposal_idempotency_key(request: &ProposeConsolidationRequest, provenance_hex: &str) -> String {
    request
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("gw-propose-{}", &provenance_hex[..24]))
}

/// Explicitly validate, promote, or reject a provisional consolidation proposal.
pub fn review_consolidation(
    workspace: &mut mneme_store::Workspace,
    request: &ReviewConsolidationRequest,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    validate_review_request(request)?;
    let (view, assertion) = review_target(workspace, request.proposal_id)?;
    let base_revision = view.revision();
    let report = evaluate_proposal(&view, &assertion, request.at)?;
    let change = ReviewChange {
        assertion: &assertion,
        request,
        base_revision,
        report,
    };
    apply_review_action(workspace, change)
}

fn review_target(
    workspace: &mut mneme_store::Workspace,
    proposal_id: mneme_core::RecordId,
) -> Result<(mneme_memory::View, mneme_memory::AssertionView), crate::globalworkspace::WorkspaceError>
{
    let view = {
        let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        memory.view().map_err(memory_error)?
    };
    let assertion = view.assertion(proposal_id).map_err(not_found_error)?;
    Ok((view, assertion))
}

struct ReviewChange<'a> {
    assertion: &'a mneme_memory::AssertionView,
    request: &'a ReviewConsolidationRequest,
    base_revision: mneme_core::WorkspaceRevisionId,
    report: ValidationReport,
}

fn apply_review_action(
    workspace: &mut mneme_store::Workspace,
    change: ReviewChange<'_>,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    match change.request.action {
        ReviewAction::Validate => Ok(build_validation_receipt(
            change.assertion,
            change.report,
            change.base_revision,
            change.request.action.name(),
        )),
        ReviewAction::Promote => promote_review(workspace, change),
        ReviewAction::Reject => reject_review(workspace, change),
    }
}

fn promote_review(
    workspace: &mut mneme_store::Workspace,
    change: ReviewChange<'_>,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    ensure_promotable(change.assertion, &change.report)?;
    let transition = ReviewTransition::accept(
        change.assertion,
        change.base_revision,
        change.request,
        change.report,
    );
    commit_review_transition(workspace, transition)
}

fn ensure_promotable(
    assertion: &mneme_memory::AssertionView,
    report: &ValidationReport,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if !report.promotable {
        return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
            format!(
                "proposal {} cannot be promoted: {}",
                assertion.record.record_id.to_hex(),
                report.issues.join("; ")
            ),
        ));
    }
    Ok(())
}

fn reject_review(
    workspace: &mut mneme_store::Workspace,
    change: ReviewChange<'_>,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    ensure_rejectable(change.assertion)?;
    let transition = ReviewTransition::reject(
        change.assertion,
        change.base_revision,
        change.request,
        change.report,
    );
    commit_review_transition(workspace, transition)
}

fn ensure_rejectable(
    assertion: &mneme_memory::AssertionView,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
        return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
            format!(
                "proposal {} is in lifecycle '{}' and cannot be rejected as provisional; use `mneme memory retain retract` for accepted beliefs",
                assertion.record.record_id.to_hex(),
                assertion.lifecycle.symbol()
            ),
        ));
    }
    Ok(())
}

fn validate_review_request(
    request: &ReviewConsolidationRequest,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if request.actor.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "actor must be non-empty".to_owned(),
        ));
    }
    if request.policy.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "policy must be non-empty".to_owned(),
        ));
    }
    if request.rationale.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "rationale must be non-empty".to_owned(),
        ));
    }
    Ok(())
}

fn build_validation_receipt(
    assertion: &mneme_memory::AssertionView,
    report: ValidationReport,
    base_revision: mneme_core::WorkspaceRevisionId,
    action_name: &str,
) -> ConsolidationReviewReceipt {
    ConsolidationReviewReceipt {
        schema: crate::globalworkspace::CONSOLIDATION_REVIEW_RECEIPT_SCHEMA.to_owned(),
        action: action_name.to_owned(),
        proposal_id: assertion.record.record_id.to_hex(),
        scope: assertion.record.scope.to_string(),
        status: lifecycle_status_label(assertion.lifecycle).to_owned(),
        lifecycle: assertion.lifecycle.symbol().to_owned(),
        valid: report.valid,
        promotable: report.promotable,
        has_conflicts: !report.conflicting_claim_ids.is_empty(),
        conflicting_claim_ids: report.conflicting_claim_ids,
        issues: report.issues,
        source_refs: report.source_refs,
        decision_id: assertion.decision.map(|id| id.to_hex()),
        workspace_revision: base_revision.to_hex(),
        mutated: false,
        replayed: false,
    }
}

struct ValidationReport {
    valid: bool,
    promotable: bool,
    conflicting_claim_ids: Vec<String>,
    issues: Vec<String>,
    source_refs: Vec<crate::globalworkspace::SourceRef>,
}

fn evaluate_proposal(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    at: mneme_core::Timestamp,
) -> Result<ValidationReport, crate::globalworkspace::WorkspaceError> {
    let (issues, source_refs) = collect_validation_issues(view, assertion);
    let conflicting_claim_ids = collect_conflicting_claim_ids(view, assertion, at)?;
    let is_valid = issues.is_empty();
    let is_promotable = is_valid && assertion.lifecycle == mneme_core::Lifecycle::Proposed;
    Ok(ValidationReport {
        valid: is_valid,
        promotable: is_promotable,
        conflicting_claim_ids,
        issues,
        source_refs,
    })
}

fn collect_validation_issues(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> (Vec<String>, Vec<crate::globalworkspace::SourceRef>) {
    let mut issues = Vec::new();
    if let Some(issue) = lifecycle_issue(assertion) {
        issues.push(issue);
    }
    if let Some(issue) = suppression_issue(view, assertion) {
        issues.push(issue);
    }
    let (source_refs, withdrawn_sources) =
        crate::globalworkspace::collect_eligible_source_refs(view, assertion);
    issues.extend(evidence_issues(assertion, &source_refs, &withdrawn_sources));
    if let Some(issue) = retained_source_issue(&source_refs) {
        issues.push(issue);
    }
    (issues, source_refs)
}

fn lifecycle_issue(assertion: &mneme_memory::AssertionView) -> Option<String> {
    if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
        return Some(format!(
            "assertion lifecycle is '{}', expected 'proposed'",
            assertion.lifecycle.symbol()
        ));
    }
    None
}

fn suppression_issue(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
) -> Option<String> {
    if view.suppression_for(&assertion.record).is_some()
        || view.is_withdrawn(assertion.record.record_id)
    {
        return Some("assertion has an active retention suppression".to_owned());
    }
    None
}

fn evidence_issues(
    assertion: &mneme_memory::AssertionView,
    source_refs: &[crate::globalworkspace::SourceRef],
    withdrawn_sources: &[mneme_core::RecordId],
) -> Vec<String> {
    let mut issues = Vec::new();
    if assertion.evidence.is_empty() {
        issues.push("proposal has no evidence records".to_owned());
    } else if source_refs.is_empty() {
        issues.push("all supporting evidence or sources are unavailable or withdrawn".to_owned());
    }
    if !withdrawn_sources.is_empty() {
        issues.push(format!(
            "{} supporting source(s) withdrawn or unavailable",
            withdrawn_sources.len()
        ));
    }
    issues
}

fn retained_source_issue(source_refs: &[crate::globalworkspace::SourceRef]) -> Option<String> {
    // Verify at least one eligible source currently has retained bytes.
    let has_retained_source = source_refs
        .iter()
        .any(|source_ref| source_ref.availability == "retained");
    if !source_refs.is_empty() && !has_retained_source {
        return Some("no retained backing source remains available".to_owned());
    }
    None
}

fn collect_conflicting_claim_ids(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    at: mneme_core::Timestamp,
) -> Result<Vec<String>, crate::globalworkspace::WorkspaceError> {
    // Check conflicts against currently active beliefs in the same scope at `at`.
    let belief_view = proposal_conflict_view(assertion, at);
    let active_beliefs = view.current_beliefs(&belief_view).map_err(memory_error)?;
    let mut conflicting_claim_ids = Vec::with_capacity(active_beliefs.len());
    for existing in active_beliefs {
        if is_conflicting_belief(&existing, assertion) {
            conflicting_claim_ids.push(existing.record.record_id.to_hex());
        }
    }
    conflicting_claim_ids.sort();
    conflicting_claim_ids.dedup();
    Ok(conflicting_claim_ids)
}

fn proposal_conflict_view(
    assertion: &mneme_memory::AssertionView,
    at: mneme_core::Timestamp,
) -> mneme_memory::BeliefView {
    mneme_memory::BeliefView {
        scope: assertion.record.scope.clone(),
        at,
        include_hypothetical: false,
        include_disputed: true,
    }
}

fn is_conflicting_belief(
    existing: &mneme_memory::AssertionView,
    assertion: &mneme_memory::AssertionView,
) -> bool {
    if existing.record.record_id == assertion.record.record_id {
        return false;
    }
    if existing.subject != assertion.subject || existing.predicate != assertion.predicate {
        return false;
    }
    has_active_conflict(existing, assertion)
}

fn has_active_conflict(
    existing: &mneme_memory::AssertionView,
    assertion: &mneme_memory::AssertionView,
) -> bool {
    match (existing.stance, assertion.stance) {
        (mneme_memory::Stance::Affirm, mneme_memory::Stance::Deny)
        | (mneme_memory::Stance::Deny, mneme_memory::Stance::Affirm) => true,
        (mneme_memory::Stance::Affirm, mneme_memory::Stance::Affirm) => {
            existing.value != assertion.value
        }
        _ => false,
    }
}

struct ReviewTransition<'a> {
    assertion: &'a mneme_memory::AssertionView,
    base_revision: mneme_core::WorkspaceRevisionId,
    request: &'a ReviewConsolidationRequest,
    decision_kind: mneme_memory::DecisionKind,
    next_lifecycle: mneme_core::Lifecycle,
    outcome_word: &'a str,
    report: ValidationReport,
}

impl<'a> ReviewTransition<'a> {
    fn accept(
        assertion: &'a mneme_memory::AssertionView,
        base_revision: mneme_core::WorkspaceRevisionId,
        request: &'a ReviewConsolidationRequest,
        report: ValidationReport,
    ) -> Self {
        ReviewTransition {
            assertion,
            base_revision,
            request,
            decision_kind: mneme_memory::DecisionKind::Acceptance,
            next_lifecycle: mneme_core::Lifecycle::Accepted,
            outcome_word: "accepted",
            report,
        }
    }

    fn reject(
        assertion: &'a mneme_memory::AssertionView,
        base_revision: mneme_core::WorkspaceRevisionId,
        request: &'a ReviewConsolidationRequest,
        report: ValidationReport,
    ) -> Self {
        ReviewTransition {
            assertion,
            base_revision,
            request,
            decision_kind: mneme_memory::DecisionKind::Retraction,
            next_lifecycle: mneme_core::Lifecycle::Retracted,
            outcome_word: "retracted",
            report,
        }
    }
}

struct ReviewCommitPlan {
    decision_id: mneme_core::RecordId,
    idempotency_key: String,
    records: Vec<mneme_store::RecordDraft>,
}

fn plan_review_commit(transition: &ReviewTransition<'_>) -> ReviewCommitPlan {
    let transition_tag = review_transition_tag(transition);
    let (decision_id, decision_rev, next_assertion_rev) = review_decision_ids(&transition_tag);
    let evidence_refs = review_evidence_refs(transition.assertion);
    let decision_draft =
        review_decision_draft(transition, decision_id, decision_rev, &evidence_refs);
    let decision_ref = mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision);
    let assertion_revision_draft =
        review_assertion_revision_draft(transition, next_assertion_rev, decision_ref);
    let idempotency_key = review_idempotency_key(transition.request, &transition_tag);
    ReviewCommitPlan {
        decision_id,
        idempotency_key,
        records: vec![decision_draft, assertion_revision_draft],
    }
}

fn review_transition_tag(transition: &ReviewTransition<'_>) -> String {
    format!(
        "mneme-gw-review-v1:{}:{}:{}:{}:{}",
        transition.assertion.record.record_id.to_hex(),
        transition.assertion.record.revision_id.to_hex(),
        transition.base_revision.to_hex(),
        transition.request.action.name(),
        transition.request.actor
    )
}

fn review_decision_ids(
    tag: &str,
) -> (
    mneme_core::RecordId,
    mneme_core::RevisionId,
    mneme_core::RevisionId,
) {
    let decision_id = crate::globalworkspace::deterministic_record_id(&format!("{tag}:decision"));
    let decision_rev =
        crate::globalworkspace::deterministic_revision_id(&format!("{tag}:decision-rev"));
    let next_assertion_rev =
        crate::globalworkspace::deterministic_revision_id(&format!("{tag}:assertion-rev"));
    (decision_id, decision_rev, next_assertion_rev)
}

fn review_evidence_refs(assertion: &mneme_memory::AssertionView) -> Vec<mneme_core::Reference> {
    assertion
        .evidence
        .iter()
        .map(|ev_id| mneme_core::Reference::local(*ev_id, mneme_core::RecordKind::Evidence))
        .collect()
}

fn review_decision_draft(
    transition: &ReviewTransition<'_>,
    decision_id: mneme_core::RecordId,
    decision_rev: mneme_core::RevisionId,
    evidence_refs: &[mneme_core::Reference],
) -> mneme_store::RecordDraft {
    mneme_memory::build_decision(
        decision_id,
        decision_rev,
        &transition.assertion.record.scope,
        mneme_memory::DecisionOptions {
            kind: transition.decision_kind.clone(),
            target: transition.assertion.record.record_id,
            actor: &transition.request.actor,
            policy: transition.request.policy.trim(),
            input_revision: transition.base_revision,
            outcome: transition.outcome_word,
            rationale: transition.request.rationale.trim(),
            evidence: evidence_refs,
            related: &[],
        },
    )
}

fn review_assertion_revision_draft(
    transition: &ReviewTransition<'_>,
    next_assertion_rev: mneme_core::RevisionId,
    decision_ref: mneme_core::Reference,
) -> mneme_store::RecordDraft {
    mneme_memory::build_assertion_revision(
        &transition.assertion.record,
        next_assertion_rev,
        transition.next_lifecycle,
        decision_ref,
        None,
    )
}

fn review_idempotency_key(request: &ReviewConsolidationRequest, tag: &str) -> String {
    request
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("gw-review-{}", hex_sha256(tag.as_bytes())))
}

fn commit_review_transition(
    workspace: &mut mneme_store::Workspace,
    transition: ReviewTransition<'_>,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    let plan = plan_review_commit(&transition);
    let (decision_id, revision, is_replayed) = commit_review_batch(workspace, &transition, plan)?;
    Ok(commit_receipt(
        transition,
        decision_id,
        revision,
        is_replayed,
    ))
}

fn commit_review_batch(
    workspace: &mut mneme_store::Workspace,
    transition: &ReviewTransition<'_>,
    plan: ReviewCommitPlan,
) -> Result<
    (mneme_core::RecordId, mneme_core::WorkspaceRevisionId, bool),
    crate::globalworkspace::WorkspaceError,
> {
    let prior_sequence = workspace.snapshot().map_err(store_error)?.sequence;
    let decision_id = plan.decision_id;
    let batch = review_transition_batch(transition, plan);
    let mut memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    let commit_outcome = memory
        .commit_at_base(batch, transition.base_revision)
        .map_err(memory_error)?;
    Ok((
        decision_id,
        commit_outcome.revision,
        commit_outcome.sequence <= prior_sequence,
    ))
}

fn review_transition_batch(
    transition: &ReviewTransition<'_>,
    plan: ReviewCommitPlan,
) -> mneme_memory::Batch {
    mneme_memory::Batch {
        actor: transition.request.actor.clone(),
        scope: transition.assertion.record.scope.clone(),
        idempotency_key: plan.idempotency_key,
        records: plan.records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
    }
}

fn commit_receipt(
    transition: ReviewTransition<'_>,
    decision_id: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
    is_replayed: bool,
) -> ConsolidationReviewReceipt {
    ConsolidationReviewReceipt {
        schema: crate::globalworkspace::CONSOLIDATION_REVIEW_RECEIPT_SCHEMA.to_owned(),
        action: transition.request.action.name().to_owned(),
        proposal_id: transition.assertion.record.record_id.to_hex(),
        scope: transition.assertion.record.scope.to_string(),
        status: lifecycle_status_label(transition.next_lifecycle).to_owned(),
        lifecycle: transition.next_lifecycle.symbol().to_owned(),
        valid: transition.report.valid,
        promotable: false,
        has_conflicts: !transition.report.conflicting_claim_ids.is_empty(),
        conflicting_claim_ids: transition.report.conflicting_claim_ids,
        issues: transition.report.issues,
        source_refs: transition.report.source_refs,
        decision_id: Some(decision_id.to_hex()),
        workspace_revision: revision.to_hex(),
        mutated: true,
        replayed: is_replayed,
    }
}

fn validate_proposal_input(
    input: &ProvisionalConsolidationInput,
    actor: &str,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    require_non_empty((actor, "actor"))?;
    require_non_empty((&input.source_digest, "source_digest"))?;
    require_non_empty((&input.session_id, "session_id"))?;
    validate_surprise_score(input.surprise_score)?;
    validate_claim_text(&input.claim_text)?;
    validate_evidence_refs(&input.evidence_refs)
}

fn require_non_empty(
    (value, field): (&str, &str),
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if value.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            format!("{field} must be non-empty"),
        ));
    }
    Ok(())
}

fn validate_surprise_score(score: f64) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if !score.is_finite() || score < 0.0 {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "surprise_score must be a finite non-negative number".to_owned(),
        ));
    }
    Ok(())
}

fn validate_claim_text(text: &str) -> Result<(), crate::globalworkspace::WorkspaceError> {
    require_non_empty((text, "claim_text"))?;
    let claim_bytes = crate::globalworkspace::usize_to_u64(text.trim().len())?;
    if claim_bytes > crate::globalworkspace::MAX_CLAIM_TEXT_BYTES {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            format!(
                "claim_text exceeds maximum length of {} bytes",
                crate::globalworkspace::MAX_CLAIM_TEXT_BYTES
            ),
        ));
    }
    Ok(())
}

fn validate_evidence_refs(
    evidence_refs: &[String],
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if evidence_refs.is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "evidence_refs must contain at least one provenance reference".to_owned(),
        ));
    }
    if evidence_refs
        .iter()
        .any(|reference| reference.trim().is_empty())
    {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "evidence_refs must not contain empty references".to_owned(),
        ));
    }
    Ok(())
}

fn validate_predicate(predicate: &str) -> Result<(), crate::globalworkspace::WorkspaceError> {
    let has_valid_chars = predicate
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
    if predicate.is_empty() || !has_valid_chars {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            format!(
                "predicate {predicate:?} must contain only ASCII alphanumeric, '-', '_', or '.' characters"
            ),
        ));
    }
    Ok(())
}

fn parse_valid_time(
    input: &ProvisionalConsolidationInput,
    default_at: mneme_core::Timestamp,
) -> Result<mneme_core::ValidTime, crate::globalworkspace::WorkspaceError> {
    let start = parse_valid_from(input.valid_from.as_deref(), default_at)?;
    match input.valid_until.as_deref() {
        Some(text) => parse_valid_until(start, text),
        None => Ok(mneme_core::ValidTime::since(start)),
    }
}

fn parse_valid_from(
    text: Option<&str>,
    default_at: mneme_core::Timestamp,
) -> Result<mneme_core::Timestamp, crate::globalworkspace::WorkspaceError> {
    match text {
        Some(text) => mneme_core::Timestamp::parse(text).map_err(|message| {
            crate::globalworkspace::WorkspaceError::InvalidInput(format!("valid_from: {message}"))
        }),
        None => Ok(default_at),
    }
}

fn parse_valid_until(
    start: mneme_core::Timestamp,
    text: &str,
) -> Result<mneme_core::ValidTime, crate::globalworkspace::WorkspaceError> {
    let end = mneme_core::Timestamp::parse(text).map_err(|message| {
        crate::globalworkspace::WorkspaceError::InvalidInput(format!("valid_until: {message}"))
    })?;
    mneme_core::ValidTime::between(start, end)
        .map_err(|message| crate::globalworkspace::WorkspaceError::InvalidInput(message.to_owned()))
}

fn resolve_subject(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    input: &ProvisionalConsolidationInput,
) -> Result<ProposalSubject, crate::globalworkspace::WorkspaceError> {
    let raw_subject = raw_subject_label(input);
    if let Some((id, label)) = existing_subject(snapshot, scope, &raw_subject) {
        return Ok(ProposalSubject {
            id,
            label,
            needs_entity_draft: false,
        });
    }
    Ok(derived_proposal_subject(snapshot, scope, raw_subject))
}

fn raw_subject_label(input: &ProvisionalConsolidationInput) -> String {
    input
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("session:{}", input.session_id.trim()))
}

fn derived_proposal_subject(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    raw_subject: String,
) -> ProposalSubject {
    let derived_id = derived_subject_id(scope, &raw_subject);
    let is_already_present = subject_present(snapshot, scope, derived_id);
    ProposalSubject {
        id: derived_id,
        label: raw_subject,
        needs_entity_draft: !is_already_present,
    }
}

fn existing_subject(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    raw_subject: &str,
) -> Option<(mneme_core::RecordId, String)> {
    let explicit_id = mneme_core::RecordId::from_hex(raw_subject).ok()?;
    let existing = snapshot.records.iter().find(|record| {
        record.record_id == explicit_id
            && record.scope == *scope
            && record.kind == mneme_core::RecordKind::Entity
    })?;
    let label = existing
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or(raw_subject)
        .to_owned();
    Some((explicit_id, label))
}

fn derived_subject_id(scope: &mneme_core::ScopeId, raw_subject: &str) -> mneme_core::RecordId {
    crate::globalworkspace::deterministic_record_id(&format!(
        "mneme-gw-entity-v1:{scope}:{raw_subject}"
    ))
}

fn subject_present(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
) -> bool {
    snapshot.records.iter().any(|record| {
        record.record_id == record_id
            && record.scope == *scope
            && record.kind == mneme_core::RecordKind::Entity
    })
}

fn build_subject_entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    label: &str,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload: subject_payload(label),
    }
}

fn subject_payload(label: &str) -> mneme_core::Payload {
    let props = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("subject-key"),
        mneme_core::Value::string(label),
    )]);
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("workspace-subject"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn collect_in_scope_ancestry(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    input: &ProvisionalConsolidationInput,
) -> Result<Vec<mneme_core::Reference>, crate::globalworkspace::WorkspaceError> {
    let snapshot = view.snapshot();
    let mut ancestry = Vec::with_capacity(input.evidence_refs.len());
    for reference_text in &input.evidence_refs {
        if let Some(reference) = in_scope_ancestry(view, snapshot, scope, reference_text)? {
            ancestry.push(reference);
        }
    }
    Ok(ancestry)
}

fn in_scope_ancestry(
    view: &mneme_memory::View,
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    reference_text: &str,
) -> Result<Option<mneme_core::Reference>, crate::globalworkspace::WorkspaceError> {
    let Some(record) = scoped_record(snapshot, scope, reference_text) else {
        return Ok(None);
    };
    if view.is_withdrawn(record.record_id) || view.suppression_for(record).is_some() {
        return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
            format!(
                "evidence_ref {} references a withdrawn or forgotten record",
                record.record_id.to_hex()
            ),
        ));
    }
    ancestry_reference(view, record)
}

fn scoped_record<'a>(
    snapshot: &'a mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    reference_text: &str,
) -> Option<&'a mneme_core::RecordEnvelope> {
    let candidate_id = mneme_core::RecordId::from_hex(reference_text.trim()).ok()?;
    snapshot
        .records
        .iter()
        .find(|record| record.record_id == candidate_id && record.scope == *scope)
}

fn ancestry_reference(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
) -> Result<Option<mneme_core::Reference>, crate::globalworkspace::WorkspaceError> {
    if record.kind == mneme_core::RecordKind::SourceRevision {
        return source_ancestry_reference(view, record);
    }
    if record.kind == mneme_core::RecordKind::Assertion {
        return assertion_ancestry_reference(view, record);
    }
    if record.kind == mneme_core::RecordKind::Episode {
        return Ok(Some(mneme_core::Reference::local(
            record.record_id,
            record.kind,
        )));
    }
    Ok(None)
}

fn source_ancestry_reference(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
) -> Result<Option<mneme_core::Reference>, crate::globalworkspace::WorkspaceError> {
    let source = mneme_memory::SourceView::parse(record.clone()).map_err(memory_error)?;
    if source_roots_unavailable(view, &source) {
        return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
            format!(
                "evidence_ref {} references an erased or unavailable source",
                record.record_id.to_hex()
            ),
        ));
    }
    Ok(Some(mneme_core::Reference::local(
        record.record_id,
        record.kind,
    )))
}

fn source_roots_unavailable(view: &mneme_memory::View, source: &mneme_memory::SourceView) -> bool {
    source.availability == mneme_memory::SourceAvailability::Erased
        || view
            .source_roots(mneme_core::SourcePin::new(
                source.record.record_id,
                source.record.revision_id,
            ))
            .is_err()
}

fn assertion_ancestry_reference(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
) -> Result<Option<mneme_core::Reference>, crate::globalworkspace::WorkspaceError> {
    let ancestor = mneme_memory::AssertionView::parse(record.clone()).map_err(memory_error)?;
    ensure_active_assertion(&ancestor, record.record_id)?;
    ensure_eligible_support(view, &ancestor, record.record_id)?;
    Ok(Some(mneme_core::Reference::local(
        record.record_id,
        record.kind,
    )))
}

fn ensure_active_assertion(
    ancestor: &mneme_memory::AssertionView,
    record_id: mneme_core::RecordId,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if matches!(
        ancestor.lifecycle,
        mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
    ) || ancestor.superseded_by.is_some()
    {
        return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
            format!(
                "evidence_ref {} references a {} assertion",
                record_id.to_hex(),
                ancestor.lifecycle.symbol()
            ),
        ));
    }
    Ok(())
}

fn ensure_eligible_support(
    view: &mneme_memory::View,
    ancestor: &mneme_memory::AssertionView,
    record_id: mneme_core::RecordId,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    let (eligible_refs, _) = crate::globalworkspace::collect_eligible_source_refs(view, ancestor);
    if !ancestor.evidence.is_empty() && eligible_refs.is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
            format!(
                "evidence_ref {} references an assertion with withdrawn or ineligible support",
                record_id.to_hex()
            ),
        ));
    }
    Ok(())
}

fn lifecycle_status_label(lifecycle: mneme_core::Lifecycle) -> &'static str {
    match lifecycle {
        mneme_core::Lifecycle::Proposed => "provisional",
        mneme_core::Lifecycle::Accepted => "promoted",
        mneme_core::Lifecycle::Retracted => "rejected",
        mneme_core::Lifecycle::Superseded => "superseded",
        mneme_core::Lifecycle::Disputed => "disputed",
    }
}

fn hex_sha256(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len().saturating_mul(2));
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_proposal_inputs() {
        let base = ProvisionalConsolidationInput {
            source_digest: "abc123".to_owned(),
            session_id: "sess-1".to_owned(),
            surprise_score: 0.5,
            claim_text: "fact".to_owned(),
            scope: "project:demo".to_owned(),
            evidence_refs: vec!["step-1".to_owned()],
            subject: None,
            predicate: None,
            valid_from: None,
            valid_until: None,
        };
        assert!(validate_proposal_input(&base, "agent").is_ok());

        let mut negative_surprise = base.clone();
        negative_surprise.surprise_score = -0.1;
        assert!(validate_proposal_input(&negative_surprise, "agent").is_err());

        let mut nan_surprise = base.clone();
        nan_surprise.surprise_score = f64::NAN;
        assert!(validate_proposal_input(&nan_surprise, "agent").is_err());

        let mut empty_refs = base;
        empty_refs.evidence_refs.clear();
        assert!(validate_proposal_input(&empty_refs, "agent").is_err());
    }
}
