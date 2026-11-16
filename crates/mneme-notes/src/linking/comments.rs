//! Comments about notes as the window lists them: threads of replies, which
//! threads are resolved, which comments are about an older text, and whom a
//! comment mentions.
//!
//! A comment is a record about one revision of a note's committed text; it
//! never edits the note. A reply names the comment it answers, and resolving a
//! comment is a later comment that names it. Comments that arrive from another
//! device or an agent wait as proposed until the reader accepts them. Reading
//! and committing the records is the shell's; this module arranges them.

/// Bytes of one comment's text at most, as the engine validates it.
pub const TEXT_BYTE_LIMIT: usize = 16_384;
/// Actors one comment mentions at most.
pub const MENTION_LIMIT: usize = 16;
/// Comments one note lists at most.
pub const LISTED_LIMIT: usize = 500;

/// Where a comment stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// It arrived from elsewhere and waits for the reader in the Inbox.
    Proposed,
    /// The reader wrote or accepted it; it shows beside the note.
    Open,
    /// It resolves the comment it names.
    Resolved,
    /// The reader dismissed it: kept, never shown, and never a resolution.
    Dismissed,
}

impl Status {
    /// The status a record's symbol names.
    pub fn parse(symbol: &str) -> Option<Status> {
        match symbol {
            "proposed" => Some(Status::Proposed),
            "open" => Some(Status::Open),
            "resolved" => Some(Status::Resolved),
            "dismissed" => Some(Status::Dismissed),
            _ => None,
        }
    }

    /// The symbol a record stores for the status.
    pub const fn symbol(self) -> &'static str {
        match self {
            Status::Proposed => "proposed",
            Status::Open => "open",
            Status::Resolved => "resolved",
            Status::Dismissed => "dismissed",
        }
    }

    /// The status the reader's decision gives a waiting comment: an accepted
    /// resolution resolves the comment it names, another accepted comment
    /// shows beside its note, and a dismissed one is kept but never shown.
    pub const fn decided(decision: Decision, resolves: Option<mneme_core::RecordId>) -> Status {
        match (decision, resolves) {
            (Decision::Accept, Some(_)) => Status::Resolved,
            (Decision::Accept, None) => Status::Open,
            (Decision::Dismiss, _) => Status::Dismissed,
        }
    }
}

/// The reader's decision on a comment that waits in the Inbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Show it beside its note, or let a resolution resolve its comment.
    Accept,
    /// Keep it, never shown.
    Dismiss,
}

/// One comment record, as read from the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: mneme_core::RecordId,
    pub actor: String,
    pub text: String,
    /// The source revision record of the note the comment is about.
    pub source: mneme_core::RecordId,
    /// The revision of that source the comment was written about, when the
    /// record names one.
    pub source_pin: Option<mneme_core::RevisionId>,
    pub block: Option<String>,
    pub reply_to: Option<mneme_core::RecordId>,
    pub resolves: Option<mneme_core::RecordId>,
    pub mentions: Vec<String>,
    pub status: Status,
    pub at_nanos: i64,
}

/// A comment with its replies, as one note lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub head: Entry,
    /// Replies in the order they were written.
    pub replies: Vec<Entry>,
    /// Whether a later record resolved the comment.
    pub is_resolved: bool,
    /// Whether the comment is about a revision other than the note's current
    /// one.
    pub is_about_older_text: bool,
}

/// The threads of one note's open comments, oldest first: replies under the
/// comment they answer, resolution records folded into the comment they
/// resolve, and each comment marked when it names a revision of the note's
/// text other than `current`. Proposed comments wait in the Inbox and are
/// left out.
pub fn threads(entries: &[Entry], current: mneme_core::RevisionId) -> Vec<Thread> {
    let mut open: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.status == Status::Open)
        .take(LISTED_LIMIT)
        .collect();
    open.sort_by_key(|entry| (entry.at_nanos, entry.id));
    open.iter()
        .filter(|entry| entry.reply_to.is_none())
        .map(|head| Thread {
            head: (*head).clone(),
            replies: open
                .iter()
                .filter(|entry| root_of(entry, &open) == Some(head.id) && entry.id != head.id)
                .map(|entry| (*entry).clone())
                .collect(),
            is_resolved: is_resolved(entries, head.id),
            is_about_older_text: head.source_pin.is_some_and(|pin| pin != current),
        })
        .collect()
}

/// Whether a resolution record resolves `comment`; a resolved comment is not
/// resolved again.
pub fn is_resolved(entries: &[Entry], comment: mneme_core::RecordId) -> bool {
    entries
        .iter()
        .any(|entry| entry.status == Status::Resolved && entry.resolves == Some(comment))
}

/// The comment a reply's chain starts from, following at most as many links
/// as there are comments, so a cycle ends.
fn root_of(entry: &Entry, open: &[&Entry]) -> Option<mneme_core::RecordId> {
    let mut current = entry;
    for _ in 0..=open.len() {
        let Some(parent) = current.reply_to else {
            return Some(current.id);
        };
        current = open.iter().find(|candidate| candidate.id == parent)?;
    }
    None
}

/// The comments waiting for the reader: proposed, oldest first.
pub fn waiting(entries: &[Entry]) -> Vec<Entry> {
    let mut proposed: Vec<Entry> = entries
        .iter()
        .filter(|entry| entry.status == Status::Proposed)
        .take(LISTED_LIMIT)
        .cloned()
        .collect();
    proposed.sort_by_key(|entry| (entry.at_nanos, entry.id));
    proposed
}

/// The actors `text` mentions, in order and each once: every `@` followed by
/// letters, digits, `-`, `_`, `.` or `:`, at the start of the text or after a
/// character that is not part of a name.
pub fn mentions(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::with_capacity(MENTION_LIMIT);
    let mut previous: Option<char> = None;
    for (position, character) in text.char_indices() {
        let is_start = previous.is_none_or(|before| !is_name_character(before));
        previous = Some(character);
        if character != '@' || !is_start || found.len() >= MENTION_LIMIT {
            continue;
        }
        let rest = text.get(position.saturating_add(1)..).unwrap_or_default();
        let name: String = rest
            .chars()
            .take_while(|candidate| is_name_character(*candidate))
            .collect();
        let name = name.trim_end_matches(['.', ':']).to_owned();
        if !name.is_empty() && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

fn is_name_character(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '-' | '_' | '.' | ':')
}

/// Check a comment's text: not blank and at most [`TEXT_BYTE_LIMIT`] bytes.
pub fn check_text(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Err("a comment needs some text".to_owned())
    } else if trimmed.len() > TEXT_BYTE_LIMIT {
        Err(format!("a comment holds at most {TEXT_BYTE_LIMIT} bytes"))
    } else {
        Ok(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    fn entry(id: u8, at_nanos: i64) -> super::Entry {
        super::Entry {
            id: mneme_core::RecordId::from_bytes([id; 16]),
            actor: "reader".to_owned(),
            text: format!("note {id}"),
            source: mneme_core::RecordId::from_bytes([200; 16]),
            source_pin: Some(mneme_core::RevisionId::from_bytes([210; 16])),
            block: None,
            reply_to: None,
            resolves: None,
            mentions: Vec::new(),
            status: super::Status::Open,
            at_nanos,
        }
    }

    #[test]
    fn only_an_accepted_resolution_resolves() {
        let first = entry(1, 10);
        assert_eq!(
            super::Status::decided(super::Decision::Accept, Some(first.id)),
            super::Status::Resolved
        );
        assert_eq!(
            super::Status::decided(super::Decision::Accept, None),
            super::Status::Open
        );
        assert_eq!(
            super::Status::decided(super::Decision::Dismiss, Some(first.id)),
            super::Status::Dismissed
        );
        let mut dismissed = entry(2, 20);
        dismissed.status = super::Status::Dismissed;
        dismissed.resolves = Some(first.id);
        assert!(!super::is_resolved(&[first.clone(), dismissed], first.id));
        let mut accepted = entry(3, 30);
        accepted.status = super::Status::Resolved;
        accepted.resolves = Some(first.id);
        assert!(super::is_resolved(&[first.clone(), accepted], first.id));
    }

    #[test]
    fn replies_and_resolutions_fold_into_their_threads() {
        let first = entry(1, 10);
        let mut reply = entry(2, 20);
        reply.reply_to = Some(first.id);
        let mut reply_to_reply = entry(3, 30);
        reply_to_reply.reply_to = Some(reply.id);
        let mut second = entry(4, 40);
        second.source_pin = Some(mneme_core::RevisionId::from_bytes([211; 16]));
        let mut resolution = entry(5, 50);
        resolution.status = super::Status::Resolved;
        resolution.resolves = Some(first.id);
        let mut waiting = entry(6, 60);
        waiting.status = super::Status::Proposed;
        let current = mneme_core::RevisionId::from_bytes([210; 16]);
        let shown = super::threads(
            &[
                second.clone(),
                reply_to_reply.clone(),
                resolution,
                reply.clone(),
                first.clone(),
                waiting,
            ],
            current,
        );
        assert_eq!(
            shown
                .iter()
                .map(|thread| thread.head.id)
                .collect::<Vec<_>>(),
            vec![first.id, second.id],
            "threads run oldest first and a proposed comment is not shown"
        );
        let opened = shown.first().expect("first thread");
        assert_eq!(
            opened.replies,
            vec![reply, reply_to_reply],
            "a reply to a reply stays in its thread"
        );
        assert!(opened.is_resolved);
        assert!(!opened.is_about_older_text);
        let later = shown.get(1).expect("second thread");
        assert!(!later.is_resolved);
        assert!(later.is_about_older_text);
    }

    #[test]
    fn a_reply_cycle_does_not_hang_or_show() {
        let mut first = entry(1, 10);
        let mut second = entry(2, 20);
        first.reply_to = Some(second.id);
        second.reply_to = Some(first.id);
        let current = mneme_core::RevisionId::from_bytes([210; 16]);
        assert!(super::threads(&[first, second], current).is_empty());
    }

    #[test]
    fn mentions_name_each_actor_once_and_skip_mail_addresses() {
        assert_eq!(
            super::mentions(
                "@agent-a, see this. Ask @user:default and @agent-a; mail me@example.org."
            ),
            vec!["agent-a".to_owned(), "user:default".to_owned()]
        );
        assert!(super::mentions("no names here @ all").is_empty());
    }

    #[test]
    fn a_comment_needs_bounded_text() {
        assert_eq!(super::check_text("  fine  "), Ok("fine".to_owned()));
        assert!(super::check_text(" \n ").is_err());
        assert!(super::check_text(&"x".repeat(super::TEXT_BYTE_LIMIT.saturating_add(1))).is_err());
    }
}
