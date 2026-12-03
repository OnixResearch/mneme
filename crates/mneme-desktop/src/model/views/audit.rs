//! Read-only claim, evidence, and checkpoint inspection.

/// One evidence item with its support relation, origin, and exact source state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaimEvidence {
    pub evidence: mneme_core::RecordId,
    pub relation: String,
    pub origin: String,
    pub explanation: mneme_memory::EvidenceExplanation,
}

/// A claim/evidence inspection result. Forgotten or missing targets are
/// represented explicitly without fabricating claim or source content.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ClaimInspector {
    Available {
        metadata: super::ViewMetadata,
        explanation: Box<mneme_memory::Explanation>,
        evidence: Vec<ClaimEvidence>,
        /// Deduplicated source-revision roots across all inspected evidence.
        ancestry_roots: Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
    },
    Unavailable {
        metadata: super::ViewMetadata,
        target: mneme_core::RecordId,
        reason: String,
    },
}

impl ClaimInspector {
    pub fn metadata(&self) -> &super::ViewMetadata {
        match self {
            ClaimInspector::Available { metadata, .. }
            | ClaimInspector::Unavailable { metadata, .. } => metadata,
        }
    }

    pub fn claim(&self) -> Option<mneme_core::RecordId> {
        match self {
            ClaimInspector::Available { explanation, .. } => {
                Some(explanation.assertion.record.record_id)
            }
            ClaimInspector::Unavailable { .. } => None,
        }
    }
}

/// A discoverable checkpoint record in the authorized scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointSummary {
    pub checkpoint: mneme_core::RecordId,
    pub goal: String,
    pub state: String,
}

/// One checkpoint episode, categorized for a read-only resume context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointEpisode {
    pub record: mneme_core::RecordId,
    pub episode_type: String,
    pub actor: String,
    pub occurred: mneme_core::ValidTime,
    pub recorded: mneme_core::RecordedTime,
    pub summary: String,
    pub source: Option<mneme_core::RecordId>,
    pub related: Vec<mneme_core::RecordId>,
    pub verified: bool,
}

/// Read-only checkpoint context. It records what was planned, attempted,
/// observed, and verified; it never executes or resumes an external action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointInspection {
    pub metadata: super::ViewMetadata,
    pub checkpoint: mneme_core::RecordId,
    pub goal: String,
    pub state: String,
    pub note: Option<String>,
    pub checkpoint_revision: mneme_core::WorkspaceRevisionId,
    pub current_revision: mneme_core::WorkspaceRevisionId,
    pub revision_changed: bool,
    pub planned: Vec<CheckpointEpisode>,
    pub attempts: Vec<CheckpointEpisode>,
    pub observations: Vec<CheckpointEpisode>,
    pub outcomes: Vec<CheckpointEpisode>,
    pub other: Vec<CheckpointEpisode>,
    pub verified_outcomes: Vec<mneme_core::RecordId>,
    pub unresolved_attempts: Vec<mneme_core::RecordId>,
}

pub(crate) struct CheckpointEpisodeGroups {
    pub(crate) planned: Vec<CheckpointEpisode>,
    pub(crate) attempts: Vec<CheckpointEpisode>,
    pub(crate) observations: Vec<CheckpointEpisode>,
    pub(crate) outcomes: Vec<CheckpointEpisode>,
    pub(crate) other: Vec<CheckpointEpisode>,
    pub(crate) unresolved_attempts: Vec<mneme_core::RecordId>,
}

impl CheckpointInspection {
    /// Resume is deliberately read-only. This flag names the uncertainty for
    /// the UI; it is not an instruction to execute the next step.
    pub fn has_unresolved_attempts(&self) -> bool {
        !self.unresolved_attempts.is_empty()
    }
}

pub(crate) fn checkpoint_goal(record: &mneme_core::RecordEnvelope) -> String {
    record
        .payload
        .get("goal")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<unnamed task>")
        .to_owned()
}

pub(crate) fn checkpoint_state(record: &mneme_core::RecordEnvelope) -> String {
    record
        .payload
        .get("state")
        .and_then(mneme_core::Value::as_symbol)
        .map_or("unknown", |symbol| symbol.as_str())
        .to_owned()
}

pub(crate) fn checkpoint_note(record: &mneme_core::RecordEnvelope) -> Option<String> {
    record
        .payload
        .get("note")
        .and_then(mneme_core::Value::as_string)
        .map(str::to_owned)
}

pub(crate) fn checkpoint_episode_groups(
    view: &mneme_memory::View,
    episode_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    verified_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    scope: &mneme_core::ScopeId,
) -> Result<CheckpointEpisodeGroups, super::super::UiError> {
    let mut groups = new_episode_groups(episode_ids.len());
    for episode_id in episode_ids {
        let is_verified = verified_ids.contains(&episode_id);
        let (episode_type, entry) = checkpoint_episode_entry(view, episode_id, scope, is_verified)?;
        group_episode(&mut groups, episode_type, entry);
    }
    groups.unresolved_attempts.sort_by_key(|id| id.to_hex());
    Ok(groups)
}

fn new_episode_groups(episode_count: usize) -> CheckpointEpisodeGroups {
    CheckpointEpisodeGroups {
        planned: Vec::with_capacity(episode_count),
        attempts: Vec::with_capacity(episode_count),
        observations: Vec::with_capacity(episode_count),
        outcomes: Vec::with_capacity(episode_count),
        other: Vec::with_capacity(episode_count),
        unresolved_attempts: Vec::with_capacity(episode_count),
    }
}

fn group_episode(
    groups: &mut CheckpointEpisodeGroups,
    episode_type: mneme_memory::EpisodeType,
    entry: CheckpointEpisode,
) {
    match episode_type {
        mneme_memory::EpisodeType::Intent => groups.planned.push(entry),
        mneme_memory::EpisodeType::Attempt => {
            if !entry.verified {
                groups.unresolved_attempts.push(entry.record);
            }
            groups.attempts.push(entry);
        }
        mneme_memory::EpisodeType::Observation => groups.observations.push(entry),
        mneme_memory::EpisodeType::Outcome => groups.outcomes.push(entry),
        mneme_memory::EpisodeType::Statement | mneme_memory::EpisodeType::Other(_) => {
            groups.other.push(entry)
        }
    }
}

fn checkpoint_episode_entry(
    view: &mneme_memory::View,
    episode_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    verified: bool,
) -> Result<(mneme_memory::EpisodeType, CheckpointEpisode), super::super::UiError> {
    let episode = view.episode(episode_id)?;
    check_episode_scope(view, &episode, scope)?;
    let episode_type = episode.episode_type;
    let entry = CheckpointEpisode {
        record: episode_id,
        episode_type: episode_type.name().to_owned(),
        actor: episode.actor,
        occurred: episode.occurred,
        recorded: episode.record.recorded,
        summary: episode.summary,
        source: episode.source,
        related: episode.related.into_iter().collect(),
        verified,
    };
    Ok((episode_type, entry))
}

fn check_episode_scope(
    view: &mneme_memory::View,
    episode: &mneme_memory::EpisodeView,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::super::UiError> {
    require_scope(&episode.record, scope)?;
    if let Some(source) = episode.source {
        require_reference_scope(view, source, scope)?;
    }
    for related in &episode.related {
        require_reference_scope(view, *related, scope)?;
    }
    Ok(())
}

fn require_scope(
    record: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::super::UiError> {
    if record.scope == *scope {
        Ok(())
    } else {
        Err(super::super::UiError::Denied)
    }
}

fn require_reference_scope(
    view: &mneme_memory::View,
    id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::super::UiError> {
    if let Ok(record) = view.record(id) {
        require_scope(record, scope)?;
    }
    Ok(())
}

type ClaimEvidenceDetails = std::collections::BTreeMap<mneme_core::RecordId, (String, String)>;

pub(crate) fn validate_current_proposal(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    explanation: &mneme_memory::Explanation,
) -> Result<mneme_memory::AssertionView, super::super::UiError> {
    let current = view.assertion(claim)?;
    if current.record.scope != *scope {
        return Err(super::super::UiError::Denied);
    }
    if current.lifecycle != mneme_core::Lifecycle::Proposed {
        return Err(super::super::UiError::Conflict(
            "proposal is no longer proposed; reopen the current claim".to_owned(),
        ));
    }
    if current.record.revision_id != explanation.assertion.record.revision_id {
        return Err(super::super::UiError::Conflict(
            "proposal revision changed; reopen the proposal".to_owned(),
        ));
    }
    Ok(current)
}

pub(crate) struct ProposalDecisionOptions<'a> {
    pub(crate) metadata: &'a super::ViewMetadata,
    pub(crate) accept: bool,
    pub(crate) rationale: &'a str,
    pub(crate) actor: &'a str,
    pub(crate) scope: &'a mneme_core::ScopeId,
    pub(crate) claim: mneme_core::RecordId,
    pub(crate) current: &'a mneme_core::RecordEnvelope,
}

pub(crate) fn proposal_decision_batch(
    options: ProposalDecisionOptions<'_>,
) -> Result<mneme_memory::Batch, super::super::UiError> {
    let choice = decision_effect(options.accept);
    let action = choice.action;
    let seed = decision_seed(&options, action);
    let records = decision_records(&options, choice, &seed)?;
    Ok(mneme_memory::Batch {
        actor: options.actor.to_owned(),
        scope: options.scope.clone(),
        idempotency_key: format!(
            "ui-proposal-{action}-{}-{}",
            options.claim, options.metadata.revision
        ),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })
}

struct DecisionEffect {
    action: &'static str,
    kind: mneme_memory::DecisionKind,
    lifecycle: mneme_core::Lifecycle,
    outcome: &'static str,
    default_rationale: &'static str,
}

fn decision_effect(accept: bool) -> DecisionEffect {
    if accept {
        DecisionEffect {
            action: "accept",
            kind: mneme_memory::DecisionKind::Acceptance,
            lifecycle: mneme_core::Lifecycle::Accepted,
            outcome: "accepted",
            default_rationale: "accepted from the desktop proposal view",
        }
    } else {
        DecisionEffect {
            action: "reject",
            kind: mneme_memory::DecisionKind::Retraction,
            lifecycle: mneme_core::Lifecycle::Retracted,
            outcome: "retracted",
            default_rationale: "rejected from the desktop proposal view",
        }
    }
}

fn decision_seed(options: &ProposalDecisionOptions<'_>, action: &str) -> String {
    format!(
        "{action}:{}:{}:{}",
        options.claim, options.metadata.revision, options.actor
    )
}

fn decision_records(
    options: &ProposalDecisionOptions<'_>,
    choice: DecisionEffect,
    seed: &str,
) -> Result<Vec<mneme_store::RecordDraft>, super::super::UiError> {
    let decision_id = super::super::derived_record_id(&format!("proposal-decision:{seed}"))?;
    let decision_revision =
        super::super::derived_revision_id(&format!("proposal-decision-rev:{seed}"))?;
    let revised_revision =
        super::super::derived_revision_id(&format!("proposal-revised-rev:{seed}"))?;
    let lifecycle = choice.lifecycle;
    let decision = mneme_memory::build_decision(
        decision_id,
        decision_revision,
        options.scope,
        decision_options(options, choice),
    );
    let revised = revised_assertion(options.current, revised_revision, decision_id, lifecycle);
    Ok(vec![decision, revised])
}

fn revised_assertion(
    current: &mneme_core::RecordEnvelope,
    revision: mneme_core::RevisionId,
    decision: mneme_core::RecordId,
    lifecycle: mneme_core::Lifecycle,
) -> mneme_store::RecordDraft {
    mneme_memory::build_assertion_revision(
        current,
        revision,
        lifecycle,
        mneme_core::Reference::local(decision, mneme_core::RecordKind::Decision),
        None,
    )
}

fn decision_options<'a>(
    options: &ProposalDecisionOptions<'a>,
    choice: DecisionEffect,
) -> mneme_memory::DecisionOptions<'a> {
    let rationale = options.rationale.trim();
    mneme_memory::DecisionOptions {
        kind: choice.kind,
        target: options.claim,
        actor: options.actor,
        policy: "desktop-ui/v1",
        input_revision: options.metadata.revision,
        outcome: choice.outcome,
        rationale: if rationale.is_empty() {
            choice.default_rationale
        } else {
            rationale
        },
        evidence: &[],
        related: &[],
    }
}

pub(crate) fn inspect_claim_view(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    metadata: super::ViewMetadata,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<ClaimInspector, super::super::UiError> {
    let disclosure = Disclosure {
        metadata: &metadata,
        scope,
        suppressions,
    };
    let assertion = match disclosure.resolve(claim, view.assertion(claim))? {
        Ok(assertion) => assertion,
        Err(unavailable) => return Ok(unavailable),
    };
    require_scope(&assertion.record, scope)?;
    let details = match claim_evidence_details(view, &assertion, &disclosure)? {
        Ok(details) => details,
        Err(unavailable) => return Ok(unavailable),
    };
    available_claim(view, claim, scope, metadata, &details)
}

fn available_claim(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    metadata: super::ViewMetadata,
    details: &ClaimEvidenceDetails,
) -> Result<ClaimInspector, super::super::UiError> {
    let explanation = view.explain(
        claim,
        mneme_memory::Policy {
            max_explanation_nodes: super::limits::INSPECTOR_MAX_NODES,
            max_excerpt_bytes: super::limits::INSPECTOR_MAX_EXCERPT_BYTES,
        },
    )?;
    validate_claim_explanation(view, &explanation, scope)?;
    let (evidence, ancestry_roots) = claim_explanation_evidence(&explanation, details);
    Ok(ClaimInspector::Available {
        metadata,
        explanation: Box::new(explanation),
        evidence,
        ancestry_roots,
    })
}

type Disclosed<T> = Result<Result<T, ClaimInspector>, super::super::UiError>;

struct Disclosure<'a> {
    metadata: &'a super::ViewMetadata,
    scope: &'a mneme_core::ScopeId,
    suppressions: &'a [mneme_store::RetentionSuppression],
}

impl Disclosure<'_> {
    fn resolve<T>(
        &self,
        target: mneme_core::RecordId,
        read: Result<T, mneme_memory::EvidenceError>,
    ) -> Disclosed<T> {
        match read {
            Ok(record) => Ok(Ok(record)),
            Err(error) => match suppression_reason(self.suppressions, target) {
                Some(reason) => Ok(Err(ClaimInspector::Unavailable {
                    metadata: self.metadata.clone(),
                    target,
                    reason,
                })),
                None => Err(error.into()),
            },
        }
    }
}

fn claim_evidence_details(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    disclosure: &Disclosure<'_>,
) -> Disclosed<ClaimEvidenceDetails> {
    let mut details = ClaimEvidenceDetails::new();
    let max_details = assertion.evidence.len();
    for evidence_id in &assertion.evidence {
        if details.len() >= max_details {
            break;
        }
        match evidence_detail(view, *evidence_id, disclosure)? {
            Ok(detail) => {
                details.insert(*evidence_id, detail);
            }
            Err(unavailable) => return Ok(Err(unavailable)),
        }
    }
    Ok(Ok(details))
}

fn evidence_detail(
    view: &mneme_memory::View,
    id: mneme_core::RecordId,
    disclosure: &Disclosure<'_>,
) -> Disclosed<(String, String)> {
    let evidence = match disclosure.resolve(id, view.evidence(id))? {
        Ok(evidence) => evidence,
        Err(unavailable) => return Ok(Err(unavailable)),
    };
    require_scope(&evidence.record, disclosure.scope)?;
    let source = match disclosure.resolve(evidence.source, view.evidence_source(&evidence))? {
        Ok(source) => source,
        Err(unavailable) => return Ok(Err(unavailable)),
    };
    require_scope(&source.record, disclosure.scope)?;
    Ok(Ok(evidence_labels(evidence)))
}

fn evidence_labels(evidence: mneme_memory::EvidenceView) -> (String, String) {
    let relation = match evidence.relation {
        mneme_memory::SupportRelation::Supports => "supports",
        mneme_memory::SupportRelation::Challenges => "challenges",
    };
    (relation.to_owned(), evidence.origin.symbol().to_owned())
}

fn validate_claim_explanation(
    view: &mneme_memory::View,
    explanation: &mneme_memory::Explanation,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::super::UiError> {
    for decision in &explanation.decisions {
        require_scope(&decision.record, scope)?;
    }
    for derivation in &explanation.derivations {
        require_scope(&view.derivation(derivation.derivation)?.record, scope)?;
    }
    for (source, _) in &explanation.corroboration.roots {
        require_reference_scope(view, *source, scope)?;
    }
    Ok(())
}

fn claim_explanation_evidence(
    explanation: &mneme_memory::Explanation,
    details: &ClaimEvidenceDetails,
) -> (
    Vec<ClaimEvidence>,
    Vec<(mneme_core::RecordId, mneme_core::RevisionId)>,
) {
    let evidence = explanation
        .evidence
        .iter()
        .map(|item| {
            let (relation, origin) = details
                .get(&item.evidence)
                .cloned()
                .unwrap_or_else(|| ("unknown".to_owned(), "unknown".to_owned()));
            ClaimEvidence {
                evidence: item.evidence,
                relation,
                origin,
                explanation: item.clone(),
            }
        })
        .collect();
    let ancestry_roots = explanation
        .evidence
        .iter()
        .flat_map(|item| item.ancestry_roots.iter().copied())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    (evidence, ancestry_roots)
}

pub(crate) fn suppression_reason(
    suppressions: &[mneme_store::RetentionSuppression],
    target: mneme_core::RecordId,
) -> Option<String> {
    suppressions
        .iter()
        .find(|suppression| suppression.target == target)
        .map(|suppression| match suppression.mode {
            mneme_store::SuppressionMode::Forgotten => {
                "target was explicitly forgotten by retention policy".to_owned()
            }
            mneme_store::SuppressionMode::Withdrawn => {
                "target was withdrawn from support by retention policy".to_owned()
            }
        })
}
