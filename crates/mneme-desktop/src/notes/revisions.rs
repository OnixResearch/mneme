//! Retained committed revisions of one note.

/// One retained committed note version and its introducing workspace commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteHistoryEntry {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub sequence: u64,
    pub actor: String,
    pub committed_at_ns: i64,
    /// The current committed source size minus this version's source size.
    pub current_minus_revision_bytes: i64,
}

/// One bounded page of a note's retained committed versions, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteHistoryPage {
    pub entries: Vec<NoteHistoryEntry>,
    pub has_more: bool,
    pub next_before_sequence: Option<u64>,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
}

/// A selected retained version compared with the current editor text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteHistoryComparison {
    pub sequence: u64,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    /// Exact source text that a restore command re-reads before saving.
    pub source: String,
    pub lines: Vec<mneme_notes::listing::revisions::LineChange>,
}

/// One retained source reread for a restore operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteHistorySource {
    pub sequence: u64,
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub source: String,
}
