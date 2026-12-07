//! Updating a note index from a [`CatalogDelta`](crate::ports::CatalogDelta).
//!
//! Only the notes a delta names are parsed again; every other note keeps the
//! entry it was indexed with, so an update costs the changed notes' sources
//! rather than the whole scope's. The cross-note structures (positions, link
//! names, backlinks and block owners) are then derived from the merged
//! entries by the same function a full build uses, so an updated index is
//! equal to the index a full build of the later catalog produces: a link to a
//! note that is added, renamed, aliased or removed resolves exactly as it
//! would after a rebuild.

/// Why an index cannot be updated from a delta and must be built again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeltaRefusal {
    /// The delta crosses an erasure barrier: content the index holds may have
    /// been forgotten since it was built.
    Barrier { indexed: u64, delta: u64 },
    /// The delta describes another scope.
    Scope,
    /// The index omitted notes beyond its bound, and a delta cannot say which
    /// of them the later catalog lists.
    Truncated,
    /// The delta names one note more than once.
    Repeated(mneme_core::RecordId),
}

impl std::fmt::Display for DeltaRefusal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeltaRefusal::Barrier { indexed, delta } => write!(
                formatter,
                "the erasure generation moved from {indexed} to {delta}"
            ),
            DeltaRefusal::Scope => formatter.write_str("the delta describes another scope"),
            DeltaRefusal::Truncated => {
                formatter.write_str("the index omitted notes beyond its bound")
            }
            DeltaRefusal::Repeated(document) => {
                write!(formatter, "the delta names note {document} more than once")
            }
        }
    }
}

impl super::NoteIndex {
    /// The index of the catalog `delta` leads to: the notes it upserts are
    /// indexed again, the notes it removes are dropped, the draft flags it
    /// names are set, and every other note keeps its entry.
    ///
    /// The result equals [`NoteIndex::build`](super::NoteIndex::build) of the
    /// later catalog. A delta under another erasure generation or scope, or
    /// one that upserts or removes notes of an index that omitted notes
    /// beyond its bound, is refused so the caller builds the index again.
    pub fn apply_delta(
        self,
        delta: crate::ports::CatalogDelta,
    ) -> Result<super::NoteIndex, DeltaRefusal> {
        if delta.key.generation != self.key.generation {
            return Err(DeltaRefusal::Barrier {
                indexed: self.key.generation,
                delta: delta.key.generation,
            });
        }
        if delta.key.scope != self.key.scope {
            return Err(DeltaRefusal::Scope);
        }
        let crate::ports::CatalogDelta {
            key,
            upserted,
            removed,
            drafts,
        } = delta;
        let named = named_once(
            upserted
                .iter()
                .map(|note| note.document)
                .chain(removed.iter().copied()),
        )?;
        let drafts = draft_flags(&named, drafts)?;
        if named.is_empty() {
            return Ok(self.with_drafts(key, &drafts));
        }
        if self.omitted > 0 {
            return Err(DeltaRefusal::Truncated);
        }
        let mut kept = Vec::with_capacity(self.entries.len());
        for mut entry in self.entries {
            if named.contains(&entry.summary.document) {
                continue;
            }
            if let Some(flag) = drafts.get(&entry.summary.document) {
                entry.summary.pending_draft = *flag;
            }
            kept.push(entry);
        }
        let mut fresh: Vec<super::Entry> = upserted.into_iter().map(super::entry).collect();
        fresh.sort_by(super::listing_order);
        let mut entries = merge(kept, fresh);
        let total = entries.len();
        entries.truncate(super::INDEX_NOTE_LIMIT);
        let omitted = total.saturating_sub(entries.len());
        Ok(super::NoteIndex::from_entries(key, entries, omitted))
    }

    /// The notes whose catalog entry may depend on recognized media text: the
    /// notes whose parsed source references media, and every note whose source
    /// was not parsed, since its references are unknown here.
    pub fn media_dependents(&self) -> Vec<mneme_core::RecordId> {
        self.entries
            .iter()
            .filter(|entry| match &entry.body {
                super::Body::Indexed { text, .. } => {
                    !crate::linking::media::references(text).is_empty()
                }
                super::Body::Skipped(_) => true,
            })
            .map(|entry| entry.summary.document)
            .collect()
    }

    /// Relabel the index and set draft flags; no note's committed entry
    /// changed, so every derived structure still holds.
    fn with_drafts(
        mut self,
        key: crate::ports::CatalogKey,
        drafts: &std::collections::BTreeMap<mneme_core::RecordId, bool>,
    ) -> super::NoteIndex {
        for (document, flag) in drafts {
            if let Some(entry) = self
                .positions
                .get(document)
                .and_then(|position| self.entries.get_mut(*position))
            {
                entry.summary.pending_draft = *flag;
            }
        }
        self.key = key;
        self
    }
}

/// The notes a delta upserts or removes, each named once.
fn named_once(
    documents: impl Iterator<Item = mneme_core::RecordId>,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, DeltaRefusal> {
    let mut named = std::collections::BTreeSet::new();
    for document in documents {
        if !named.insert(document) {
            return Err(DeltaRefusal::Repeated(document));
        }
    }
    Ok(named)
}

/// The draft flags of notes whose committed entry did not change, each note
/// named once and never one the delta also upserts or removes.
fn draft_flags(
    named: &std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: Vec<(mneme_core::RecordId, bool)>,
) -> Result<std::collections::BTreeMap<mneme_core::RecordId, bool>, DeltaRefusal> {
    let mut flags = std::collections::BTreeMap::new();
    for (document, flag) in drafts {
        if named.contains(&document) || flags.insert(document, flag).is_some() {
            return Err(DeltaRefusal::Repeated(document));
        }
    }
    Ok(flags)
}

/// Merge two runs already in listing order into one.
fn merge(kept: Vec<super::Entry>, fresh: Vec<super::Entry>) -> Vec<super::Entry> {
    let mut merged = Vec::with_capacity(kept.len().saturating_add(fresh.len()));
    let mut kept = kept.into_iter().peekable();
    let mut fresh = fresh.into_iter().peekable();
    loop {
        let next = match (kept.peek(), fresh.peek()) {
            (Some(old), Some(new)) => {
                if super::listing_order(new, old).is_lt() {
                    fresh.next()
                } else {
                    kept.next()
                }
            }
            (Some(_), None) => kept.next(),
            (None, Some(_)) => fresh.next(),
            (None, None) => break,
        };
        merged.extend(next);
    }
    merged
}
