//! The inbox read: the scope's proposed claims and what other actors recorded,
//! from one memory view of the current revision. Ordering, bounds and wording
//! come from `mneme_notes::listing::inbox`.

/// One inbox read at one revision and erasure generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inbox {
    pub metadata: super::views::ViewMetadata,
    pub proposals: mneme_notes::listing::inbox::Bounded<mneme_notes::listing::inbox::Proposal>,
    pub activity: mneme_notes::listing::inbox::Bounded<mneme_notes::listing::inbox::Event>,
    /// Comments from other devices or agents that wait for the reader.
    pub comments: Vec<super::comments::Waiting>,
}

/// What an inbox read collects from the records of the scope.
struct Collected {
    proposals: Vec<mneme_notes::listing::inbox::Proposal>,
    events: Vec<mneme_notes::listing::inbox::Event>,
}

impl super::views::runtime::ViewReader {
    /// Read the inbox: proposed claims in the scope, and the episodes,
    /// assertions and decisions of actors other than `own_actor`.
    pub fn inbox(&self, own_actor: &str) -> Result<Inbox, super::UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = super::views::ViewMetadata::capture(&workspace, &self.scope)?;
        let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let view = memory.view()?;
        let records: Vec<&mneme_core::RecordEnvelope> = view
            .snapshot()
            .records
            .iter()
            .filter(|record| record.scope == self.scope)
            .collect();
        Ok(assemble_inbox(&records, metadata, own_actor))
    }
}

fn assemble_inbox(
    records: &[&mneme_core::RecordEnvelope],
    metadata: super::views::ViewMetadata,
    own_actor: &str,
) -> Inbox {
    let labels = entity_labels(records);
    let collected = collect(records, &labels);
    Inbox {
        metadata,
        proposals: mneme_notes::listing::inbox::pending(collected.proposals),
        activity: mneme_notes::listing::inbox::feed(collected.events, own_actor),
        comments: super::comments::waiting_of(records),
    }
}

fn entity_labels(
    records: &[&mneme_core::RecordEnvelope],
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Entity)
        .filter_map(|record| {
            let label = record
                .payload
                .get("label")
                .and_then(mneme_core::Value::as_string)?;
            Some((record.record_id, label.to_owned()))
        })
        .collect()
}

/// The proposals and events of the scope's assertions, decisions and episodes.
/// A record that does not parse is left out rather than guessed at.
fn collect(
    records: &[&mneme_core::RecordEnvelope],
    labels: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> Collected {
    let assertions: Vec<mneme_memory::AssertionView> = records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Assertion)
        .filter_map(|record| mneme_memory::AssertionView::parse((*record).clone()).ok())
        .collect();
    let claims: std::collections::BTreeMap<mneme_core::RecordId, String> = assertions
        .iter()
        .map(|assertion| (assertion.record.record_id, claim_text(assertion, labels)))
        .collect();
    let proposals = assertions
        .iter()
        .filter(|assertion| assertion.lifecycle == mneme_core::Lifecycle::Proposed)
        .map(|assertion| proposal(assertion, labels))
        .collect();
    let decisions = records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Decision)
        .filter_map(|record| mneme_memory::DecisionView::parse((*record).clone()).ok())
        .map(|decision| decision_event(&decision, &claims));
    let episodes = records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Episode)
        .filter_map(|record| mneme_memory::EpisodeView::parse((*record).clone()).ok())
        .map(|episode| mneme_notes::listing::inbox::Event {
            actor: episode.actor.clone(),
            act: mneme_notes::listing::inbox::Act::Recorded,
            summary: format!("{}: {}", episode.episode_type.name(), episode.summary),
            at_nanos: episode.record.recorded.at().nanos(),
            claim: None,
        });
    // A decided assertion is reported by its decision, so only undecided
    // ones are events of their own.
    let asserted = assertions
        .iter()
        .filter(|assertion| assertion.decision.is_none())
        .map(|assertion| mneme_notes::listing::inbox::Event {
            actor: assertion.asserted_by.clone(),
            act: if assertion.lifecycle == mneme_core::Lifecycle::Proposed {
                mneme_notes::listing::inbox::Act::Proposed
            } else {
                mneme_notes::listing::inbox::Act::Asserted
            },
            summary: claim_text(assertion, labels),
            at_nanos: assertion.record.recorded.at().nanos(),
            claim: Some(assertion.record.record_id),
        });
    Collected {
        proposals,
        events: asserted.chain(decisions).chain(episodes).collect(),
    }
}

/// An assertion's claim in words.
fn claim_text(
    assertion: &mneme_memory::AssertionView,
    labels: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> String {
    mneme_notes::listing::inbox::claim_text(&proposal(assertion, labels))
}

fn proposal(
    assertion: &mneme_memory::AssertionView,
    labels: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> mneme_notes::listing::inbox::Proposal {
    mneme_notes::listing::inbox::Proposal {
        claim: assertion.record.record_id,
        subject: labels
            .get(&assertion.subject)
            .cloned()
            .unwrap_or_else(|| "an unnamed entity".to_owned()),
        predicate: assertion.predicate.clone(),
        value: mneme_core::text::render(&assertion.value),
        proposed_by: assertion.asserted_by.clone(),
        at_nanos: assertion.record.recorded.at().nanos(),
        evidence: assertion
            .evidence
            .iter()
            .fold(0_u32, |count, _| count.saturating_add(1)),
    }
}

/// A decision as an event: an acceptance, a retraction (a rejected proposal)
/// or another decision, about the claim it targets.
fn decision_event(
    decision: &mneme_memory::DecisionView,
    claims: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> mneme_notes::listing::inbox::Event {
    let act = match decision.decision_kind {
        mneme_memory::DecisionKind::Acceptance => mneme_notes::listing::inbox::Act::Accepted,
        mneme_memory::DecisionKind::Retraction => mneme_notes::listing::inbox::Act::Rejected,
        mneme_memory::DecisionKind::ConflictResolution
        | mneme_memory::DecisionKind::Supersession
        | mneme_memory::DecisionKind::Other(_) => mneme_notes::listing::inbox::Act::Decided,
    };
    mneme_notes::listing::inbox::Event {
        actor: decision.actor.clone(),
        act,
        summary: claims
            .get(&decision.target)
            .cloned()
            .unwrap_or_else(|| "a claim that is no longer readable".to_owned()),
        at_nanos: decision.record.recorded.at().nanos(),
        claim: claims
            .contains_key(&decision.target)
            .then_some(decision.target),
    }
}
