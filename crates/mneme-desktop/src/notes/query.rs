//! Note listing, search results, and link state derived from one revision.

/// The vault inventory of one committed revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteListing {
    pub notes: Vec<mneme_notes::vault::NoteSummary>,
    /// Notes in the authorized scope, including any beyond the index bound.
    pub total: usize,
    /// Set when the scope holds more notes than the index bound.
    pub truncated: bool,
}

/// One search over the committed sources of one revision, with the labels of
/// the revision it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSearch {
    pub metadata: crate::model::views::ViewMetadata,
    pub query: String,
    pub hits: Vec<mneme_notes::search::Hit>,
    /// In-scope notes examined, whether decided by title, path or source text.
    pub scanned: usize,
    /// Total notes in the authorized scope, including notes outside the index bound.
    pub total: usize,
    /// Whether the note index omitted notes beyond its storage bound.
    pub index_truncated: bool,
    /// In-scope notes whose source was not searched, with the reason.
    pub skipped: Vec<String>,
    /// Set when hits were cut at the limit, the index was bounded, or matcher
    /// work stopped before every in-scope note could be checked.
    pub truncated: bool,
    /// Set when every in-scope note was searched and every hit returned.
    pub exhaustive: bool,
}

/// Derived link state for one note, with the labels of the revision it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLinks {
    pub metadata: crate::model::views::ViewMetadata,
    pub outgoing: Vec<mneme_notes::linking::NoteLink>,
    pub backlinks: Vec<mneme_notes::vault::NoteSummary>,
    /// The note's references to blocks and where each leads.
    pub blocks: Vec<mneme_notes::linking::blocks::Checked>,
    pub mentions: mneme_notes::linking::mentions::ScanReport,
    /// Why this note's own source produced no outgoing links, when it has none.
    ///
    /// An unavailable or non-UTF-8 source is a failure to read, never evidence
    /// that the note contains no links.
    pub outgoing_unavailable: Option<String>,
    /// Other in-scope notes whose source was parsed for links.
    pub scanned: usize,
    /// Number of notes in the authorized scope at the scanned revision.
    pub total_in_scope: usize,
    /// Other notes whose source was not parsed, with the reason.
    pub skipped: Vec<String>,
    /// Set when the scope held more notes than the index bound.
    pub truncated: bool,
    /// Set when every other in-scope note was parsed.
    pub exhaustive: bool,
}
