//! Ports: the capabilities the notes core needs from the outside world, and
//! the values they return.
//!
//! The core declares what it needs; the shell supplies adapters. An adapter
//! performs the I/O and returns plain values, so every decision over those
//! values stays in the pure modules of this crate.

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
///
/// The adapter applies scope authorization and erasure before any note reaches
/// the catalog, so the core never sees content it may not show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub key: CatalogKey,
    pub notes: Vec<CatalogNote>,
}

/// Read every authorized note of one scope at one committed revision.
///
/// An implementation must read the whole catalog from one committed revision
/// and refuse a read that straddles a commit, apply scope authorization and
/// erasure before any note is returned, and label the result with the revision,
/// erasure generation and scope it describes.
pub trait CatalogSource {
    /// Why the catalog could not be read.
    type Error;

    /// Read the catalog.
    fn read_catalog(&self) -> Result<Catalog, Self::Error>;
}

/// Read a catalog through `source` and index it.
pub fn read_index<S: CatalogSource>(source: &S) -> Result<crate::vault::NoteIndex, S::Error> {
    Ok(crate::vault::NoteIndex::build(source.read_catalog()?))
}
