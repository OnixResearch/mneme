//! What a full document read refuses, kept so a delta refuses it too.

/// What a full document read of a revision refuses, kept so a delta refuses
/// the same revisions and the full read reports them: a revision holding
/// more records than one document context admits, two current documents of
/// any scope sharing one logical path, an unreadable changed document, a
/// document of any scope whose unpinned source is missing, or more visited
/// source pins or loaded history than one document context admits (see
/// [`ContextPins`]).
#[derive(Clone, Debug)]
pub(super) struct DocumentBounds {
    /// The records the revision holds, as a snapshot lists them.
    pub(super) records: usize,
    /// Every current document's logical path, across all scopes.
    paths: std::sync::Arc<std::collections::BTreeMap<String, mneme_core::RecordId>>,
    /// The logical path of every current document that has one.
    path_of: std::sync::Arc<std::collections::BTreeMap<mneme_core::RecordId, String>>,
    /// The source record every current document reading its source's
    /// current revision (an unpinned source) names, across all scopes.
    unpinned:
        std::sync::Arc<std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId>>,
    /// The documents reading each source unpinned.
    unpinned_readers: std::sync::Arc<
        std::collections::BTreeMap<
            mneme_core::RecordId,
            std::collections::BTreeSet<mneme_core::RecordId>,
        >,
    >,
    /// The source pins a full read visits and the histories it loads.
    pub(super) pins: std::sync::Arc<ContextPins>,
}

impl DocumentBounds {
    /// The bounds of the revision `reads` read, with the size of every
    /// retained history its document context loads read from `workspace`.
    pub(super) fn of_reads(
        reads: &mneme_doc::DocumentReads,
        workspace: &mneme_store::Workspace,
    ) -> Result<DocumentBounds, crate::model::UiError> {
        let mut paths = std::collections::BTreeMap::new();
        let mut path_of = std::collections::BTreeMap::new();
        for document in reads.list_documents() {
            if let Some(path) = document.path {
                paths.insert(path.clone(), document.document_id);
                path_of.insert(document.document_id, path);
            }
        }
        let unpinned: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId> =
            reads
                .snapshot()
                .records
                .iter()
                .filter(|record| record.kind == mneme_core::RecordKind::Document)
                .filter_map(|record| mneme_doc::DocumentView::parse(record.clone()).ok())
                .filter(|view| !view.source_is_pinned)
                .map(|view| (view.record.record_id, view.source.source))
                .collect();
        let mut unpinned_readers: std::collections::BTreeMap<
            mneme_core::RecordId,
            std::collections::BTreeSet<mneme_core::RecordId>,
        > = std::collections::BTreeMap::new();
        for (document, source) in &unpinned {
            unpinned_readers
                .entry(*source)
                .or_default()
                .insert(*document);
        }
        Ok(DocumentBounds {
            records: reads.snapshot().records.len(),
            paths: std::sync::Arc::new(paths),
            path_of: std::sync::Arc::new(path_of),
            unpinned: std::sync::Arc::new(unpinned),
            unpinned_readers: std::sync::Arc::new(unpinned_readers),
            pins: std::sync::Arc::new(ContextPins::of_reads(reads, workspace)?),
        })
    }

    /// The bounds after `changes`, or why a full read must decide the later
    /// revision. Only the changed records are read: the record count moves
    /// by the records the delta adds and removes, and the path and source
    /// maps by the changed documents, each copied only when it changes. A
    /// source record leaving the workspace is looked up among the documents
    /// reading it unpinned. A document added with includes is decided by a
    /// full read, and the visited pins and loaded histories follow
    /// [`ContextPins::after`].
    pub(super) fn after(
        &self,
        changes: &mneme_store::RevisionDelta,
        points: &mut super::points::PointReads<'_>,
    ) -> Result<DocumentBounds, String> {
        let is_forgotten = |record: &mneme_store::ManifestRecord| {
            changes.forgotten_identities.contains(&record.record_id)
                || changes
                    .forgotten_revisions
                    .contains(&(record.record_id, record.revision_id))
        };
        let removed = changes
            .removed
            .iter()
            .filter(|record| !is_forgotten(record))
            .count();
        let records = self
            .records
            .checked_sub(removed)
            .and_then(|kept| kept.checked_add(changes.added.len()))
            .ok_or_else(|| {
                "the revision delta does not match the indexed record count".to_owned()
            })?;
        if records > super::CONTEXT_RECORD_BOUND {
            return Err(format!(
                "the revision holds {records} records, beyond the {}-record bound of one document read",
                super::CONTEXT_RECORD_BOUND
            ));
        }
        let (placed, reads) = added_documents(changes, points)?;
        let mut next = self.clone();
        next.records = records;
        next.unpinned_after(changes, reads)?;
        next.pins = ContextPins::after(&self.pins, changes, points)?;
        next.paths_after(changes, placed)?;
        Ok(next)
    }

    /// Move the logical paths past `changes`, given the path each added
    /// document now has; why a full read refuses the later revision when
    /// two current documents share one path.
    fn paths_after(
        &mut self,
        changes: &mneme_store::RevisionDelta,
        placed: Placed,
    ) -> Result<(), String> {
        let mut moved: Placed = changes
            .removed
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::Document)
            .map(|record| (record.record_id, None))
            .collect();
        moved.extend(placed);
        moved.retain(|document, path| self.path_of.get(document) != path.as_ref());
        if moved.is_empty() {
            return Ok(());
        }
        let paths = std::sync::Arc::make_mut(&mut self.paths);
        let path_of = std::sync::Arc::make_mut(&mut self.path_of);
        for document in moved.keys() {
            if let Some(old) = path_of.remove(document) {
                paths.remove(&old);
            }
        }
        for (document, path) in moved {
            let Some(path) = path else {
                continue;
            };
            if paths.insert(path.clone(), document).is_some() {
                return Err("two committed documents share one logical path".to_owned());
            }
            path_of.insert(document, path);
        }
        Ok(())
    }

    /// Move the unpinned sources past `changes`, given the unpinned source
    /// each changed document now reads; why a full read refuses the later
    /// revision when a source record left the workspace while a document
    /// still reads it unpinned.
    fn unpinned_after(
        &mut self,
        changes: &mneme_store::RevisionDelta,
        reads: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId>,
    ) -> Result<(), String> {
        let mut moved: std::collections::BTreeMap<
            mneme_core::RecordId,
            Option<mneme_core::RecordId>,
        > = changes
            .removed
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::Document)
            .map(|record| (record.record_id, None))
            .collect();
        moved.extend(
            reads
                .into_iter()
                .map(|(document, source)| (document, Some(source))),
        );
        moved.retain(|document, source| self.unpinned.get(document) != source.as_ref());
        if !moved.is_empty() {
            let unpinned = std::sync::Arc::make_mut(&mut self.unpinned);
            let readers = std::sync::Arc::make_mut(&mut self.unpinned_readers);
            for (document, source) in moved {
                if let Some(old) = unpinned.remove(&document)
                    && let Some(documents) = readers.get_mut(&old)
                {
                    documents.remove(&document);
                    if documents.is_empty() {
                        readers.remove(&old);
                    }
                }
                if let Some(source) = source {
                    unpinned.insert(document, source);
                    readers.entry(source).or_default().insert(document);
                }
            }
        }
        let added: std::collections::BTreeSet<mneme_core::RecordId> = changes
            .added
            .iter()
            .map(|record| record.record_id)
            .collect();
        let is_read_after_leaving = changes.removed.iter().any(|record| {
            record.kind == mneme_core::RecordKind::SourceRevision
                && !added.contains(&record.record_id)
                && self.unpinned_readers.contains_key(&record.record_id)
        });
        if is_read_after_leaving {
            return Err("a document's unpinned source left the workspace".to_owned());
        }
        Ok(())
    }
}

/// The logical path of each document, `None` for a document without one.
type Placed = std::collections::BTreeMap<mneme_core::RecordId, Option<String>>;

/// The source each document reads unpinned.
type Unpinned = std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId>;

/// The path of each document `changes` adds, and the source each added
/// document reads unpinned; why a full read must decide the later revision
/// when an added document cannot be read, includes other sources, or reads
/// a missing source unpinned.
fn added_documents(
    changes: &mneme_store::RevisionDelta,
    points: &mut super::points::PointReads<'_>,
) -> Result<(Placed, Unpinned), String> {
    let mut placed = std::collections::BTreeMap::new();
    let mut reads = std::collections::BTreeMap::new();
    for record in &changes.added {
        if record.kind != mneme_core::RecordKind::Document {
            continue;
        }
        let Ok(view) = mneme_doc::DocumentView::parse(record.clone()) else {
            return Err("a changed document is not readable".to_owned());
        };
        if !view.includes.is_empty() {
            return Err("a changed document includes other sources".to_owned());
        }
        if !view.source_is_pinned {
            if !matches!(points.current_revision(view.source.source), Ok(Ok(Some(_)))) {
                return Err("a changed document's source is missing".to_owned());
            }
            reads.insert(record.record_id, view.source.source);
        }
        placed.insert(record.record_id, view.path);
    }
    Ok((placed, reads))
}

/// The revision of one visited source pin. A pin of its record's current
/// revision is kept as `Current`, so a later revision of a record changes
/// only the documents whose walk reaches an earlier one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Revision {
    Current,
    At(mneme_core::RevisionId),
}

/// One source pin a full document read visits.
type Pin = (mneme_core::RecordId, Revision);

/// The source pins a full document read visits and the retained histories
/// it loads, kept so a delta refuses what the read's aggregate bounds refuse.
///
/// A full read walks every current document of every scope, its source and
/// each include, through each source's `derived-from` ancestry, visiting each
/// exact `(record, revision)` pin once across all documents, and refuses
/// more visited pins than one document context admits. It loads the
/// retained history of every current source record a visited pin names at
/// an earlier revision, and refuses the read when the loaded history grows
/// past that bound. The pins each document's walk visits are kept with the
/// documents reaching each record, so the documents a changed record or
/// document reaches are walked again by point reads and the visited pins
/// and loaded revisions are counted exactly. A count at the bound is decided
/// by a full read. A walk cut at its bound leaves its pins unknown, so any
/// changed document or source is then decided by a full read.
#[derive(Clone, Debug, Default)]
pub(super) struct ContextPins {
    /// The pins each current document's walk visits.
    of_document: std::collections::BTreeMap<mneme_core::RecordId, std::collections::BTreeSet<Pin>>,
    /// The number of documents whose walk visits each pin.
    visits: std::collections::BTreeMap<Pin, usize>,
    /// The documents whose walk visits some revision of each record.
    readers: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    /// The retained revisions of each record whose history the read loads.
    histories: std::collections::BTreeMap<mneme_core::RecordId, usize>,
    /// The retained revisions the read loads in all.
    pub(super) history: usize,
    /// Some document's walk was cut at its bound.
    is_cut: bool,
}

impl ContextPins {
    /// The pins and histories the read `reads` visits and loads; the size of
    /// each loaded history is read from `workspace`.
    fn of_reads(
        reads: &mneme_doc::DocumentReads,
        workspace: &mneme_store::Workspace,
    ) -> Result<ContextPins, crate::model::UiError> {
        let view = reads.view();
        let mut pins = ContextPins::default();
        for summary in reads.list_documents() {
            let Ok(document) = reads.document(summary.document_id) else {
                continue;
            };
            let mut visited = std::collections::BTreeSet::new();
            for root in std::iter::once(document.source).chain(document.includes.into_values()) {
                if !walk_in(view, root, &mut visited) {
                    pins.is_cut = true;
                }
            }
            pins.set(summary.document_id, Some(visited));
        }
        let loaded: std::collections::BTreeSet<mneme_core::RecordId> = pins
            .visits
            .keys()
            .filter(|(_, revision)| matches!(revision, Revision::At(_)))
            .map(|(record, _)| *record)
            .filter(|record| view.current_source_revision(*record).is_ok())
            .collect();
        if !loaded.is_empty() {
            for (record, revisions) in workspace.record_histories_of(reads.snapshot(), &loaded)? {
                let distinct: std::collections::BTreeSet<mneme_core::RevisionId> = revisions
                    .iter()
                    .map(|revision| revision.revision_id)
                    .collect();
                pins.set_history(record, distinct.len());
            }
        }
        Ok(pins)
    }

    /// The pins and histories after `changes`, shared unchanged when no walk
    /// and no loaded history changed, or why a full read must decide the
    /// later revision.
    ///
    /// Every changed document and every document whose walk reaches a
    /// changed or forgotten source record is walked again. A record's
    /// history is loaded when a visited pin names it at a revision other
    /// than its current one; its size is read again for every changed
    /// record and every record whose visited pins changed. The aggregate
    /// history bound is enforced as the histories are read, before each
    /// further one is requested (see [`ContextPins::history_sizes`] and the
    /// running total of [`super::points::PointReads`]), so a delta never
    /// loads history far past what a full read admits.
    fn after(
        pins: &std::sync::Arc<ContextPins>,
        changes: &mneme_store::RevisionDelta,
        points: &mut super::points::PointReads<'_>,
    ) -> Result<std::sync::Arc<ContextPins>, String> {
        let (documents, sources) = changed_records(changes);
        if documents.is_empty() && sources.is_empty() {
            return Ok(std::sync::Arc::clone(pins));
        }
        if pins.is_cut {
            return Err(
                "a document or source changed while a document's source walk exceeds its bound"
                    .to_owned(),
            );
        }
        let mut walk = documents;
        for source in &sources {
            walk.extend(pins.readers.get(source).into_iter().flatten().copied());
        }
        let mut records = sources;
        let walked = pins.walked_again(walk, points, &mut records)?;
        let mut next = (!walked.is_empty()).then(|| (**pins).clone());
        if let Some(next) = next.as_mut() {
            for (document, visited) in walked {
                next.set(document, visited);
            }
        }
        let sizes = pins.history_sizes(next.as_ref(), records, points)?;
        if !sizes.is_empty() {
            let next = next.get_or_insert_with(|| (**pins).clone());
            for (record, size) in sizes {
                next.set_history(record, size);
            }
        }
        match next {
            Some(next) => next.within_bounds().map(std::sync::Arc::new),
            None => Ok(std::sync::Arc::clone(pins)),
        }
    }

    /// Walk each of `documents` again by point reads; the documents whose
    /// visited pins changed, with their new pins, adding every record their
    /// pins name before or after to `records`.
    fn walked_again(
        &self,
        documents: std::collections::BTreeSet<mneme_core::RecordId>,
        points: &mut super::points::PointReads<'_>,
        records: &mut std::collections::BTreeSet<mneme_core::RecordId>,
    ) -> Result<Walked, String> {
        let mut walked = Vec::new();
        for document in documents {
            let visited = walk_at(points, document)?;
            let before = self.of_document.get(&document);
            if before == visited.as_ref() {
                continue;
            }
            records.extend(before.into_iter().flatten().map(|(record, _)| *record));
            records.extend(visited.iter().flatten().map(|(record, _)| *record));
            walked.push((document, visited));
        }
        Ok(walked)
    }

    /// The history size of each of `records` whose size changed, read under
    /// the pins `next` (or these pins when no walk changed).
    ///
    /// The running total starts from the history of every record not read
    /// again, which the later revision keeps, and grows by each size read,
    /// so it never exceeds the later revision's total. It is checked before
    /// each history is requested: once it reaches the bound a full read
    /// refuses, the delta is refused without loading another history.
    fn history_sizes(
        &self,
        next: Option<&ContextPins>,
        records: std::collections::BTreeSet<mneme_core::RecordId>,
        points: &mut super::points::PointReads<'_>,
    ) -> Result<Vec<(mneme_core::RecordId, usize)>, String> {
        let current = next.unwrap_or(self);
        let mut total = records.iter().fold(self.history, |total, record| {
            total.saturating_sub(self.histories.get(record).copied().unwrap_or_default())
        });
        let mut sizes = Vec::new();
        for record in records {
            let size = if current.reads_history_of(record) {
                if total >= super::CONTEXT_RECORD_BOUND {
                    return Err(history_refusal(total));
                }
                history_size(points, record)?
            } else {
                0
            };
            total = total.saturating_add(size);
            if self.histories.get(&record).copied().unwrap_or_default() != size {
                sizes.push((record, size));
            }
        }
        Ok(sizes)
    }

    /// These pins, or why a full read refuses a revision visiting them.
    fn within_bounds(self) -> Result<ContextPins, String> {
        if self.visits.len() > super::CONTEXT_RECORD_BOUND {
            return Err(format!(
                "a document read visits {} source pins, beyond the {}-pin bound of one document read",
                self.visits.len(),
                super::CONTEXT_RECORD_BOUND
            ));
        }
        if self.history >= super::CONTEXT_RECORD_BOUND {
            return Err(history_refusal(self.history));
        }
        Ok(self)
    }

    /// Replace the pins `document`'s walk visits.
    fn set(
        &mut self,
        document: mneme_core::RecordId,
        visited: Option<std::collections::BTreeSet<Pin>>,
    ) {
        if let Some(before) = self.of_document.remove(&document) {
            for pin in &before {
                if let Some(count) = self.visits.get_mut(pin) {
                    *count = count.saturating_sub(1);
                    if *count == 0 {
                        self.visits.remove(pin);
                    }
                }
                if let Some(readers) = self.readers.get_mut(&pin.0) {
                    readers.remove(&document);
                    if readers.is_empty() {
                        self.readers.remove(&pin.0);
                    }
                }
            }
        }
        let Some(visited) = visited else {
            return;
        };
        for pin in &visited {
            let count = self.visits.entry(*pin).or_default();
            *count = count.saturating_add(1);
            self.readers.entry(pin.0).or_default().insert(document);
        }
        self.of_document.insert(document, visited);
    }

    /// Record the retained revisions the read loads for `record`.
    fn set_history(&mut self, record: mneme_core::RecordId, size: usize) {
        let before = self.histories.remove(&record).unwrap_or_default();
        self.history = self.history.saturating_sub(before);
        if size > 0 {
            self.histories.insert(record, size);
            self.history = self.history.saturating_add(size);
        }
    }

    /// Whether some visited pin names `record` at a revision other than its
    /// current one.
    fn reads_history_of(&self, record: mneme_core::RecordId) -> bool {
        self.visits
            .range((record, Revision::Current)..)
            .take_while(|((visited, _), _)| *visited == record)
            .any(|((_, revision), _)| matches!(revision, Revision::At(_)))
    }
}

/// The documents walked again whose visited pins changed, with their pins
/// now, `None` for a document no longer current.
type Walked = Vec<(
    mneme_core::RecordId,
    Option<std::collections::BTreeSet<Pin>>,
)>;

/// The documents and the source records `changes` touches, a forgotten
/// identity among both, since no read lists it as either.
fn changed_records(
    changes: &mneme_store::RevisionDelta,
) -> (
    std::collections::BTreeSet<mneme_core::RecordId>,
    std::collections::BTreeSet<mneme_core::RecordId>,
) {
    let mut documents = std::collections::BTreeSet::new();
    let mut sources = std::collections::BTreeSet::new();
    let removed = changes
        .removed
        .iter()
        .map(|record| (record.record_id, record.kind));
    let added = changes
        .added
        .iter()
        .map(|record| (record.record_id, record.kind));
    for (record, kind) in removed.chain(added) {
        if kind == mneme_core::RecordKind::Document {
            documents.insert(record);
        } else if kind == mneme_core::RecordKind::SourceRevision {
            sources.insert(record);
        }
    }
    documents.extend(changes.forgotten_identities.iter().copied());
    sources.extend(changes.forgotten_identities.iter().copied());
    sources.extend(
        changes
            .forgotten_revisions
            .iter()
            .map(|(record, _)| *record),
    );
    (documents, sources)
}

/// The retained revisions a full read loads for `record`: none when it is
/// no current source record.
fn history_size(
    points: &mut super::points::PointReads<'_>,
    record: mneme_core::RecordId,
) -> Result<usize, String> {
    match points.current_revision(record) {
        Ok(Ok(Some(_))) => match points.history_size(record) {
            Ok(Ok(size)) => Ok(size),
            Ok(Err(reason)) => Err(reason),
            Err(error) => Err(error.to_string()),
        },
        Ok(Ok(None)) => Ok(0),
        Ok(Err(reason)) => Err(reason),
        Err(error) => Err(error.to_string()),
    }
}

/// Why a full read refuses a revision whose document context loads
/// `history` retained source revisions.
fn history_refusal(history: usize) -> String {
    format!(
        "a document read loads {history} retained source revisions, at the {}-revision history bound of one document read",
        super::CONTEXT_RECORD_BOUND
    )
}

/// Walk `root` through `view` as a full read does, adding the pins it visits
/// to `visited`; false when the walk is cut at its bound.
fn walk_in(
    view: &mneme_memory::View,
    root: mneme_doc::SourcePin,
    visited: &mut std::collections::BTreeSet<Pin>,
) -> bool {
    let mut next = Some((root.source, root.revision));
    let mut steps = 0_usize;
    while let Some((source, revision)) = next {
        let pin = if view.current_source_revision(source).ok() == Some(revision) {
            (source, Revision::Current)
        } else {
            (source, Revision::At(revision))
        };
        if !visited.insert(pin) {
            return true;
        }
        steps = steps.saturating_add(1);
        if steps > super::SOURCE_ANCESTRY_BOUND {
            return false;
        }
        next = view
            .source_at(source, revision)
            .ok()
            .and_then(|parsed| parsed.derived_from)
            .map(|parent| (parent.source(), parent.revision()));
    }
    true
}

/// The pins a full read visits from the current revision of `document`,
/// by point reads, or `None` when it is no current document.
fn walk_at(
    points: &mut super::points::PointReads<'_>,
    document: mneme_core::RecordId,
) -> Result<Option<std::collections::BTreeSet<Pin>>, String> {
    let roots = match points.document_roots(document) {
        Ok(Ok(Some(roots))) => roots,
        Ok(Ok(None)) => return Ok(None),
        Ok(Err(reason)) => return Err(reason),
        Err(error) => return Err(error.to_string()),
    };
    let mut visited = std::collections::BTreeSet::new();
    for root in roots {
        let pins = match points.ancestry(root) {
            Ok(Ok(pins)) => pins,
            Ok(Err(reason)) => return Err(reason),
            Err(error) => return Err(error.to_string()),
        };
        for (source, revision) in pins {
            let current = match points.current_revision(source) {
                Ok(Ok(current)) => current,
                Ok(Err(reason)) => return Err(reason),
                Err(error) => return Err(error.to_string()),
            };
            visited.insert(if current == Some(revision) {
                (source, Revision::Current)
            } else {
                (source, Revision::At(revision))
            });
        }
    }
    Ok(Some(visited))
}
