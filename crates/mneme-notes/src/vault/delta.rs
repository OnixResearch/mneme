//! Updating a note index from a [`CatalogDelta`](crate::ports::CatalogDelta).
//!
//! Only the notes a delta names are parsed again; every other note keeps the
//! entry it was indexed with, shared rather than copied, so an update costs
//! the changed notes' sources rather than the whole scope's.
//!
//! A delta that changes note bodies but keeps every note's names (title,
//! path and aliases) and the scope's membership updates the cross-note
//! structures in place: link names and listing positions are shared
//! unchanged, and only the backlinks, block owners and media dependents of
//! the changed notes are adjusted. A delta that adds, removes or renames a
//! note derives positions, link names, backlinks and block owners from the
//! merged entries by the same function a full build uses. Either way the
//! updated index is equal to the index a full build of the later catalog
//! produces: a link to a note that is added, renamed, aliased or removed
//! resolves exactly as it would after a rebuild.

/// Why an index cannot be updated from a delta and must be built again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeltaRefusal {
    /// The delta crosses an erasure barrier: content the index holds may have
    /// been forgotten since it was built.
    Barrier { indexed: u64, delta: u64 },
    /// The delta describes another scope.
    Scope,
    /// The delta was derived from another committed state than the one the
    /// index describes.
    Base {
        indexed: mneme_core::WorkspaceRevisionId,
        delta: mneme_core::WorkspaceRevisionId,
    },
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
            DeltaRefusal::Base { indexed, delta } => write!(
                formatter,
                "the delta starts from revision {delta}, but the index describes {indexed}"
            ),
            DeltaRefusal::Truncated => {
                formatter.write_str("the index omitted notes beyond its bound")
            }
            DeltaRefusal::Repeated(document) => {
                write!(formatter, "the delta names note {document} more than once")
            }
        }
    }
}

/// The indexed notes in listing order, each shared behind an
/// [`Arc`](std::sync::Arc) so an updated index keeps every unchanged entry
/// without copying it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entries(std::sync::Arc<Vec<std::sync::Arc<super::Entry>>>);

/// The iterator over shared entries as plain entries.
pub(crate) type EntryIter<'a> = std::iter::Map<
    std::slice::Iter<'a, std::sync::Arc<super::Entry>>,
    fn(&'a std::sync::Arc<super::Entry>) -> &'a super::Entry,
>;

impl Entries {
    pub(crate) fn new(entries: Vec<std::sync::Arc<super::Entry>>) -> Entries {
        Entries(std::sync::Arc::new(entries))
    }

    pub(crate) fn iter(&self) -> EntryIter<'_> {
        self.into_iter()
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn get(&self, position: usize) -> Option<&super::Entry> {
        self.0.get(position).map(shared_entry)
    }

    /// The entry at `position` for writing: the list and that one entry are
    /// copied only when another index still shares them.
    fn get_mut(&mut self, position: usize) -> Option<&mut super::Entry> {
        std::sync::Arc::make_mut(&mut self.0)
            .get_mut(position)
            .map(std::sync::Arc::make_mut)
    }

    /// Replace the entry at `position`.
    fn replace(&mut self, position: usize, entry: super::Entry) {
        if let Some(slot) = std::sync::Arc::make_mut(&mut self.0).get_mut(position) {
            *slot = std::sync::Arc::new(entry);
        }
    }

    fn shared(&self) -> &[std::sync::Arc<super::Entry>] {
        &self.0
    }
}

impl<'a> IntoIterator for &'a Entries {
    type Item = &'a super::Entry;
    type IntoIter = EntryIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.0
            .iter()
            .map(shared_entry as fn(&'a std::sync::Arc<super::Entry>) -> &'a super::Entry)
    }
}

fn shared_entry(entry: &std::sync::Arc<super::Entry>) -> &super::Entry {
    entry
}

/// What indexed notes depend on beyond their own source: the media records
/// they read recognized text through, the notes whose references are
/// unknown, and the notes flagged with a pending draft.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Dependents {
    /// For each capture a note embeds and each recognized text selected for
    /// it, the notes whose entry reads it.
    media: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    /// Notes whose readable source was too large to parse: the media they
    /// reference is unknown here, so any media change may change them.
    unparsed: std::collections::BTreeSet<mneme_core::RecordId>,
    /// Notes flagged with a pending draft.
    drafted: std::collections::BTreeSet<mneme_core::RecordId>,
}

impl Dependents {
    /// The dependents of every entry.
    pub(crate) fn of(entries: &Entries) -> Dependents {
        let mut dependents = Dependents::default();
        for entry in entries {
            dependents.insert(entry);
        }
        dependents
    }

    fn insert(&mut self, entry: &super::Entry) {
        let document = entry.summary.document;
        for record in media_records(entry) {
            self.media.entry(record).or_default().insert(document);
        }
        if is_unparsed(entry) {
            self.unparsed.insert(document);
        }
        if entry.summary.pending_draft {
            self.drafted.insert(document);
        }
    }

    fn remove(&mut self, entry: &super::Entry) {
        let document = entry.summary.document;
        for record in media_records(entry) {
            if let Some(notes) = self.media.get_mut(&record) {
                notes.remove(&document);
                if notes.is_empty() {
                    self.media.remove(&record);
                }
            }
        }
        self.unparsed.remove(&document);
        self.drafted.remove(&document);
    }

    fn set_draft(&mut self, document: mneme_core::RecordId, flag: bool) {
        if flag {
            self.drafted.insert(document);
        } else {
            self.drafted.remove(&document);
        }
    }
}

/// The media records one entry reads: the captures its parsed source embeds
/// and the capture and text of every recognized text selected for it.
fn media_records(entry: &super::Entry) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let mut records = std::collections::BTreeSet::new();
    if let super::Body::Indexed { text, .. } = &entry.body {
        records.extend(
            crate::linking::media::references(text)
                .into_iter()
                .map(|reference| reference.source),
        );
    }
    for known in &entry.recognized {
        records.insert(known.text.media.source());
        records.insert(known.text.text.source());
    }
    records
}

/// Whether the entry's source was readable but not parsed, so the media it
/// references is unknown.
fn is_unparsed(entry: &super::Entry) -> bool {
    matches!(entry.body, super::Body::Skipped(_)) && entry.digest.is_some()
}

impl super::NoteIndex {
    /// The index of the catalog `delta` leads to: the notes it upserts are
    /// indexed again, the notes it removes are dropped, the draft flags it
    /// names are set, and every other note keeps its entry.
    ///
    /// The result equals [`NoteIndex::build`](super::NoteIndex::build) of the
    /// later catalog. A delta under another erasure generation or scope, one
    /// derived from another committed state than this index describes, or
    /// one that upserts or removes any note of an index that omitted notes
    /// beyond its bound, is refused so the caller builds the index again.
    /// This index is left unchanged, so it stays readable while a later one
    /// is derived from it.
    pub fn apply_delta(
        &self,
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
        if delta.from != self.key {
            return Err(DeltaRefusal::Base {
                indexed: self.key.revision,
                delta: delta.from.revision,
            });
        }
        let crate::ports::CatalogDelta {
            from: _,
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
            return Ok(self.relabelled(key, &drafts));
        }
        // Checked before any removal is matched against the indexed notes: a
        // removed note the index does not hold may be one it omitted.
        if self.omitted > 0 {
            return Err(DeltaRefusal::Truncated);
        }
        let fresh: Vec<super::Entry> = upserted.into_iter().map(super::entry).collect();
        match self.edited_in_place(key.clone(), fresh, &removed, &drafts) {
            Ok(index) => Ok(index),
            Err(fresh) => Ok(self.merged(key, fresh, &named, &drafts)),
        }
    }

    /// The notes whose catalog entry may depend on recognized media text:
    /// the notes that embed a capture or hold recognized text, and every
    /// note whose readable source was not parsed, since its references are
    /// unknown here.
    pub fn media_dependents(&self) -> std::collections::BTreeSet<mneme_core::RecordId> {
        self.dependents
            .media
            .values()
            .flatten()
            .chain(self.dependents.unparsed.iter())
            .copied()
            .collect()
    }

    /// The notes whose catalog entry reads `record` as media: the notes that
    /// embed it as a capture or hold it as recognized text, and every note
    /// whose readable source was not parsed.
    pub fn media_dependents_of(
        &self,
        record: mneme_core::RecordId,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        self.dependents
            .media
            .get(&record)
            .into_iter()
            .flatten()
            .chain(self.dependents.unparsed.iter())
            .copied()
            .collect()
    }

    /// The notes flagged with a pending draft.
    pub fn drafted(&self) -> &std::collections::BTreeSet<mneme_core::RecordId> {
        &self.dependents.drafted
    }

    /// Relabel the index and set draft flags; no note's committed entry
    /// changed, so every derived structure still holds and stays shared.
    fn relabelled(
        &self,
        key: crate::ports::CatalogKey,
        drafts: &std::collections::BTreeMap<mneme_core::RecordId, bool>,
    ) -> super::NoteIndex {
        let mut index = self.clone();
        index.key = key;
        index.set_drafts(drafts);
        index
    }

    fn set_drafts(&mut self, drafts: &std::collections::BTreeMap<mneme_core::RecordId, bool>) {
        for (document, flag) in drafts {
            let Some(position) = self.positions.get(document).copied() else {
                continue;
            };
            if self
                .entries
                .get(position)
                .is_none_or(|entry| entry.summary.pending_draft == *flag)
            {
                continue;
            }
            if let Some(entry) = self.entries.get_mut(position) {
                entry.summary.pending_draft = *flag;
            }
            std::sync::Arc::make_mut(&mut self.dependents).set_draft(*document, *flag);
        }
    }

    /// Update the index in place when the delta changes only note bodies:
    /// every upserted note is indexed already under the same title key, path
    /// and aliases, and no indexed note is removed. Listing positions and
    /// link names then stay valid and are shared; only the changed notes'
    /// backlinks, block owners and dependents are adjusted. Otherwise the
    /// fresh entries are handed back for a merge.
    fn edited_in_place(
        &self,
        key: crate::ports::CatalogKey,
        fresh: Vec<super::Entry>,
        removed: &[mneme_core::RecordId],
        drafts: &std::collections::BTreeMap<mneme_core::RecordId, bool>,
    ) -> Result<super::NoteIndex, Vec<super::Entry>> {
        if removed
            .iter()
            .any(|document| self.positions.contains_key(document))
        {
            return Err(fresh);
        }
        let keeps_names = fresh.iter().all(|entry| {
            self.entry(entry.summary.document)
                .is_some_and(|old| same_names(old, entry))
        });
        if !keeps_names {
            return Err(fresh);
        }
        let mut index = self.clone();
        index.key = key;
        for entry in fresh {
            let document = entry.summary.document;
            let (Some(position), Some(old)) =
                (self.positions.get(&document).copied(), self.entry(document))
            else {
                continue;
            };
            index.replace_backlinks(position, old, &entry);
            index.replace_block_owners(position, old, &entry);
            if media_records(old) != media_records(&entry)
                || is_unparsed(old) != is_unparsed(&entry)
                || old.summary.pending_draft != entry.summary.pending_draft
            {
                let dependents = std::sync::Arc::make_mut(&mut index.dependents);
                dependents.remove(old);
                dependents.insert(&entry);
            }
            index.entries.replace(position, entry);
        }
        index.set_drafts(drafts);
        Ok(index)
    }

    /// Move the note at `position` between the backlink lists of the targets
    /// its old and new sources link to.
    fn replace_backlinks(&mut self, position: usize, old: &super::Entry, new: &super::Entry) {
        let before = self.link_targets(old);
        let after = self.link_targets(new);
        if before == after {
            return;
        }
        let entries = self.entries.clone();
        let backlinks = std::sync::Arc::make_mut(&mut self.backlinks);
        for target in before.difference(&after) {
            if let Some(sources) = backlinks.get_mut(target) {
                sources.retain(|source| *source != position);
                if sources.is_empty() {
                    backlinks.remove(target);
                }
            }
        }
        for target in after.difference(&before) {
            let sources = backlinks.entry(*target).or_default();
            let at = sources.partition_point(|source| {
                super::backlink_order(&entries, *source, position).is_lt()
            });
            sources.insert(at, position);
        }
    }

    /// The notes one entry's links resolve to, other than itself.
    fn link_targets(
        &self,
        entry: &super::Entry,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        let super::Body::Indexed { links, .. } = &entry.body else {
            return std::collections::BTreeSet::new();
        };
        links
            .iter()
            .filter_map(|link| match self.resolver.resolve(&link.target) {
                crate::linking::Resolution::Resolved(target)
                    if target != entry.summary.document =>
                {
                    Some(target)
                }
                crate::linking::Resolution::Resolved(_)
                | crate::linking::Resolution::Unresolved
                | crate::linking::Resolution::Ambiguous => None,
            })
            .collect()
    }

    /// Replace the block ids the note at `position` holds in the owner lists,
    /// keeping each list in listing order as a full build orders it.
    ///
    /// The old and new ids are counted once each and compared as two sorted
    /// maps, so the work is `O(B log B)` in the note's markers and only the
    /// owner lists of ids whose count changed are touched.
    fn replace_block_owners(&mut self, position: usize, old: &super::Entry, new: &super::Entry) {
        let before = block_ids(old);
        let after = block_ids(new);
        if before == after {
            return;
        }
        let changed: Vec<(&String, usize)> = before
            .keys()
            .filter(|id| !after.contains_key(*id))
            .map(|id| (id, 0))
            .chain(
                after
                    .iter()
                    .filter(|(id, count)| before.get(*id) != Some(*count))
                    .map(|(id, count)| (id, *count)),
            )
            .collect();
        let document = new.summary.document;
        let positions = std::sync::Arc::clone(&self.positions);
        let owners = std::sync::Arc::make_mut(&mut self.block_owners);
        for (id, count) in changed {
            let list = owners.entry(id.clone()).or_default();
            list.retain(|owner| *owner != document);
            let at = list.partition_point(|owner| {
                positions
                    .get(owner)
                    .is_some_and(|owner_position| *owner_position < position)
            });
            list.splice(at..at, std::iter::repeat_n(document, count));
            if list.is_empty() {
                owners.remove(id);
            }
        }
    }

    /// Merge the kept entries with the fresh ones and derive every
    /// cross-note structure again, sharing each kept entry.
    fn merged(
        &self,
        key: crate::ports::CatalogKey,
        mut fresh: Vec<super::Entry>,
        named: &std::collections::BTreeSet<mneme_core::RecordId>,
        drafts: &std::collections::BTreeMap<mneme_core::RecordId, bool>,
    ) -> super::NoteIndex {
        let mut dependents = (*self.dependents).clone();
        let mut kept = Vec::with_capacity(self.entries.len());
        for entry in self.entries.shared() {
            let document = entry.summary.document;
            if named.contains(&document) {
                dependents.remove(entry);
                continue;
            }
            let mut entry = std::sync::Arc::clone(entry);
            if let Some(flag) = drafts.get(&document)
                && entry.summary.pending_draft != *flag
            {
                std::sync::Arc::make_mut(&mut entry).summary.pending_draft = *flag;
                dependents.set_draft(document, *flag);
            }
            kept.push(entry);
        }
        fresh.sort_by(super::listing_order);
        for entry in &fresh {
            dependents.insert(entry);
        }
        let mut entries = merge(kept, fresh.into_iter().map(std::sync::Arc::new).collect());
        let total = entries.len();
        let bound = entries.len().min(self.limit);
        for beyond in entries.drain(bound..) {
            dependents.remove(&beyond);
        }
        let omitted = total.saturating_sub(entries.len());
        super::NoteIndex::from_entries(key, Entries::new(entries), omitted, self.limit, dependents)
    }
}

/// Whether two entries of one note answer to the same link names and sort to
/// the same listing position.
fn same_names(old: &super::Entry, new: &super::Entry) -> bool {
    old.title_key == new.title_key && old.path == new.path && old.aliases == new.aliases
}

/// The block ids one entry holds, in ASCII lowercase, with the number of
/// markers naming each.
fn block_ids(entry: &super::Entry) -> std::collections::BTreeMap<String, usize> {
    let mut ids = std::collections::BTreeMap::new();
    let super::Body::Indexed { markers, .. } = &entry.body else {
        return ids;
    };
    for marker in &markers.found {
        let count: &mut usize = ids.entry(marker.id.to_ascii_lowercase()).or_default();
        *count = count.saturating_add(1);
    }
    ids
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
fn merge(
    kept: Vec<std::sync::Arc<super::Entry>>,
    fresh: Vec<std::sync::Arc<super::Entry>>,
) -> Vec<std::sync::Arc<super::Entry>> {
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
