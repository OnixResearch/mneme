//! The inbox: the proposals that wait for a person's decision, and what other
//! actors recorded, newest first and bounded.
//!
//! The shell reads proposals and events from the memory view; this module
//! orders and bounds them and words each event, so the inbox reads the same
//! however the records were found.

/// Proposals the inbox lists at most.
pub const PROPOSAL_LIMIT: usize = 200;
/// Activity events the inbox lists at most.
pub const ACTIVITY_LIMIT: usize = 50;

/// One proposed claim waiting for a decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub claim: mneme_core::RecordId,
    /// The subject's label, or a placeholder when it has none.
    pub subject: String,
    pub predicate: String,
    /// The proposed value as text.
    pub value: String,
    pub proposed_by: String,
    /// When it was recorded, in nanoseconds since the Unix epoch.
    pub at_nanos: i64,
    pub evidence: u32,
}

/// What an actor did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Proposed a claim for review.
    Proposed,
    /// Asserted a claim outright.
    Asserted,
    /// Accepted a proposal.
    Accepted,
    /// Rejected a proposal.
    Rejected,
    /// Made another decision.
    Decided,
    /// Recorded an observation, attempt, outcome or other episode.
    Recorded,
}

impl Act {
    /// The verb the activity feed shows.
    pub fn verb(self) -> &'static str {
        match self {
            Act::Proposed => "proposed",
            Act::Asserted => "asserted",
            Act::Accepted => "accepted",
            Act::Rejected => "rejected",
            Act::Decided => "decided on",
            Act::Recorded => "recorded",
        }
    }
}

/// One thing an actor did in the vault's memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub actor: String,
    pub act: Act,
    /// What it concerned, in the actor's or the claim's words.
    pub summary: String,
    pub at_nanos: i64,
    /// The claim the event concerns, which the inbox can open.
    pub claim: Option<mneme_core::RecordId>,
}

/// The first items of a longer list, and how long the list was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bounded<T> {
    pub items: Vec<T>,
    pub total: usize,
}

impl<T> Bounded<T> {
    /// Whether items were left out.
    pub fn is_truncated(&self) -> bool {
        self.total > self.items.len()
    }
}

/// The proposals to review, newest first; ties keep the claim order.
pub fn pending(proposals: Vec<Proposal>) -> Bounded<Proposal> {
    let total = proposals.len();
    let mut ordered = proposals;
    ordered.sort_by(|left, right| {
        right
            .at_nanos
            .cmp(&left.at_nanos)
            .then_with(|| left.claim.cmp(&right.claim))
    });
    ordered.truncate(PROPOSAL_LIMIT);
    Bounded {
        items: ordered,
        total,
    }
}

/// What actors other than `own_actor` did, newest first.
pub fn feed(events: Vec<Event>, own_actor: &str) -> Bounded<Event> {
    let mut others: Vec<Event> = events
        .into_iter()
        .filter(|event| event.actor != own_actor)
        .collect();
    let total = others.len();
    others.sort_by(|left, right| {
        right
            .at_nanos
            .cmp(&left.at_nanos)
            .then_with(|| left.actor.cmp(&right.actor))
            .then_with(|| left.summary.cmp(&right.summary))
    });
    others.truncate(ACTIVITY_LIMIT);
    Bounded {
        items: others,
        total,
    }
}

/// The feed's line for one event: who did what.
pub fn sentence(event: &Event) -> String {
    format!("{} {} {}", event.actor, event.act.verb(), event.summary)
}

/// A proposal's claim in words: subject, predicate and value.
pub fn claim_text(proposal: &Proposal) -> String {
    format!(
        "{} — {}: {}",
        proposal.subject, proposal.predicate, proposal.value
    )
}

const SECOND_NANOS: i64 = 1_000_000_000;
const MINUTE_NANOS: i64 = 60 * SECOND_NANOS;
const HOUR_NANOS: i64 = 60 * MINUTE_NANOS;
const DAY_NANOS: i64 = 24 * HOUR_NANOS;

/// How long before `now_nanos` something happened at `at_nanos`, in words.
pub fn ago(now_nanos: i64, at_nanos: i64) -> String {
    let elapsed = now_nanos.saturating_sub(at_nanos);
    // A clock that moved backwards reads as just now.
    if elapsed < MINUTE_NANOS {
        return "just now".to_owned();
    }
    if elapsed < HOUR_NANOS {
        return format!("{} min ago", elapsed / MINUTE_NANOS);
    }
    if elapsed < DAY_NANOS {
        return format!("{} h ago", elapsed / HOUR_NANOS);
    }
    format!("{} d ago", elapsed / DAY_NANOS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal(byte: u8, at_nanos: i64) -> Proposal {
        Proposal {
            claim: mneme_core::RecordId::from_bytes([byte; 16]),
            subject: "Paris".to_owned(),
            predicate: "capital-of".to_owned(),
            value: "\"France\"".to_owned(),
            proposed_by: "agent".to_owned(),
            at_nanos,
            evidence: 1,
        }
    }

    fn event(actor: &str, at_nanos: i64, summary: &str) -> Event {
        Event {
            actor: actor.to_owned(),
            act: Act::Recorded,
            summary: summary.to_owned(),
            at_nanos,
            claim: None,
        }
    }

    #[test]
    fn proposals_come_newest_first_and_are_bounded() {
        let mut many: Vec<Proposal> = (0..=u8::MAX)
            .map(|byte| proposal(byte, i64::from(byte % 7)))
            .collect();
        many.push(proposal(1, 100));
        let listed = pending(many);
        assert_eq!(listed.total, 257);
        assert_eq!(listed.items.len(), PROPOSAL_LIMIT);
        assert!(listed.is_truncated());
        assert_eq!(listed.items.first().map(|item| item.at_nanos), Some(100));
        let times: Vec<i64> = listed.items.iter().map(|item| item.at_nanos).collect();
        assert!(times.windows(2).all(|pair| pair[0] >= pair[1]));
    }

    #[test]
    fn the_feed_leaves_out_the_reader_and_words_each_event() {
        let listed = feed(
            vec![
                event("desktop-user", 30, "a note"),
                event("agent-b", 10, "an attempt"),
                event("agent-a", 20, "an observation"),
            ],
            "desktop-user",
        );
        assert_eq!(listed.total, 2);
        assert!(!listed.is_truncated());
        let lines: Vec<String> = listed.items.iter().map(sentence).collect();
        assert_eq!(
            lines,
            vec![
                "agent-a recorded an observation".to_owned(),
                "agent-b recorded an attempt".to_owned()
            ]
        );
    }

    #[test]
    fn elapsed_time_is_worded_in_whole_units() {
        let now = 10 * DAY_NANOS;
        assert_eq!(ago(now, now), "just now");
        assert_eq!(ago(now, now + SECOND_NANOS), "just now", "a clock skew");
        assert_eq!(ago(now, now - 59 * SECOND_NANOS), "just now");
        assert_eq!(ago(now, now - 5 * MINUTE_NANOS), "5 min ago");
        assert_eq!(ago(now, now - 3 * HOUR_NANOS - 1), "3 h ago");
        assert_eq!(ago(now, now - 2 * DAY_NANOS), "2 d ago");
        assert_eq!(
            ago(now, i64::MIN),
            format!("{} d ago", i64::MAX / DAY_NANOS)
        );
    }
}
