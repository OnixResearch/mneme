//! Revision-pinned point reads of the notes a delta affects.

/// One note a delta reads again: its document with the source pin resolved,
/// and the source records its bytes are read through.
pub(super) struct PointNote {
    pub(super) view: mneme_doc::DocumentView,
    pub(super) sources: std::collections::BTreeSet<mneme_core::RecordId>,
}

/// What a point read found for one changed document.
pub(super) enum Point {
    Present(Box<PointNote>),
    /// The document is gone or outside the vault's scope.
    Absent,
    /// The document cannot be read this way; the reason the whole catalog is
    /// read again.
    Unknown(String),
}

/// A record a point read looked up.
enum Lookup {
    Present(mneme_core::RecordEnvelope),
    Absent,
    Suppressed,
}

/// Revision-pinned point reads of the documents a delta names and of the
/// sources they read, so a delta reads what changed instead of a snapshot of
/// the whole workspace.
///
/// Each record is read through the engine's verified current-record read,
/// which passes the restore gate and explains a moved barrier. The sources
/// are then read through a memory view holding exactly the records a full
/// document read consults for them, the source, its derivation ancestry and
/// the retained history of any revision pinned behind the current one, with
/// the active suppressions, so each note reads the bytes, or the absence of
/// bytes, a full read would.
///
/// The same reads walk the source pins of any document, of any scope, for
/// the aggregate bounds of a full read (see [`super::bounds`]): the pins a
/// walk visits, and the size of each retained history it loads.
///
/// Every history these reads load is one a full read of the same revision
/// loads too, so the retained revisions they hold in all are a lower bound
/// of the full read's history. Once that total reaches the bound a full
/// read refuses, no further history is requested: the delta is refused and
/// decided by a full read, instead of materializing history past the bound.
pub(super) struct PointReads<'w> {
    workspace: &'w mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
    sequence: u64,
    generation: u64,
    parent: Option<mneme_core::WorkspaceRevisionId>,
    manifest_digest: mneme_core::ContentDigest,
    /// Identities retention forgot as a whole: no read lists them.
    forgotten: &'w std::collections::BTreeSet<mneme_core::RecordId>,
    current: std::collections::BTreeMap<mneme_core::RecordId, Option<mneme_core::RecordEnvelope>>,
    history: std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RevisionId),
        mneme_core::RecordEnvelope,
    >,
    /// The retained revisions of each record whose history was loaded.
    histories: std::collections::BTreeMap<mneme_core::RecordId, usize>,
    /// The retained revisions loaded in all.
    loaded: usize,
}

/// A source revision one walk visited, by exact pin.
pub(super) type VisitedPin = (mneme_core::RecordId, mneme_core::RevisionId);

impl<'w> PointReads<'w> {
    pub(super) fn new(
        workspace: &'w mneme_store::Workspace,
        state: &super::ReadState,
        changes: &'w mneme_store::RevisionDelta,
    ) -> PointReads<'w> {
        PointReads {
            workspace,
            revision: state.revision,
            sequence: state.sequence,
            generation: state.custody.generation,
            parent: changes.to_parent,
            manifest_digest: changes.to_manifest_digest,
            forgotten: &changes.forgotten_identities,
            current: std::collections::BTreeMap::new(),
            history: std::collections::BTreeMap::new(),
            histories: std::collections::BTreeMap::new(),
            loaded: 0,
        }
    }

    /// The current revision of one record.
    fn lookup(&self, record: mneme_core::RecordId) -> Result<Lookup, crate::model::UiError> {
        match self.workspace.current_record(record) {
            Ok(Some(envelope)) => Ok(Lookup::Present(envelope)),
            Ok(None) => Ok(Lookup::Absent),
            // A forgotten identity is listed by no read, as if it were gone.
            Err(mneme_store::Failure::RetentionSuppressed { .. })
                if self.forgotten.contains(&record) =>
            {
                Ok(Lookup::Absent)
            }
            Err(mneme_store::Failure::RetentionSuppressed { .. }) => Ok(Lookup::Suppressed),
            Err(failure) => Err(failure.into()),
        }
    }

    /// The current revision of one source record, read once.
    fn source(
        &mut self,
        record: mneme_core::RecordId,
    ) -> Result<Result<Option<mneme_core::RecordEnvelope>, String>, crate::model::UiError> {
        if let Some(known) = self.current.get(&record) {
            return Ok(Ok(known.clone()));
        }
        let found = match self.lookup(record)? {
            Lookup::Present(envelope) => Some(envelope),
            Lookup::Absent => None,
            Lookup::Suppressed => {
                return Ok(Err("a changed note reads a suppressed source".to_owned()));
            }
        };
        self.current.insert(record, found.clone());
        Ok(Ok(found))
    }

    /// The current revision of one record when it is a source revision, as
    /// a full document read resolves sources: any other record reads as
    /// absent.
    pub(super) fn current_revision(
        &mut self,
        record: mneme_core::RecordId,
    ) -> Result<Result<Option<mneme_core::RevisionId>, String>, crate::model::UiError> {
        Ok(self.source(record)?.map(|found| {
            found
                .filter(|source| source.kind == mneme_core::RecordKind::SourceRevision)
                .map(|source| source.revision_id)
        }))
    }

    /// The retained revisions a full document read loads for current source
    /// record `record`, its history read once.
    pub(super) fn history_size(
        &mut self,
        record: mneme_core::RecordId,
    ) -> Result<Result<usize, String>, crate::model::UiError> {
        let current = match self.source(record)? {
            Ok(Some(current)) if current.kind == mneme_core::RecordKind::SourceRevision => current,
            Ok(_) => return Ok(Err("a source whose history is read is missing".to_owned())),
            Err(reason) => return Ok(Err(reason)),
        };
        if let Err(reason) = self.load_history(&current)? {
            return Ok(Err(reason));
        }
        Ok(Ok(self.histories.get(&record).copied().unwrap_or_default()))
    }

    /// The source pins a full document read starts from for one current
    /// document of any scope, its source resolved when it reads the current
    /// revision, then its includes; `None` when no such document is current.
    pub(super) fn document_roots(
        &mut self,
        document: mneme_core::RecordId,
    ) -> Result<Result<Option<Vec<mneme_doc::SourcePin>>, String>, crate::model::UiError> {
        let envelope = match self.lookup(document)? {
            Lookup::Present(envelope) if envelope.kind == mneme_core::RecordKind::Document => {
                envelope
            }
            Lookup::Present(_) | Lookup::Absent => return Ok(Ok(None)),
            Lookup::Suppressed => {
                return Ok(Err("a document is suppressed by retention".to_owned()));
            }
        };
        let Ok(view) = mneme_doc::DocumentView::parse(envelope) else {
            return Ok(Err("a document is not readable".to_owned()));
        };
        let mut source = view.source;
        if !view.source_is_pinned {
            match self.current_revision(source.source)? {
                Ok(Some(revision)) => source.revision = revision,
                Ok(None) => return Ok(Err("a document's source is missing".to_owned())),
                Err(reason) => return Ok(Err(reason)),
            }
        }
        Ok(Ok(Some(
            std::iter::once(source)
                .chain(view.includes.into_values())
                .collect(),
        )))
    }

    /// Read one changed document.
    pub(super) fn document(
        &mut self,
        document: mneme_core::RecordId,
        scope: &mneme_core::ScopeId,
    ) -> Result<Point, crate::model::UiError> {
        let envelope = match self.lookup(document)? {
            Lookup::Present(envelope) => envelope,
            Lookup::Absent => return Ok(Point::Absent),
            Lookup::Suppressed => {
                return Ok(Point::Unknown(
                    "a changed note is suppressed by retention".to_owned(),
                ));
            }
        };
        let Ok(mut view) = mneme_doc::DocumentView::parse(envelope) else {
            return Ok(Point::Unknown(
                "a changed record is not a readable document".to_owned(),
            ));
        };
        if view.record.scope != *scope {
            return Ok(Point::Absent);
        }
        if !view.source_is_pinned {
            match self.source(view.source.source)? {
                Ok(Some(source)) if source.kind == mneme_core::RecordKind::SourceRevision => {
                    view.source.revision = source.revision_id;
                    view.source_is_pinned = true;
                }
                Ok(_) => {
                    return Ok(Point::Unknown(
                        "a changed note's source is missing".to_owned(),
                    ));
                }
                Err(reason) => return Ok(Point::Unknown(reason)),
            }
        }
        match self.ancestry(view.source)? {
            Ok(pins) => Ok(Point::Present(Box::new(PointNote {
                view,
                sources: pins.into_iter().map(|(source, _)| source).collect(),
            }))),
            Err(reason) => Ok(Point::Unknown(reason)),
        }
    }

    /// Load the source `pin` names, its derivation ancestry and the retained
    /// history of every revision pinned behind its record's current one, as
    /// a full document read loads them; the exact pins visited. A pin whose
    /// record is not a current source revision is visited and not followed,
    /// as a full read does.
    pub(super) fn ancestry(
        &mut self,
        pin: mneme_doc::SourcePin,
    ) -> Result<Result<std::collections::BTreeSet<VisitedPin>, String>, crate::model::UiError> {
        let mut visited = std::collections::BTreeSet::new();
        let mut pending = vec![(pin.source, pin.revision)];
        while let Some((source, revision)) = pending.pop() {
            if !visited.insert((source, revision)) {
                continue;
            }
            if visited.len() > super::SOURCE_ANCESTRY_BOUND {
                return Ok(Err(
                    "a changed document's source ancestry exceeds its bound".to_owned(),
                ));
            }
            let current = match self.source(source)? {
                Ok(Some(current)) if current.kind == mneme_core::RecordKind::SourceRevision => {
                    current
                }
                Ok(_) => continue,
                Err(reason) => return Ok(Err(reason)),
            };
            let pinned = if current.revision_id == revision {
                Some(current)
            } else {
                if let Err(reason) = self.load_history(&current)? {
                    return Ok(Err(reason));
                }
                self.history.get(&(source, revision)).cloned()
            };
            if let Some(parent) = pinned
                .and_then(|record| mneme_memory::SourceView::parse(record).ok())
                .and_then(|parsed| parsed.derived_from)
            {
                pending.push((parent.source(), parent.revision()));
            }
        }
        Ok(Ok(visited))
    }

    /// Load the retained history of one source record, once, and count its
    /// retained revisions; why a full read must decide the revision when the
    /// histories loaded so far already reach the bound of one document read.
    fn load_history(
        &mut self,
        current: &mneme_core::RecordEnvelope,
    ) -> Result<Result<(), String>, crate::model::UiError> {
        if self.histories.contains_key(&current.record_id) {
            return Ok(Ok(()));
        }
        if self.loaded >= super::CONTEXT_RECORD_BOUND {
            return Ok(Err(format!(
                "the point reads loaded {} retained source revisions, at the {}-revision history bound of one document read",
                self.loaded,
                super::CONTEXT_RECORD_BOUND
            )));
        }
        let snapshot = self.snapshot(vec![current.clone()]);
        let loaded = self.workspace.record_histories_of(
            &snapshot,
            &std::collections::BTreeSet::from([current.record_id]),
        )?;
        let mut revisions = std::collections::BTreeSet::new();
        for record in loaded.into_values().flatten() {
            revisions.insert(record.revision_id);
            self.history
                .insert((record.record_id, record.revision_id), record);
        }
        self.histories.insert(current.record_id, revisions.len());
        self.loaded = self.loaded.saturating_add(revisions.len());
        Ok(Ok(()))
    }

    /// A snapshot of the read revision holding `records`.
    fn snapshot(&self, records: Vec<mneme_core::RecordEnvelope>) -> mneme_store::Snapshot {
        let mut index = mneme_core::SnapshotIndex::new();
        for record in &records {
            index.insert(record.record_id, record.kind, record.revision_id);
        }
        mneme_store::Snapshot {
            revision: self.revision,
            sequence: self.sequence,
            parent: self.parent,
            manifest_digest: self.manifest_digest,
            eligibility_generation: self.generation,
            records,
            index,
        }
    }

    /// The retained source bytes of every note read, as a full read lists
    /// them: `None` when retention or availability withholds them.
    pub(super) fn sources(
        self,
        notes: &[PointNote],
        suppressions: &[mneme_store::RetentionSuppression],
    ) -> Vec<mneme_doc::DocumentSource> {
        let records: Vec<mneme_core::RecordEnvelope> =
            self.current.values().flatten().cloned().collect();
        let view = mneme_memory::View::with_retention(
            self.snapshot(records),
            self.workspace.root(),
            self.history,
            std::collections::BTreeMap::from([(self.revision, self.sequence)]),
            suppressions.to_vec(),
        )
        .with_access(mneme_memory::Access::Operator);
        notes
            .iter()
            .map(|note| mneme_doc::DocumentSource {
                document_id: note.view.record.record_id,
                scope: note.view.record.scope.clone(),
                title: note.view.title.clone(),
                path: note.view.path.clone(),
                source: retained_bytes(&view, note.view.source),
            })
            .collect()
    }
}

/// The retained bytes of one pinned source revision, or `None` when they are
/// pruned, erased, inaccessible, corrupt or unresolvable.
fn retained_bytes(view: &mneme_memory::View, pin: mneme_doc::SourcePin) -> Option<Vec<u8>> {
    let source = view.source_at(pin.source, pin.revision).ok()?;
    match view.source_status_for(&source).ok()? {
        mneme_memory::SourceStatus::Retained(bytes) => Some(bytes),
        mneme_memory::SourceStatus::Pruned
        | mneme_memory::SourceStatus::Erased
        | mneme_memory::SourceStatus::Inaccessible(_)
        | mneme_memory::SourceStatus::Corrupt(_) => None,
    }
}
