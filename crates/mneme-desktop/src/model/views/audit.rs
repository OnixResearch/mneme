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
    let capacity = episode_ids.len();
    let mut groups = CheckpointEpisodeGroups {
        planned: Vec::with_capacity(capacity),
        attempts: Vec::with_capacity(capacity),
        observations: Vec::with_capacity(capacity),
        outcomes: Vec::with_capacity(capacity),
        other: Vec::with_capacity(capacity),
        unresolved_attempts: Vec::with_capacity(capacity),
    };
    for episode_id in episode_ids {
        let is_verified = verified_ids.contains(&episode_id);
        let (episode_type, entry) = checkpoint_episode_entry(view, episode_id, scope, is_verified)?;
        match episode_type {
            mneme_memory::EpisodeType::Intent => groups.planned.push(entry),
            mneme_memory::EpisodeType::Attempt => {
                if !is_verified {
                    groups.unresolved_attempts.push(episode_id);
                }
                groups.attempts.push(entry);
            }
            mneme_memory::EpisodeType::Observation => groups.observations.push(entry),
            mneme_memory::EpisodeType::Outcome => groups.outcomes.push(entry),
            _ => groups.other.push(entry),
        }
    }
    groups.unresolved_attempts.sort_by_key(|id| id.to_hex());
    Ok(groups)
}

fn checkpoint_episode_entry(
    view: &mneme_memory::View,
    episode_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    verified: bool,
) -> Result<(mneme_memory::EpisodeType, CheckpointEpisode), super::super::UiError> {
    let episode = view.episode(episode_id)?;
    if episode.record.scope != *scope {
        return Err(super::super::UiError::Denied);
    }
    if let Some(source) = episode.source
        && let Ok(source_record) = view.record(source)
        && source_record.scope != *scope
    {
        return Err(super::super::UiError::Denied);
    }
    for related in &episode.related {
        if let Ok(related_record) = view.record(*related)
            && related_record.scope != *scope
        {
            return Err(super::super::UiError::Denied);
        }
    }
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
    let ProposalDecisionOptions {
        metadata,
        accept,
        rationale,
        actor,
        scope,
        claim,
        current,
    } = options;
    let action = if accept { "accept" } else { "reject" };
    let rationale = if rationale.trim().is_empty() {
        if accept {
            "accepted from the desktop proposal view"
        } else {
            "rejected from the desktop proposal view"
        }
    } else {
        rationale.trim()
    };
    let seed = format!("{action}:{claim}:{}:{actor}", metadata.revision);
    let decision_id = super::super::derived_record_id(&format!("proposal-decision:{seed}"))?;
    let decision_revision =
        super::super::derived_revision_id(&format!("proposal-decision-rev:{seed}"))?;
    let revised_revision =
        super::super::derived_revision_id(&format!("proposal-revised-rev:{seed}"))?;
    let (decision_kind, lifecycle, outcome) = if accept {
        (
            mneme_memory::DecisionKind::Acceptance,
            mneme_core::Lifecycle::Accepted,
            "accepted",
        )
    } else {
        (
            mneme_memory::DecisionKind::Retraction,
            mneme_core::Lifecycle::Retracted,
            "retracted",
        )
    };
    let decision = mneme_memory::build_decision(
        decision_id,
        decision_revision,
        scope,
        mneme_memory::DecisionOptions {
            kind: decision_kind,
            target: claim,
            actor,
            policy: "desktop-ui/v1",
            input_revision: metadata.revision,
            outcome,
            rationale,
            evidence: &[],
            related: &[],
        },
    );
    let revised = mneme_memory::build_assertion_revision(
        current,
        revised_revision,
        lifecycle,
        mneme_core::Reference::local(decision_id, mneme_core::RecordKind::Decision),
        None,
    );
    Ok(mneme_memory::Batch {
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key: format!("ui-proposal-{action}-{claim}-{}", metadata.revision),
        records: vec![decision, revised],
        source_blobs: Vec::new(),
        publications: Vec::new(),
    })
}

pub(crate) fn inspect_claim_view(
    view: &mneme_memory::View,
    claim: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    metadata: super::ViewMetadata,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<ClaimInspector, super::super::UiError> {
    let assertion = match view.assertion(claim) {
        Ok(assertion) => assertion,
        Err(error) => {
            if let Some(reason) = suppression_reason(suppressions, claim) {
                return Ok(ClaimInspector::Unavailable {
                    metadata,
                    target: claim,
                    reason,
                });
            }
            return Err(error.into());
        }
    };
    if assertion.record.scope != *scope {
        return Err(super::super::UiError::Denied);
    }
    let details = match claim_evidence_details(view, &assertion, scope, &metadata, suppressions)? {
        Ok(details) => details,
        Err(unavailable) => return Ok(unavailable),
    };
    let explanation = view.explain(
        claim,
        mneme_memory::Policy {
            max_explanation_nodes: super::limits::INSPECTOR_MAX_NODES,
            max_excerpt_bytes: super::limits::INSPECTOR_MAX_EXCERPT_BYTES,
        },
    )?;
    validate_claim_explanation(view, &explanation, scope)?;
    let (evidence, ancestry_roots) = claim_explanation_evidence(&explanation, &details);
    Ok(ClaimInspector::Available {
        metadata,
        explanation: Box::new(explanation),
        evidence,
        ancestry_roots,
    })
}

fn claim_evidence_details(
    view: &mneme_memory::View,
    assertion: &mneme_memory::AssertionView,
    scope: &mneme_core::ScopeId,
    metadata: &super::ViewMetadata,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<Result<ClaimEvidenceDetails, ClaimInspector>, super::super::UiError> {
    let mut details = ClaimEvidenceDetails::new();
    let max_details = assertion.evidence.len();
    for evidence_id in &assertion.evidence {
        if details.len() >= max_details {
            break;
        }
        let evidence = match view.evidence(*evidence_id) {
            Ok(evidence) => evidence,
            Err(error) => {
                if let Some(reason) = suppression_reason(suppressions, *evidence_id) {
                    return Ok(Err(ClaimInspector::Unavailable {
                        metadata: metadata.clone(),
                        target: *evidence_id,
                        reason,
                    }));
                }
                return Err(error.into());
            }
        };
        if evidence.record.scope != *scope {
            return Err(super::super::UiError::Denied);
        }
        let source = match view.evidence_source(&evidence) {
            Ok(source) => source,
            Err(error) => {
                if let Some(reason) = suppression_reason(suppressions, evidence.source) {
                    return Ok(Err(ClaimInspector::Unavailable {
                        metadata: metadata.clone(),
                        target: evidence.source,
                        reason,
                    }));
                }
                return Err(error.into());
            }
        };
        if source.record.scope != *scope {
            return Err(super::super::UiError::Denied);
        }
        details.insert(
            *evidence_id,
            (
                match evidence.relation {
                    mneme_memory::SupportRelation::Supports => "supports",
                    mneme_memory::SupportRelation::Challenges => "challenges",
                }
                .to_owned(),
                evidence.origin.symbol().to_owned(),
            ),
        );
    }
    Ok(Ok(details))
}

fn validate_claim_explanation(
    view: &mneme_memory::View,
    explanation: &mneme_memory::Explanation,
    scope: &mneme_core::ScopeId,
) -> Result<(), super::super::UiError> {
    for decision in &explanation.decisions {
        if decision.record.scope != *scope {
            return Err(super::super::UiError::Denied);
        }
    }
    for derivation in &explanation.derivations {
        if view.derivation(derivation.derivation)?.record.scope != *scope {
            return Err(super::super::UiError::Denied);
        }
    }
    for (source, _) in &explanation.corroboration.roots {
        if let Ok(record) = view.record(*source)
            && record.scope != *scope
        {
            return Err(super::super::UiError::Denied);
        }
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
