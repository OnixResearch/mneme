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
    /// The selected recognized text of the media the note references, in the
    /// order the note references the media.
    pub recognized: Vec<RecognizedText>,
}

/// A media location in its canonical encoding, so locations compare exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location(mneme_core::Value);

impl Location {
    /// Wrap a typed media location.
    pub fn new(location: &mneme_core::MediaLocation) -> Self {
        Location(location.to_value())
    }

    /// The typed location, or `None` if the encoding is not a valid one.
    pub fn media(&self) -> Option<mneme_core::MediaLocation> {
        mneme_core::MediaLocation::from_value(&self.0, &mneme_core::Path::root()).ok()
    }
}

/// One aligned span of recognized text and where it lies in its media.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Inclusive byte span in the recognized text.
    pub span: mneme_core::SourceSpan,
    pub location: Location,
}

/// The text selected for one part of a media capture a note references.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecognizedText {
    /// The capture the note references.
    pub media: mneme_core::SourcePin,
    /// The selected text at its current revision.
    pub text: mneme_core::SourcePin,
    pub content: NoteText,
    /// A person corrected the text.
    pub is_corrected: bool,
    /// A correction declared the text's alignment to its media invalidated.
    pub is_alignment_invalidated: bool,
    /// Aligned spans in text order.
    pub segments: Vec<Segment>,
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

/// The change from the catalog one index describes to a later catalog of the
/// same scope under the same erasure generation.
///
/// The adapter derives it from the committed records that differ between the
/// two revisions and applies scope authorization and erasure to every note it
/// names, exactly as it does for a whole [`Catalog`]. A delta never crosses an
/// erasure barrier: a moved generation means the whole catalog is read again,
/// so a forgotten note can never survive in an index updated from a delta.
///
/// A delta names the catalog it starts from, so an index never applies a
/// delta derived from another revision and relabels the result as current.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogDelta {
    /// The committed state the delta was derived from; an index describing
    /// any other state refuses it.
    pub from: CatalogKey,
    /// The committed state the updated index describes.
    pub key: CatalogKey,
    /// Notes that are new to the catalog or whose catalog entry changed, as
    /// the later catalog holds them.
    pub upserted: Vec<CatalogNote>,
    /// Notes the later catalog no longer holds. A note the index does not
    /// hold is ignored, unless the index omitted notes beyond its bound: then
    /// it may be one of the omitted notes and the delta is refused.
    pub removed: Vec<mneme_core::RecordId>,
    /// Pending-draft flags of notes whose committed entry did not change; a
    /// note named nowhere in the delta keeps its entry exactly.
    pub drafts: Vec<(mneme_core::RecordId, bool)>,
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
