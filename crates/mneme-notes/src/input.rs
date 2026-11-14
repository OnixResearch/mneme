//! The catalog: the value a storage adapter hands to the notes core.
//!
//! A catalog is every authorized note of one scope at one committed revision.
//! The adapter applies scope authorization and erasure before any note reaches
//! the catalog, so the core never sees content it may not show.

/// The committed state one catalog describes.
///
/// Two catalogs, or a catalog and a later commit, describe the same notes only
/// when all three labels are equal: a new revision, a moved erasure generation
/// or another scope each make an index built from this catalog stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogKey {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub scope: mneme_core::ScopeId,
}

/// One note's committed source as the adapter read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoteText {
    /// The exact committed source, decoded as UTF-8.
    Text(String),
    /// The source could not be read; the reason is shown, never treated as an
    /// empty note.
    Unavailable(String),
}

/// One authorized note in a catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogNote {
    pub document: mneme_core::RecordId,
    pub title: String,
    /// The logical path, when the document has one.
    pub path: Option<String>,
    pub text: NoteText,
    /// Whether a recoverable UI draft exists for this note.
    pub has_draft: bool,
}

/// Every authorized note of one scope at one committed revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub key: CatalogKey,
    pub notes: Vec<CatalogNote>,
}
