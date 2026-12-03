//! Reviewed literal source replacement across the vault.

/// Borrowed inputs for previewing a literal replacement.
pub struct PreviewRequest<'a> {
    /// Exhaustive query selecting the notes to review.
    pub query: &'a str,
    /// Nonempty single-line literal to find.
    pub find: &'a str,
    /// Single-line literal that replaces each match.
    pub replacement: &'a str,
}

/// One changed line shown before a vault-wide replacement is committed.
#[allow(unknown_lints, usize_in_public_api)] // source line numbers match search results
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacementChange {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
    pub line: usize,
    pub before: String,
    pub after: String,
}

/// One complete source replacement held by the review until it is committed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacementSource {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
    pub before: String,
    pub after: String,
}

/// A revision-bound, reviewed set of literal source replacements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplacementPreview {
    pub metadata: crate::model::views::ViewMetadata,
    pub query: String,
    pub find: String,
    pub replacement: String,
    pub changes: Vec<ReplacementChange>,
    pub sources: Vec<ReplacementSource>,
}
