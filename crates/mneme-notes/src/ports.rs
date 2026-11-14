//! Ports: the capabilities the notes core needs from the outside world.
//!
//! The core declares what it needs; the shell supplies adapters. An adapter
//! performs the I/O and returns plain values, so every decision over those
//! values stays in the pure modules of this crate.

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
    fn read_catalog(&self) -> Result<crate::input::Catalog, Self::Error>;
}

/// Read a catalog through `source` and index it.
pub fn read_index<S: CatalogSource>(source: &S) -> Result<crate::vault::NoteIndex, S::Error> {
    Ok(crate::vault::NoteIndex::build(source.read_catalog()?))
}
