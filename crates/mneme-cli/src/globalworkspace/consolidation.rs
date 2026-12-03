//! Provisional consolidation write & review port (`propose -> validate -> promote | reject`).
//!
//! Honors `OnixResearch/mneme#71` and `#83`: external fast-loop discoveries are
//! committed strictly as `proposed` (`status = "provisional"`) assertions backed
//! by a retained canonical provenance source revision and pinned evidence.
//! Nothing here ever auto-promotes a belief.

use sha2::Digest as _;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewAction {
    Validate,
    Promote,
    Reject,
}

impl ReviewAction {
    /// Stable lower-case action name.
    pub const fn name(self) -> &'static str {
        match self {
            ReviewAction::Validate => "validate",
            ReviewAction::Promote => "promote",
            ReviewAction::Reject => "reject",
        }
    }
}

/// Request to validate, explicitly promote, or reject a provisional proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewConsolidationRequest {
    pub proposal_id: mneme_core::RecordId,
    pub action: ReviewAction,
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

    let scope = crate::globalworkspace::parse_scope_id(&request.input.scope)?;
    let predicate = request
        .input
        .predicate
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(crate::globalworkspace::DEFAULT_PREDICATE)
        .to_owned();
    validate_predicate(&predicate)?;

    let valid_time = parse_valid_time(&request.input, request.at)?;
    let (valid_from_canonical, valid_until_canonical) = match valid_time {
        mneme_core::ValidTime::Bounded { start, end } => (
            start.map(mneme_core::Timestamp::to_rfc3339),
            end.map(mneme_core::Timestamp::to_rfc3339),
        ),
        mneme_core::ValidTime::Unknown => (None, None),
    };

    let view = {
        let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        memory
            .view()
            .map_err(|error| crate::globalworkspace::WorkspaceError::Memory(error.to_string()))?
    };
    let snapshot = view.snapshot();

    // Run ancestry checks completely BEFORE building or committing any records,
    // guaranteeing zero partial mutations when an upstream reference is refused.
    let ancestry = collect_in_scope_ancestry(&view, &scope, &request.input)?;

    let (subject_id, subject_label, needs_entity_draft) =
        resolve_subject(snapshot, &scope, &request.input)?;

    // Build deterministic canonical provenance source bytes, binding canonical
    // `valid_from` / `valid_until` into proposal identity and default idempotency key.
    let provenance_doc = ProvenanceSourceDocument {
        schema: crate::globalworkspace::PROVISIONAL_SOURCE_SCHEMA,
        session_id: request.input.session_id.trim(),
        source_digest: request.input.source_digest.trim(),
        surprise_score: request.input.surprise_score,
        scope: &scope.to_string(),
        subject: &subject_label,
        predicate: &predicate,
        claim_text: request.input.claim_text.trim(),
        evidence_refs: &request.input.evidence_refs,
        valid_from: valid_from_canonical.as_deref(),
        valid_until: valid_until_canonical.as_deref(),
    };
    let provenance_bytes = serde_json::to_vec(&provenance_doc).map_err(|error| {
        crate::globalworkspace::WorkspaceError::Serialization(error.to_string())
    })?;
    let provenance_hex = hex_sha256(&provenance_bytes);

    let proposal_key = format!("mneme-gw-proposal-v1:{scope}:{provenance_hex}");
    let proposal_id =
        crate::globalworkspace::deterministic_record_id(&format!("{proposal_key}:assertion"));
    let proposal_rev = crate::globalworkspace::deterministic_revision_id(&format!(
        "{proposal_key}:assertion-rev-1"
    ));
    let source_id =
        crate::globalworkspace::deterministic_record_id(&format!("{proposal_key}:source"));
    let source_rev =
        crate::globalworkspace::deterministic_revision_id(&format!("{proposal_key}:source-rev-1"));
    let evidence_id =
        crate::globalworkspace::deterministic_record_id(&format!("{proposal_key}:evidence"));
    let evidence_rev = crate::globalworkspace::deterministic_revision_id(&format!(
        "{proposal_key}:evidence-rev-1"
    ));

    // Preserve identical atomic batch shape on idempotent replay when the
    // subject Entity was created in the exact same commit as this proposal's Source.
    let is_replaying_initial_entity_commit = !needs_entity_draft
        && snapshot
            .records
            .iter()
            .find(|record| record.record_id == subject_id)
            .zip(
                snapshot
                    .records
                    .iter()
                    .find(|record| record.record_id == source_id),
            )
            .is_some_and(|(entity, source)| {
                entity.recorded.revision_order() == source.recorded.revision_order()
            });

    let mut records = Vec::new();
    let mut source_blobs = Vec::new();

    if needs_entity_draft || is_replaying_initial_entity_commit {
        let entity_rev = crate::globalworkspace::deterministic_revision_id(&format!(
            "mneme-gw-entity-v1:{scope}:{subject_label}:rev-1"
        ));
        records.push(build_subject_entity_draft(
            subject_id,
            entity_rev,
            &scope,
            &subject_label,
        ));
    }

    let path_hint = format!("gw/proposals/{}.json", proposal_id.to_hex());
    let (source_draft, blob_draft) = mneme_memory::build_source(
        source_id,
        source_rev,
        &scope,
        mneme_memory::SourceOptions {
            bytes: &provenance_bytes,
            media_type: "application/json",
            entity: Some(subject_id),
            path_hint: Some(&path_hint),
        },
    )
    .map_err(|error| crate::globalworkspace::WorkspaceError::Memory(error.to_string()))?;
    records.push(source_draft);
    source_blobs.push(blob_draft);

    let end_offset_bytes = crate::globalworkspace::usize_to_u64(provenance_bytes.len())?
        .checked_sub(1)
        .ok_or_else(|| {
            crate::globalworkspace::WorkspaceError::InvalidInput(
                "provenance document must be non-empty".to_owned(),
            )
        })?;
    let span = mneme_core::SourceSpan::new(0, end_offset_bytes).map_err(|message| {
        crate::globalworkspace::WorkspaceError::InvalidInput(message.to_owned())
    })?;

    let evidence_draft = mneme_memory::build_evidence(
        evidence_id,
        evidence_rev,
        &scope,
        mneme_memory::EvidenceOptions {
            assertion: proposal_id,
            source: source_id,
            source_revision: source_rev,
            span: Some(span),
            anchor: Some("provisional-consolidation"),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::ModelExtraction,
            ancestry: &ancestry,
        },
    );
    records.push(evidence_draft);

    let evidence_ref = mneme_core::Reference::local(evidence_id, mneme_core::RecordKind::Evidence);
    let model_tag = format!("fast-loop:{}", request.input.session_id.trim());
    let prompt_tag = format!(
        "source_digest={},surprise_score={:.6}",
        request.input.source_digest.trim(),
        request.input.surprise_score
    );
    // `build_proposed_assertion` always sets `lifecycle = proposed`; automatic promotion
    // is structurally impossible on this path (#71).
    let assertion_draft = mneme_memory::build_proposed_assertion(
        proposal_id,
        proposal_rev,
        &scope,
        mneme_memory::ProposedAssertionOptions {
            subject: subject_id,
            predicate: &predicate,
            value: mneme_core::Value::string(request.input.claim_text.trim()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::ModelExtraction,
            asserted_by: request.actor.trim(),
            valid_time,
            evidence: &[evidence_ref],
            extraction: Some((&model_tag, &prompt_tag)),
            superseded_by: None,
        },
    );
    records.push(assertion_draft);

    let idempotency_key = request
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("gw-propose-{}", &provenance_hex[..24]));

    let prior_sequence = snapshot.sequence;
    let mut memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    let outcome = memory
        .commit(mneme_memory::Batch {
            actor: request.actor.trim().to_owned(),
            scope: scope.clone(),
            idempotency_key,
            records,
            source_blobs,
            publications: Vec::new(),
        })
        .map_err(|error| crate::globalworkspace::WorkspaceError::Memory(error.to_string()))?;
    let is_replayed = outcome.sequence <= prior_sequence;

    Ok(ProvisionalConsolidationReceipt {
        schema: crate::globalworkspace::PROVISIONAL_PROPOSAL_RECEIPT_SCHEMA.to_owned(),
        status: "provisional".to_owned(),
        lifecycle: mneme_core::Lifecycle::Proposed.symbol().to_owned(),
        promoted: false,
        proposal_id: proposal_id.to_hex(),
        revision_id: proposal_rev.to_hex(),
        subject_id: subject_id.to_hex(),
        predicate,
        source_id: source_id.to_hex(),
        source_revision_id: source_rev.to_hex(),
        evidence_id: evidence_id.to_hex(),
        scope: scope.to_string(),
        session_id: request.input.session_id.trim().to_owned(),
        source_digest: request.input.source_digest.trim().to_owned(),
        surprise_score: request.input.surprise_score,
        evidence_refs: request.input.evidence_refs.clone(),
        workspace_revision: outcome.revision.to_hex(),
        replayed: is_replayed,
    })
}

/// Explicitly validate, promote, or reject a provisional consolidation proposal.
pub fn review_consolidation(
    workspace: &mut mneme_store::Workspace,
    request: &ReviewConsolidationRequest,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    validate_review_request(request)?;

    let view = {
        let memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
        memory
            .view()
            .map_err(|error| crate::globalworkspace::WorkspaceError::Memory(error.to_string()))?
    };

    let assertion = view
        .assertion(request.proposal_id)
        .map_err(|error| crate::globalworkspace::WorkspaceError::NotFound(error.to_string()))?;
    let base_revision = view.revision();

    let report = evaluate_proposal(&view, &assertion, request.at)?;

    match request.action {
        ReviewAction::Validate => Ok(build_validation_receipt(
            &assertion,
            report,
            base_revision,
            request.action.name(),
        )),
        ReviewAction::Promote => {
            if !report.promotable {
                return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
                    format!(
                        "proposal {} cannot be promoted: {}",
                        assertion.record.record_id.to_hex(),
                        report.issues.join("; ")
                    ),
                ));
            }
            commit_review_transition(
                workspace,
                ReviewTransition {
                    assertion: &assertion,
                    base_revision,
                    request,
                    decision_kind: mneme_memory::DecisionKind::Acceptance,
                    next_lifecycle: mneme_core::Lifecycle::Accepted,
                    outcome_word: "accepted",
                    report,
                },
            )
        }
        ReviewAction::Reject => {
            if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
                return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
                    format!(
                        "proposal {} is in lifecycle '{}' and cannot be rejected as provisional; use `mneme memory retain retract` for accepted beliefs",
                        assertion.record.record_id.to_hex(),
                        assertion.lifecycle.symbol()
                    ),
                ));
            }
            commit_review_transition(
                workspace,
                ReviewTransition {
                    assertion: &assertion,
                    base_revision,
                    request,
                    decision_kind: mneme_memory::DecisionKind::Retraction,
                    next_lifecycle: mneme_core::Lifecycle::Retracted,
                    outcome_word: "retracted",
                    report,
                },
            )
        }
    }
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
    let mut issues = Vec::new();

    if assertion.lifecycle != mneme_core::Lifecycle::Proposed {
        issues.push(format!(
            "assertion lifecycle is '{}', expected 'proposed'",
            assertion.lifecycle.symbol()
        ));
    }

    if view.suppression_for(&assertion.record).is_some()
        || view.is_withdrawn(assertion.record.record_id)
    {
        issues.push("assertion has an active retention suppression".to_owned());
    }

    let (source_refs, withdrawn_sources) =
        crate::globalworkspace::collect_eligible_source_refs(view, assertion);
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

    // Verify at least one eligible source currently has retained bytes.
    let has_retained_source = source_refs
        .iter()
        .any(|source_ref| source_ref.availability == "retained");
    if !source_refs.is_empty() && !has_retained_source {
        issues.push("no retained backing source remains available".to_owned());
    }

    // Check conflicts against currently active beliefs in the same scope at `at`.
    let belief_view = mneme_memory::BeliefView {
        scope: assertion.record.scope.clone(),
        at,
        include_hypothetical: false,
        include_disputed: true,
    };
    let active_beliefs = view
        .current_beliefs(&belief_view)
        .map_err(|error| crate::globalworkspace::WorkspaceError::Memory(error.to_string()))?;

    let mut conflicting_claim_ids = Vec::with_capacity(active_beliefs.len());
    for existing in active_beliefs {
        if existing.record.record_id == assertion.record.record_id {
            continue;
        }
        if existing.subject != assertion.subject || existing.predicate != assertion.predicate {
            continue;
        }
        let has_conflict = match (existing.stance, assertion.stance) {
            (mneme_memory::Stance::Affirm, mneme_memory::Stance::Deny)
            | (mneme_memory::Stance::Deny, mneme_memory::Stance::Affirm) => true,
            (mneme_memory::Stance::Affirm, mneme_memory::Stance::Affirm) => {
                existing.value != assertion.value
            }
            _ => false,
        };
        if has_conflict {
            conflicting_claim_ids.push(existing.record.record_id.to_hex());
        }
    }
    conflicting_claim_ids.sort();
    conflicting_claim_ids.dedup();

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

struct ReviewTransition<'a> {
    assertion: &'a mneme_memory::AssertionView,
    base_revision: mneme_core::WorkspaceRevisionId,
    request: &'a ReviewConsolidationRequest,
    decision_kind: mneme_memory::DecisionKind,
    next_lifecycle: mneme_core::Lifecycle,
    outcome_word: &'a str,
    report: ValidationReport,
}

struct ReviewCommitPlan {
    decision_id: mneme_core::RecordId,
    idempotency_key: String,
    records: Vec<mneme_store::RecordDraft>,
}

fn plan_review_commit(transition: &ReviewTransition<'_>) -> ReviewCommitPlan {
    let assertion = transition.assertion;
    let request = transition.request;
    let transition_tag = format!(
        "mneme-gw-review-v1:{}:{}:{}:{}:{}",
        assertion.record.record_id.to_hex(),
        assertion.record.revision_id.to_hex(),
        transition.base_revision.to_hex(),
        request.action.name(),
        request.actor.trim()
    );
    let decision_id =
        crate::globalworkspace::deterministic_record_id(&format!("{transition_tag}:decision"));
    let decision_rev = crate::globalworkspace::deterministic_revision_id(&format!(
        "{transition_tag}:decision-rev"
    ));
    let next_assertion_rev = crate::globalworkspace::deterministic_revision_id(&format!(
        "{transition_tag}:assertion-rev"
    ));

    let evidence_refs: Vec<mneme_core::Reference> = assertion
        .evidence
        .iter()
        .map(|ev_id| mneme_core::Reference::local(*ev_id, mneme_core::RecordKind::Evidence))
        .collect();

    let decision_draft = mneme_memory::build_decision(
        decision_id,
        decision_rev,
        &assertion.record.scope,
        mneme_memory::DecisionOptions {
            kind: transition.decision_kind.clone(),
            target: assertion.record.record_id,
            actor: request.actor.trim(),
            policy: request.policy.trim(),
            input_revision: transition.base_revision,
            outcome: transition.outcome_word,
            rationale: request.rationale.trim(),
            evidence: &evidence_refs,
            related: &[],
        },
    );
    let decision_ref = mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision);
    let assertion_revision_draft = mneme_memory::build_assertion_revision(
        &assertion.record,
        next_assertion_rev,
        transition.next_lifecycle,
        decision_ref,
        None,
    );

    let idempotency_key = request
        .idempotency_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("gw-review-{}", hex_sha256(transition_tag.as_bytes())));

    ReviewCommitPlan {
        decision_id,
        idempotency_key,
        records: vec![decision_draft, assertion_revision_draft],
    }
}

fn commit_review_transition(
    workspace: &mut mneme_store::Workspace,
    transition: ReviewTransition<'_>,
) -> Result<ConsolidationReviewReceipt, crate::globalworkspace::WorkspaceError> {
    let plan = plan_review_commit(&transition);
    let prior_sequence = workspace
        .snapshot()
        .map_err(|error| crate::globalworkspace::WorkspaceError::Store(error.to_string()))?
        .sequence;
    let mut memory = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator);
    let commit_outcome = memory
        .commit_at_base(
            mneme_memory::Batch {
                actor: transition.request.actor.trim().to_owned(),
                scope: transition.assertion.record.scope.clone(),
                idempotency_key: plan.idempotency_key,
                records: plan.records,
                source_blobs: Vec::new(),
                publications: Vec::new(),
            },
            transition.base_revision,
        )
        .map_err(|error| crate::globalworkspace::WorkspaceError::Memory(error.to_string()))?;
    let is_replayed = commit_outcome.sequence <= prior_sequence;

    Ok(ConsolidationReviewReceipt {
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
        decision_id: Some(plan.decision_id.to_hex()),
        workspace_revision: commit_outcome.revision.to_hex(),
        mutated: true,
        replayed: is_replayed,
    })
}

fn validate_proposal_input(
    input: &ProvisionalConsolidationInput,
    actor: &str,
) -> Result<(), crate::globalworkspace::WorkspaceError> {
    if actor.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "actor must be non-empty".to_owned(),
        ));
    }
    if input.source_digest.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "source_digest must be non-empty".to_owned(),
        ));
    }
    if input.session_id.trim().is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "session_id must be non-empty".to_owned(),
        ));
    }
    if !input.surprise_score.is_finite() || input.surprise_score < 0.0 {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "surprise_score must be a finite non-negative number".to_owned(),
        ));
    }
    let claim_trimmed = input.claim_text.trim();
    if claim_trimmed.is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "claim_text must be non-empty".to_owned(),
        ));
    }
    if crate::globalworkspace::usize_to_u64(claim_trimmed.len())?
        > crate::globalworkspace::MAX_CLAIM_TEXT_BYTES
    {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            format!(
                "claim_text exceeds maximum length of {} bytes",
                crate::globalworkspace::MAX_CLAIM_TEXT_BYTES
            ),
        ));
    }
    if input.evidence_refs.is_empty() {
        return Err(crate::globalworkspace::WorkspaceError::InvalidInput(
            "evidence_refs must contain at least one provenance reference".to_owned(),
        ));
    }
    if input
        .evidence_refs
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
    let start = match input.valid_from.as_deref() {
        Some(text) => mneme_core::Timestamp::parse(text).map_err(|message| {
            crate::globalworkspace::WorkspaceError::InvalidInput(format!("valid_from: {message}"))
        })?,
        None => default_at,
    };
    match input.valid_until.as_deref() {
        Some(text) => {
            let end = mneme_core::Timestamp::parse(text).map_err(|message| {
                crate::globalworkspace::WorkspaceError::InvalidInput(format!(
                    "valid_until: {message}"
                ))
            })?;
            mneme_core::ValidTime::between(start, end).map_err(|message| {
                crate::globalworkspace::WorkspaceError::InvalidInput(message.to_owned())
            })
        }
        None => Ok(mneme_core::ValidTime::since(start)),
    }
}

fn resolve_subject(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    input: &ProvisionalConsolidationInput,
) -> Result<(mneme_core::RecordId, String, bool), crate::globalworkspace::WorkspaceError> {
    let raw_subject = input
        .subject
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("session:{}", input.session_id.trim()));

    if let Ok(explicit_id) = mneme_core::RecordId::from_hex(&raw_subject)
        && let Some(existing) = snapshot.records.iter().find(|record| {
            record.record_id == explicit_id
                && record.scope == *scope
                && record.kind == mneme_core::RecordKind::Entity
        })
    {
        let label = existing
            .payload
            .get("label")
            .and_then(mneme_core::Value::as_string)
            .unwrap_or(&raw_subject)
            .to_owned();
        return Ok((explicit_id, label, false));
    }

    let derived_id = crate::globalworkspace::deterministic_record_id(&format!(
        "mneme-gw-entity-v1:{scope}:{raw_subject}"
    ));
    let is_already_present = snapshot.records.iter().any(|record| {
        record.record_id == derived_id
            && record.scope == *scope
            && record.kind == mneme_core::RecordKind::Entity
    });
    Ok((derived_id, raw_subject, !is_already_present))
}

fn build_subject_entity_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    scope: &mneme_core::ScopeId,
    label: &str,
) -> mneme_store::RecordDraft {
    let props = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("subject-key"),
        mneme_core::Value::string(label),
    )]);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("workspace-subject"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id,
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn collect_in_scope_ancestry(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    input: &ProvisionalConsolidationInput,
) -> Result<Vec<mneme_core::Reference>, crate::globalworkspace::WorkspaceError> {
    let snapshot = view.snapshot();
    let mut ancestry = Vec::with_capacity(input.evidence_refs.len());
    for reference_text in &input.evidence_refs {
        let Ok(candidate_id) = mneme_core::RecordId::from_hex(reference_text.trim()) else {
            continue;
        };
        let Some(record) = snapshot
            .records
            .iter()
            .find(|record| record.record_id == candidate_id && record.scope == *scope)
        else {
            continue;
        };
        if view.is_withdrawn(candidate_id) || view.suppression_for(record).is_some() {
            return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
                format!(
                    "evidence_ref {} references a withdrawn or forgotten record",
                    candidate_id.to_hex()
                ),
            ));
        }
        match record.kind {
            mneme_core::RecordKind::SourceRevision => {
                let source = mneme_memory::SourceView::parse(record.clone()).map_err(|error| {
                    crate::globalworkspace::WorkspaceError::Memory(error.to_string())
                })?;
                if source.availability == mneme_memory::SourceAvailability::Erased
                    || view
                        .source_roots(mneme_core::SourcePin::new(
                            source.record.record_id,
                            source.record.revision_id,
                        ))
                        .is_err()
                {
                    return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
                        format!(
                            "evidence_ref {} references an erased or unavailable source",
                            candidate_id.to_hex()
                        ),
                    ));
                }
                ancestry.push(mneme_core::Reference::local(record.record_id, record.kind));
            }
            mneme_core::RecordKind::Assertion => {
                let ancestor =
                    mneme_memory::AssertionView::parse(record.clone()).map_err(|error| {
                        crate::globalworkspace::WorkspaceError::Memory(error.to_string())
                    })?;
                if matches!(
                    ancestor.lifecycle,
                    mneme_core::Lifecycle::Retracted | mneme_core::Lifecycle::Superseded
                ) || ancestor.superseded_by.is_some()
                {
                    return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
                        format!(
                            "evidence_ref {} references a {} assertion",
                            candidate_id.to_hex(),
                            ancestor.lifecycle.symbol()
                        ),
                    ));
                }
                let (eligible_refs, _) =
                    crate::globalworkspace::collect_eligible_source_refs(view, &ancestor);
                if !ancestor.evidence.is_empty() && eligible_refs.is_empty() {
                    return Err(crate::globalworkspace::WorkspaceError::PolicyRefused(
                        format!(
                            "evidence_ref {} references an assertion with withdrawn or ineligible support",
                            candidate_id.to_hex()
                        ),
                    ));
                }
                ancestry.push(mneme_core::Reference::local(record.record_id, record.kind));
            }
            mneme_core::RecordKind::Episode => {
                ancestry.push(mneme_core::Reference::local(record.record_id, record.kind));
            }
            _ => {}
        }
    }
    Ok(ancestry)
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
    let mut out = String::with_capacity(digest.len() * 2);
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
