//! The note catalog adapter: the note index a vault serves, kept up to
//! date from the records later commits changed by point reads of the notes
//! they affect, or read again whole when a delta cannot be shown to give
//! the index and the refusals a full read gives.

mod bounds;
mod media;
mod points;
#[cfg(test)]
mod tests;

impl super::Vault {
    /// Read every authorized note of the current revision in one storage read.
    ///
    /// One engine session pins one committed snapshot, so every note in the
    /// catalog and the catalog's labels describe that revision. The scope filter
    /// runs before any source is read, and a forgotten note never reaches the
    /// catalog.
    pub fn catalog(&self) -> Result<mneme_notes::ports::Catalog, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        let suppressions = workspace.active_suppressions()?;
        let drafts = crate::model::views::persistence::DraftStore::new(&self.root);
        self.catalog_from(&mut workspace, &reads, &suppressions, &drafts)
            .map(|(catalog, _)| catalog)
    }

    /// Index every authorized note of the current revision. The index this
    /// vault served last is reused or updated from the records later commits
    /// changed; see [`Vault::refresh_index`].
    pub fn index(&self) -> Result<mneme_notes::vault::NoteIndex, crate::model::UiError> {
        self.refresh_index().map(|(index, _)| index)
    }

    /// Index every authorized note of the current revision and say how.
    ///
    /// Every path, a reuse of the cached index included, first reads the head
    /// revision through the engine's restore gate: a workspace whose restore
    /// is pending refuses with the engine's denial, and the cached index is
    /// discarded rather than served.
    ///
    /// The index this vault served last is returned again when the revision
    /// and the custody state (erasure generation, active suppressions and the
    /// scope's key-puncture barriers) are unchanged; only draft flags are
    /// read again. When only the revision moved, the records that differ
    /// between the two revisions name the notes to read again: changed
    /// documents, every note reading a changed source or its ancestry, and
    /// the notes whose recognized media text a changed record may change.
    /// Those notes are read by revision-pinned point reads, not a snapshot
    /// of the whole workspace. Any custody change, a changed retention
    /// directive, a missing cache or a refused delta reads the whole catalog
    /// again, so a forgotten note never survives in the cache.
    ///
    /// The result is checked against the workspace under the engine's
    /// eligibility guard, on a handle opened under the guard so it reads the
    /// restore marker as it stands then, right before it is cached, and
    /// checked once more on another fresh handle after it is cached and
    /// before it is returned: when a commit, barrier, restore or custody
    /// change moved the workspace during the read or its publication,
    /// everything the attempt read is withdrawn and discarded and the read
    /// starts again from fresh reads, up to a bound, after which the read is
    /// refused as a conflict.
    ///
    /// Every failure [`withholds_index`] names discards the cached index too,
    /// so nothing this vault served before is served again until a read
    /// succeeds.
    pub fn refresh_index(
        &self,
    ) -> Result<(mneme_notes::vault::NoteIndex, super::IndexRefresh), crate::model::UiError> {
        let mut moved = String::new();
        for _ in 0..INDEX_REFRESH_ATTEMPTS {
            match self.refresh_once() {
                Ok(Attempt::Served(index, refresh)) => return Ok((index, refresh)),
                Ok(Attempt::Moved(reason)) => moved = reason,
                Err(error) if is_moved(&error) => moved = error.to_string(),
                Err(error) => {
                    if withholds_index(&error) {
                        self.forget_cached_index();
                    }
                    return Err(error);
                }
            }
        }
        self.forget_cached_index();
        Err(crate::model::UiError::Conflict(format!(
            "the workspace kept changing while the note index was read ({moved}); read it again"
        )))
    }

    /// Read every authorized note of `reads` into one catalog, with the
    /// recognized-text view it was read through when a note references media.
    fn catalog_from(
        &self,
        workspace: &mut mneme_store::Workspace,
        reads: &mneme_doc::DocumentReads,
        suppressions: &[mneme_store::RetentionSuppression],
        drafts: &crate::model::views::persistence::DraftStore,
    ) -> Result<(mneme_notes::ports::Catalog, Option<mneme_memory::View>), crate::model::UiError>
    {
        let sources = reads.list_sources_in(&self.scope);
        let view = sources
            .iter()
            .any(references_media)
            .then(|| crate::model::media::recognition_view(workspace, reads))
            .transpose()?;
        let notes = catalog_entries(sources, suppressions, drafts, view.as_ref(), &self.scope);
        Ok((
            mneme_notes::ports::Catalog {
                key: catalog_key(reads, &self.scope),
                notes,
            },
            view,
        ))
    }
}

/// Reads of the note index attempted before a workspace that keeps moving
/// under them is reported as a conflict.
const INDEX_REFRESH_ATTEMPTS: usize = 4;

/// Draft-root entries listed before draft flags fall back to one check per
/// indexed note.
const DRAFT_INVENTORY_BOUND: usize = 16_384;

/// Source revisions followed through one note's derivation ancestry.
const SOURCE_ANCESTRY_BOUND: usize = 256;

/// Records one document read holds at most. A full read refuses a revision
/// holding more (`mneme_doc`'s document context bound), so a delta refuses
/// it too and the full read reports it.
const CONTEXT_RECORD_BOUND: usize = 1_000_000;

/// Processed derivatives followed from a segment's media toward its capture,
/// as the engine maps a segment's location onto its capture.
const MEDIA_TRANSFORM_STEPS: usize = 64;

#[cfg(test)]
thread_local! {
    /// Whole-workspace reads index refreshes made on this thread.
    static WHOLE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Work a test lands between a publication's check and its caching.
    static BEFORE_CACHING: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        std::cell::RefCell::new(None);
}

/// Record one whole-workspace read made by an index refresh, so a test can
/// prove the delta path makes none.
fn count_whole_read() {
    #[cfg(test)]
    WHOLE_READS.with(|reads| reads.set(reads.get().saturating_add(1)));
}

/// Run the work a test landed between a publication's check and its caching.
fn before_caching() {
    #[cfg(test)]
    if let Some(work) = BEFORE_CACHING.with(|hook| hook.borrow_mut().take()) {
        work();
    }
}

/// The index a vault and its clones served last.
#[derive(Default)]
pub(super) struct IndexSlot {
    cached: Option<std::sync::Arc<CachedIndex>>,
}

/// The lock every sample of the draft store a read takes is taken under, and
/// the number of the last sample. A read holds the lock from the moment its
/// sample is numbered until the sample is complete, so samples are taken one
/// at a time and numbered in the order they observed the draft store: of two
/// samples, the one numbered later never saw an older draft store.
#[derive(Default)]
pub(super) struct DraftSampler {
    taken: std::sync::Mutex<u64>,
}

/// One served note index with the committed and custody state it was
/// authorized under and the sources each of its notes was read from.
struct CachedIndex {
    index: mneme_notes::vault::NoteIndex,
    /// The committed sequence of the indexed revision.
    sequence: u64,
    /// The number of the draft observation the index's draft flags come
    /// from: of two indexes of one revision, the later observation wins.
    observed: u64,
    custody: Custody,
    sources: std::sync::Arc<SourceReaders>,
    media: std::sync::Arc<media::MediaReaders>,
    bounds: bounds::DocumentBounds,
}

impl CachedIndex {
    /// Publication order: a later erasure generation, then a later commit,
    /// then a later draft observation. An index read earlier never replaces
    /// one read later, including one whose draft flags were sampled later at
    /// the same revision.
    fn order(&self) -> (u64, u64, u64) {
        (self.custody.generation, self.sequence, self.observed)
    }
}

/// The retention and custody state content is served under. A cached index
/// is reused only while all of it is unchanged:
/// - the erasure generation, which every barrier advances;
/// - the digest of the active suppressions, which every forget, withdrawal
///   and applied retention ledger changes;
/// - the key-puncture barriers of the vault's scope, which a portable
///   retention bundle can apply without advancing the generation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Custody {
    generation: u64,
    suppressions: mneme_core::ContentDigest,
    punctures: Vec<mneme_store::KeyPunctureBarrier>,
}

/// The committed state one refresh attempt reads.
struct ReadState {
    revision: mneme_core::WorkspaceRevisionId,
    sequence: u64,
    custody: Custody,
}

impl ReadState {
    /// Read the head revision through the engine's restore gate, so a
    /// workspace whose restore is pending refuses with the engine's denial
    /// before any cached content is considered, and the custody state.
    fn read(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
    ) -> Result<ReadState, crate::model::UiError> {
        let sequence = workspace.current_sequence()?;
        let revision = workspace.revision_at_sequence(sequence)?.ok_or_else(|| {
            crate::model::UiError::State("the head revision is missing from the ledger".to_owned())
        })?;
        let custody = Custody {
            generation: workspace.eligibility_generation()?,
            suppressions: workspace.suppression_state_digest()?,
            punctures: workspace.key_puncture_barriers(scope)?,
        };
        Ok(ReadState {
            revision,
            sequence,
            custody,
        })
    }

    fn key(&self, scope: &mneme_core::ScopeId) -> mneme_notes::ports::CatalogKey {
        mneme_notes::ports::CatalogKey {
            revision: self.revision,
            generation: self.custody.generation,
            scope: scope.clone(),
        }
    }
}

/// The source records each indexed note's bytes were read through, its own
/// source and that source's derivation ancestry, and the notes reading each
/// source, so a changed source schedules every note that reads it.
///
/// Ancestry is followed by exact `(record, revision)` pin to a bound. A note
/// whose ancestry was not followed to its end is recorded as incomplete: the
/// sources it reads are then unknown, so no source change may be applied as
/// a delta while any indexed note is incomplete.
#[derive(Clone, Debug, Default)]
struct SourceReaders {
    of_note: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    of_source: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    incomplete: std::collections::BTreeSet<mneme_core::RecordId>,
}

impl SourceReaders {
    /// The notes reading `source`.
    fn readers(
        &self,
        source: mneme_core::RecordId,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        self.of_source.get(&source).cloned().unwrap_or_default()
    }

    fn set(
        &mut self,
        note: mneme_core::RecordId,
        sources: std::collections::BTreeSet<mneme_core::RecordId>,
    ) {
        self.remove(note);
        for source in &sources {
            self.of_source.entry(*source).or_default().insert(note);
        }
        if !sources.is_empty() {
            self.of_note.insert(note, sources);
        }
    }

    fn remove(&mut self, note: mneme_core::RecordId) {
        self.incomplete.remove(&note);
        let Some(sources) = self.of_note.remove(&note) else {
            return;
        };
        for source in sources {
            if let Some(readers) = self.of_source.get_mut(&source) {
                readers.remove(&note);
                if readers.is_empty() {
                    self.of_source.remove(&source);
                }
            }
        }
    }

    /// The readers of every note a full read listed.
    fn of_reads(
        reads: &mneme_doc::DocumentReads,
        catalog: &mneme_notes::ports::Catalog,
    ) -> SourceReaders {
        let mut readers = SourceReaders::default();
        for note in &catalog.notes {
            if let Ok(view) = reads.document(note.document) {
                let ancestry = ancestry_in(reads.view(), view.source);
                readers.set(note.document, ancestry.sources);
                if !ancestry.is_complete {
                    readers.incomplete.insert(note.document);
                }
            }
        }
        readers
    }
}

/// The source records one note's bytes are read through.
struct Ancestry {
    sources: std::collections::BTreeSet<mneme_core::RecordId>,
    /// The ancestry was followed to its end, not cut at the bound.
    is_complete: bool,
}

/// The source records `pin` is read through: its source and every source it
/// was derived from, as far as `view` holds them. The walk visits each exact
/// `(record, revision)` pin once, so a record pinned at two revisions is
/// followed through both, and stops at the bound with the ancestry marked
/// incomplete rather than returning part of it as the whole.
fn ancestry_in(view: &mneme_memory::View, pin: mneme_doc::SourcePin) -> Ancestry {
    let mut sources = std::collections::BTreeSet::new();
    let mut visited = std::collections::BTreeSet::new();
    let mut next = Some((pin.source, pin.revision));
    while let Some((source, revision)) = next {
        if !visited.insert((source, revision)) {
            return Ancestry {
                sources,
                is_complete: true,
            };
        }
        if visited.len() > SOURCE_ANCESTRY_BOUND {
            return Ancestry {
                sources,
                is_complete: false,
            };
        }
        sources.insert(source);
        next = view
            .source_at(source, revision)
            .ok()
            .and_then(|parsed| parsed.derived_from)
            .map(|parent| (parent.source(), parent.revision()));
    }
    Ancestry {
        sources,
        is_complete: true,
    }
}

/// One refresh attempt's outcome.
enum Attempt {
    Served(mneme_notes::vault::NoteIndex, super::IndexRefresh),
    /// The workspace moved under the attempt; everything it read is discarded.
    Moved(String),
}

/// What one attempt read before it is checked against the workspace.
enum Read {
    Candidate(Box<CachedIndex>, super::IndexRefresh),
    Moved(String),
}

fn candidate(cached: CachedIndex, refresh: super::IndexRefresh) -> Read {
    Read::Candidate(Box::new(cached), refresh)
}

/// Whether an error says the workspace moved under a read: a commit or an
/// erasure barrier landed between two of its reads, as the engine reports it
/// or as the recognized-text read of a full catalog reports it. The read is
/// discarded and started again.
fn is_moved(error: &crate::model::UiError) -> bool {
    let failure = match error {
        crate::model::UiError::Store(failure)
        | crate::model::UiError::Document(mneme_doc::DocumentError::Store(failure))
        | crate::model::UiError::Engine(mneme_memory::EvidenceError::Store(failure))
        | crate::model::UiError::Document(mneme_doc::DocumentError::Engine(
            mneme_memory::EvidenceError::Store(failure),
        )) => failure,
        crate::model::UiError::Conflict(_) => return true,
        crate::model::UiError::Engine(_)
        | crate::model::UiError::Document(_)
        | crate::model::UiError::State(_)
        | crate::model::UiError::Denied
        | crate::model::UiError::Io(_)
        | crate::model::UiError::Json(_) => return false,
    };
    is_moved_failure(failure)
}

fn is_moved_failure(failure: &mneme_store::Failure) -> bool {
    matches!(
        failure,
        mneme_store::Failure::BarrierAdvanced { .. } | mneme_store::Failure::StaleBase { .. }
    )
}

/// Whether a failed note index read means no index served before may be
/// used any more: the engine refuses to serve the vault's content (a pending
/// restore, a moved erasure barrier, a suppression, a cryptographic erasure,
/// a missing retention participant, a denied scope), cannot vouch for it (a
/// missing, corrupt or mismatched blob or ledger), a full document read
/// refuses the committed state (a retained history beyond the engine's
/// bound included), or the workspace kept moving under every attempt.
/// Every holder of an earlier index, the vault's cache and the
/// shell's installed index alike, drops it on such a failure; any other
/// failure (I/O, a malformed draft) leaves the last served index current.
pub fn withholds_index(error: &crate::model::UiError) -> bool {
    let failure = match error {
        crate::model::UiError::Denied | crate::model::UiError::Conflict(_) => return true,
        crate::model::UiError::Store(failure)
        | crate::model::UiError::Document(mneme_doc::DocumentError::Store(failure))
        | crate::model::UiError::Engine(mneme_memory::EvidenceError::Store(failure))
        | crate::model::UiError::Document(mneme_doc::DocumentError::Engine(
            mneme_memory::EvidenceError::Store(failure),
        )) => failure,
        crate::model::UiError::Document(
            mneme_doc::DocumentError::Conflict(_)
            | mneme_doc::DocumentError::Invalid(_)
            | mneme_doc::DocumentError::Missing(_),
        ) => return true,
        crate::model::UiError::Engine(_)
        | crate::model::UiError::Document(_)
        | crate::model::UiError::State(_)
        | crate::model::UiError::Io(_)
        | crate::model::UiError::Json(_) => return false,
    };
    matches!(
        failure,
        mneme_store::Failure::BarrierAdvanced { .. }
            | mneme_store::Failure::RetentionSuppressed { .. }
            | mneme_store::Failure::MissingRetentionState { .. }
            | mneme_store::Failure::MissingRetentionParticipant { .. }
            | mneme_store::Failure::CryptographicallyErased { .. }
            | mneme_store::Failure::ScopeMismatch { .. }
            | mneme_store::Failure::MissingBlob { .. }
            | mneme_store::Failure::CorruptBlob { .. }
            | mneme_store::Failure::MissingSource { .. }
            | mneme_store::Failure::SourceLengthMismatch { .. }
            | mneme_store::Failure::Integrity { .. }
            | mneme_store::Failure::HistoryLimitExceeded
    )
}

impl super::Vault {
    /// The index this vault served last, without holding the lock past the
    /// pointer copy.
    fn cached_index(&self) -> Option<std::sync::Arc<CachedIndex>> {
        self.index_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cached
            .clone()
    }

    fn forget_cached_index(&self) {
        self.index_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cached = None;
    }

    /// Take one numbered sample of the draft store: `sample` runs under the
    /// vault's draft lock, shared by its clones, which is held from the
    /// moment the sample is numbered until `sample` returns. Samples are
    /// therefore taken one at a time, and a later number always belongs to
    /// a sample that observed the draft store later.
    fn sample_drafts<T>(&self, sample: impl FnOnce() -> T) -> (u64, T) {
        let mut taken = self
            .draft_samples
            .taken
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *taken = taken.saturating_add(1);
        let number = *taken;
        let sampled = sample();
        drop(taken);
        (number, sampled)
    }

    /// Cache `cached` unless the slot holds an index read later.
    fn cache_index(&self, cached: &std::sync::Arc<CachedIndex>) {
        let mut slot = self
            .index_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot
            .cached
            .as_ref()
            .is_none_or(|existing| existing.order() < cached.order())
        {
            slot.cached = Some(std::sync::Arc::clone(cached));
        }
    }

    /// Withdraw `cached` from the slot when it is still the one cached.
    fn withdraw_index(&self, cached: &std::sync::Arc<CachedIndex>) {
        let mut slot = self
            .index_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if slot
            .cached
            .as_ref()
            .is_some_and(|existing| std::sync::Arc::ptr_eq(existing, cached))
        {
            slot.cached = None;
        }
    }

    /// One attempt: read, then check and publish.
    fn refresh_once(&self) -> Result<Attempt, crate::model::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        let state = ReadState::read(&workspace, &self.scope)?;
        let drafts = crate::model::views::persistence::DraftStore::new(&self.root);
        let read = match self.cached_index() {
            None => self.rebuild(
                &mut workspace,
                &state,
                &drafts,
                "no index was cached".to_owned(),
            )?,
            Some(cached) => self.advance(&mut workspace, &state, &drafts, &cached)?,
        };
        match read {
            Read::Candidate(cached, refresh) => self.publish(&workspace, *cached, refresh),
            Read::Moved(reason) => Ok(Attempt::Moved(reason)),
        }
    }

    /// Check a read index against the workspace and cache it.
    ///
    /// The eligibility guard is taken first, on the handle the index was read
    /// through: no barrier commit, which takes the exclusive workspace lock,
    /// can land while it is held. Only then is the checking handle opened, so
    /// the restore marker it reads at open is the one standing under the
    /// guard, not one read before it. Through that handle the head revision,
    /// read through the restore gate, and the live custody state (erasure
    /// generation, active-suppression digest and the scope's key-puncture
    /// barriers) must still be the ones the index was read under.
    ///
    /// In the pinned `mneme-core@0819287` the other writers that change what
    /// may be served take that exclusive lock too: marking a restore pending
    /// (`Workspace::open_restored`), merging portable retention
    /// (`merge_portable_retention`, from portable ingest) and applying a key
    /// puncture with its barrier. Each waits until the guard is dropped, so
    /// none lands between the check and the return. An ordinary commit
    /// takes the lock shared and can land under the guard, so after the
    /// index is cached, one more handle is opened, which reads the restore
    /// marker anew, and the state is read again before the index is
    /// returned: when any of it moved, the index is withdrawn from the cache
    /// and discarded, or the engine's denial is returned. A writer landing
    /// after the guard is dropped changes a token the next read compares,
    /// so the cached index is not reused.
    ///
    /// The index replaces the cached one only when it is newer, so a slower
    /// concurrent read never overwrites a newer index or newer draft flags.
    fn publish(
        &self,
        reader: &mneme_store::Workspace,
        cached: CachedIndex,
        refresh: super::IndexRefresh,
    ) -> Result<Attempt, crate::model::UiError> {
        let _guard = match reader.eligibility_guard(cached.custody.generation) {
            Ok(guard) => guard,
            Err(failure) if is_moved_failure(&failure) => {
                return Ok(Attempt::Moved(failure.to_string()));
            }
            Err(failure) => return Err(failure.into()),
        };
        let checked = self.open_workspace_handle()?;
        if let Some(moved) = self.moved_since(&checked, &cached)? {
            return Ok(Attempt::Moved(moved));
        }
        before_caching();
        let cached = std::sync::Arc::new(cached);
        self.cache_index(&cached);
        let rechecked = self
            .open_workspace_handle()
            .and_then(|handle| self.moved_since(&handle, &cached));
        match rechecked {
            Ok(None) => Ok(Attempt::Served(cached.index.clone(), refresh)),
            Ok(Some(moved)) => {
                self.withdraw_index(&cached);
                Ok(Attempt::Moved(moved))
            }
            Err(error) => {
                self.withdraw_index(&cached);
                Err(error)
            }
        }
    }

    /// Why `cached` no longer describes the workspace `handle` reads, if it
    /// moved: the head revision through the restore gate, which returns the
    /// engine's denial when a restore is pending, and the custody state.
    fn moved_since(
        &self,
        handle: &mneme_store::Workspace,
        cached: &CachedIndex,
    ) -> Result<Option<String>, crate::model::UiError> {
        let current = ReadState::read(handle, &self.scope)?;
        if current.revision != cached.index.key().revision {
            return Ok(Some(
                "a commit landed while the note index was read".to_owned(),
            ));
        }
        if current.custody != cached.custody {
            return Ok(Some(
                "the retention state changed while the note index was read".to_owned(),
            ));
        }
        Ok(None)
    }

    /// Read every authorized note of the current revision again.
    fn rebuild(
        &self,
        workspace: &mut mneme_store::Workspace,
        state: &ReadState,
        drafts: &crate::model::views::persistence::DraftStore,
        reason: String,
    ) -> Result<Read, crate::model::UiError> {
        count_whole_read();
        let reads = mneme_doc::Documents::new(workspace).current_reads()?;
        if reads.revision() != state.revision
            || reads.eligibility_generation() != state.custody.generation
        {
            return Ok(Read::Moved(
                "a commit landed while every note was read".to_owned(),
            ));
        }
        let suppressions = workspace.active_suppressions()?;
        let (observed, read) =
            self.sample_drafts(|| self.catalog_from(workspace, &reads, &suppressions, drafts));
        let (catalog, recognition) = read?;
        let sources = SourceReaders::of_reads(&reads, &catalog);
        let media = match &recognition {
            Some(view) => media::MediaReaders::of_view(view, true),
            None => media::MediaReaders::of_view(reads.view(), false),
        };
        let bounds = bounds::DocumentBounds::of_reads(&reads, workspace)?;
        Ok(candidate(
            CachedIndex {
                index: mneme_notes::vault::NoteIndex::build(catalog),
                sequence: state.sequence,
                observed,
                custody: state.custody.clone(),
                sources: std::sync::Arc::new(sources),
                media: std::sync::Arc::new(media),
                bounds,
            },
            super::IndexRefresh::Rebuilt(reason),
        ))
    }

    /// Reuse or update the cached index, or read every note again when it
    /// cannot be.
    fn advance(
        &self,
        workspace: &mut mneme_store::Workspace,
        state: &ReadState,
        drafts: &crate::model::views::persistence::DraftStore,
        cached: &CachedIndex,
    ) -> Result<Read, crate::model::UiError> {
        let base = cached.index.key().clone();
        if base.scope != self.scope {
            return self.rebuild(
                workspace,
                state,
                drafts,
                "the cached index describes another scope".to_owned(),
            );
        }
        if cached.custody.generation != state.custody.generation {
            let reason = format!(
                "the erasure generation moved from {} to {}",
                cached.custody.generation, state.custody.generation
            );
            return self.rebuild(workspace, state, drafts, reason);
        }
        if cached.custody != state.custody {
            return self.rebuild(
                workspace,
                state,
                drafts,
                "the retention or key custody state changed".to_owned(),
            );
        }
        // Also the restore gate of this path: a pending restore refuses here.
        let changes =
            match workspace.revision_delta(base.revision, state.revision, Some(base.generation)) {
                Ok(changes) => changes,
                Err(failure) if is_moved_failure(&failure) => {
                    return Ok(Read::Moved(failure.to_string()));
                }
                Err(failure @ mneme_store::Failure::MissingRetentionState { .. }) => {
                    return Err(failure.into());
                }
                Err(failure) => {
                    let reason = format!("the revision delta is unavailable: {failure}");
                    return self.rebuild(workspace, state, drafts, reason);
                }
            };
        if changes.to_revision != state.revision
            || changes.eligibility_generation != state.custody.generation
        {
            return Ok(Read::Moved(
                "the revision delta describes another state".to_owned(),
            ));
        }
        if changes.from_sequence == changes.to_sequence {
            return self.redrafted(workspace, state, drafts, cached);
        }
        self.updated(workspace, state, drafts, cached, &changes)
    }

    /// The cached index of the current revision with the draft flags the
    /// draft store holds now.
    fn redrafted(
        &self,
        workspace: &mut mneme_store::Workspace,
        state: &ReadState,
        drafts: &crate::model::views::persistence::DraftStore,
        cached: &CachedIndex,
    ) -> Result<Read, crate::model::UiError> {
        let (observed, flags) = self.sample_drafts(|| {
            draft_changes(&cached.index, &std::collections::BTreeSet::new(), drafts)
        });
        let index = if flags.is_empty() {
            cached.index.clone()
        } else {
            let key = cached.index.key().clone();
            let delta = mneme_notes::ports::CatalogDelta {
                from: key.clone(),
                key,
                upserted: Vec::new(),
                removed: Vec::new(),
                drafts: flags,
            };
            match cached.index.apply_delta(delta) {
                Ok(index) => index,
                Err(refusal) => return self.rebuild(workspace, state, drafts, refusal.to_string()),
            }
        };
        Ok(candidate(
            CachedIndex {
                index,
                sequence: state.sequence,
                observed,
                custody: state.custody.clone(),
                sources: std::sync::Arc::clone(&cached.sources),
                media: std::sync::Arc::clone(&cached.media),
                bounds: cached.bounds.clone(),
            },
            super::IndexRefresh::Cached,
        ))
    }

    /// Update the cached index from the records that differ between its
    /// revision and the current one, reading only the notes they affect.
    fn updated(
        &self,
        workspace: &mut mneme_store::Workspace,
        state: &ReadState,
        drafts: &crate::model::views::persistence::DraftStore,
        cached: &CachedIndex,
        changes: &mneme_store::RevisionDelta,
    ) -> Result<Read, crate::model::UiError> {
        let mut points = points::PointReads::new(workspace, state, changes);
        // What a full read refuses, the delta refuses too, and the full read
        // reports it: the error, not only the index, matches a cold read.
        let bounds = match cached.bounds.after(changes, &mut points) {
            Ok(bounds) => bounds,
            Err(reason) => return self.rebuild(workspace, state, drafts, reason),
        };
        let media = media::MediaReaders::after(&cached.media, changes);
        let affected = match affected_documents(changes, cached, &media) {
            Ok(affected) => affected,
            Err(reason) => return self.rebuild(workspace, state, drafts, reason),
        };
        let suppressions = workspace.active_suppressions()?;
        let found = match read_affected(&mut points, &affected, &self.scope)? {
            Ok(found) => found,
            Err(reason) => return self.rebuild(workspace, state, drafts, reason),
        };
        let sources = points.sources(&found, &suppressions);
        let view = if sources.iter().any(references_media) {
            match recognition_at(workspace, state)? {
                Some(view) => Some(view),
                None => {
                    return Ok(Read::Moved(
                        "a commit landed while recognized text was read".to_owned(),
                    ));
                }
            }
        } else {
            None
        };
        // A view read for recognized text holds every run and segment, so
        // the media maps are read from it whole; otherwise they follow the
        // changed records, or are read from the view a full read loads.
        let media = match &view {
            Some(view) => std::sync::Arc::new(media::MediaReaders::of_view(view, true)),
            None => media,
        };
        let index = &cached.index;
        let (observed, (upserted, flags)) = self.sample_drafts(|| {
            let upserted =
                catalog_entries(sources, &suppressions, drafts, view.as_ref(), &self.scope);
            (upserted, draft_changes(index, &affected, drafts))
        });
        let reread: std::collections::BTreeSet<mneme_core::RecordId> =
            upserted.iter().map(|note| note.document).collect();
        let (removed, dropped) = removed_notes(index, &affected, &reread);
        let delta = mneme_notes::ports::CatalogDelta {
            from: index.key().clone(),
            key: state.key(&self.scope),
            upserted,
            removed,
            drafts: flags,
        };
        let updated = match index.apply_delta(delta) {
            Ok(updated) => updated,
            Err(refusal) => return self.rebuild(workspace, state, drafts, refusal.to_string()),
        };
        let sources = readers_after(&cached.sources, &affected, &found, &reread);
        Ok(candidate(
            CachedIndex {
                index: updated,
                sequence: state.sequence,
                observed,
                custody: state.custody.clone(),
                sources,
                media,
                bounds,
            },
            super::IndexRefresh::Updated {
                reread: reread.into_iter().collect(),
                dropped,
            },
        ))
    }
}

/// Read each affected document of `scope` by point reads: the notes found,
/// or why the whole catalog must be read again.
fn read_affected(
    points: &mut points::PointReads<'_>,
    affected: &std::collections::BTreeSet<mneme_core::RecordId>,
    scope: &mneme_core::ScopeId,
) -> Result<Result<Vec<points::PointNote>, String>, crate::model::UiError> {
    let mut found = Vec::with_capacity(affected.len());
    for document in affected {
        match points.document(*document, scope)? {
            points::Point::Present(note) => found.push(*note),
            points::Point::Absent => {}
            points::Point::Unknown(reason) => return Ok(Err(reason)),
        }
    }
    Ok(Ok(found))
}

/// The affected notes not read again that a delta removes from `index`,
/// and those of them the index held. On an index that omitted notes, any
/// such note may have been one of the omitted ones, so it is passed on and
/// the delta refused.
fn removed_notes(
    index: &mneme_notes::vault::NoteIndex,
    affected: &std::collections::BTreeSet<mneme_core::RecordId>,
    reread: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> (Vec<mneme_core::RecordId>, Vec<mneme_core::RecordId>) {
    let removed: Vec<mneme_core::RecordId> = affected
        .iter()
        .filter(|document| {
            !reread.contains(*document)
                && (index.note(**document).is_some() || index.is_truncated())
        })
        .copied()
        .collect();
    let dropped = removed
        .iter()
        .filter(|document| index.note(**document).is_some())
        .copied()
        .collect();
    (removed, dropped)
}

/// The source readers after a delta: each reread note reads the sources it
/// was just read through, and every other affected note reads none. The map
/// is copied only when a note's sources changed.
fn readers_after(
    readers: &std::sync::Arc<SourceReaders>,
    affected: &std::collections::BTreeSet<mneme_core::RecordId>,
    found: &[points::PointNote],
    reread: &std::collections::BTreeSet<mneme_core::RecordId>,
) -> std::sync::Arc<SourceReaders> {
    let mut next: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    > = affected
        .iter()
        .map(|note| (*note, std::collections::BTreeSet::new()))
        .collect();
    for note in found {
        let document = note.view.record.record_id;
        if reread.contains(&document) {
            next.insert(document, note.sources.clone());
        }
    }
    let is_unchanged = next.iter().all(|(note, sources)| {
        !readers.incomplete.contains(note)
            && readers
                .of_note
                .get(note)
                .map_or(sources.is_empty(), |known| known == sources)
    });
    if is_unchanged {
        return std::sync::Arc::clone(readers);
    }
    let mut updated = (**readers).clone();
    for (note, sources) in next {
        updated.set(note, sources);
    }
    std::sync::Arc::new(updated)
}

/// The notes whose catalog entry the changed records may change.
///
/// - A changed document is read again.
/// - A changed source schedules every note reading it or deriving from it,
///   from the reverse map, so one changed note never hides another note
///   reading the same source; and every note reading it as media.
/// - A changed recognition run, segment, candidate text (selected or an
///   alternative), source a segment is located through, or source a
///   candidate text's status is read through (its `derived-from` lineage,
///   unresolved pins included) schedules the notes embedding every capture
///   it reaches, through the media maps both before and after the change: a
///   correction that makes an alternative preferred, a new competing run, a
///   moved segment, a removed run and an ancestor of a recognized text that
///   becomes resolvable all reach the captures whose selection or text they
///   may change, and nothing else.
/// - While the location chains of some segment are unknown, a changed
///   derived source, or a source leaving that no map names, may be one a
///   segment is located through, so it schedules every note that reads
///   media.
/// - Every other kind of record is never read into a catalog entry.
///
/// A changed retention directive may change which sources are retained
/// without touching a document, so it refuses the delta; so does a changed
/// source while some note's ancestry or some recognized text's lineage was
/// cut at its bound, since the sources that note or text reads are then
/// unknown.
fn affected_documents(
    changes: &mneme_store::RevisionDelta,
    cached: &CachedIndex,
    media: &media::MediaReaders,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, String> {
    let added: std::collections::BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope> =
        changes
            .added
            .iter()
            .map(|record| (record.record_id, record))
            .collect();
    let changed = changes
        .removed
        .iter()
        .map(|record| (record.record_id, record.kind))
        .chain(
            changes
                .added
                .iter()
                .map(|record| (record.record_id, record.kind)),
        );
    let before = &*cached.media;
    let mut reached = Reached::default();
    for (record, kind) in changed {
        match kind {
            mneme_core::RecordKind::Document => {
                reached.affected.insert(record);
            }
            mneme_core::RecordKind::RetentionDirective => {
                return Err("a retention directive changed".to_owned());
            }
            mneme_core::RecordKind::SourceRevision => {
                reached.source(record, added.get(&record).copied(), cached, media)?;
            }
            mneme_core::RecordKind::RecognitionRun | mneme_core::RecordKind::RecognitionSegment => {
                reached.captures.extend(before.captures_reached(record));
                reached.captures.extend(media.captures_reached(record));
            }
            mneme_core::RecordKind::Entity
            | mneme_core::RecordKind::Relation
            | mneme_core::RecordKind::Episode
            | mneme_core::RecordKind::Assertion
            | mneme_core::RecordKind::Evidence
            | mneme_core::RecordKind::Derivation
            | mneme_core::RecordKind::Checkpoint
            | mneme_core::RecordKind::Proposal
            | mneme_core::RecordKind::Decision
            | mneme_core::RecordKind::DocumentBinding
            | mneme_core::RecordKind::DocumentAnchor
            | mneme_core::RecordKind::Comment
            | mneme_core::RecordKind::OracleVerdict => {}
        }
    }
    Ok(reached.notes(&cached.index))
}

/// What the changed records reach: the notes they affect directly, the
/// captures whose embedding notes they affect, and whether they may affect
/// every note that reads media.
#[derive(Default)]
struct Reached {
    affected: std::collections::BTreeSet<mneme_core::RecordId>,
    captures: std::collections::BTreeSet<mneme_core::RecordId>,
    is_any_media: bool,
}

impl Reached {
    /// Add what a change to source record `record`, `added` as it is now
    /// when it is still current, reaches through the maps before the change
    /// (`cached`) and after it (`media`); why a full read must decide when
    /// some ancestry or lineage the change may reach is unknown.
    fn source(
        &mut self,
        record: mneme_core::RecordId,
        added: Option<&mneme_core::RecordEnvelope>,
        cached: &CachedIndex,
        media: &media::MediaReaders,
    ) -> Result<(), String> {
        let before = &*cached.media;
        if !cached.sources.incomplete.is_empty() {
            return Err(
                "a source changed while a note's source ancestry exceeds its bound".to_owned(),
            );
        }
        if before.is_lineage_cut || media.is_lineage_cut {
            return Err(
                "a source changed while a recognized text's lineage exceeds its bound".to_owned(),
            );
        }
        self.affected.extend(cached.sources.readers(record));
        self.affected
            .extend(cached.index.media_dependents_of(record));
        self.captures.extend(before.captures_reached(record));
        self.captures.extend(media.captures_reached(record));
        let are_chains_known = before.chains_known && media.chains_known;
        let is_unknown = !before.knows(record) && !media.knows(record);
        if !are_chains_known && is_unknown && may_locate_segment(added) {
            self.is_any_media = true;
        }
        Ok(())
    }

    /// The notes of `index` the changes reach.
    fn notes(
        self,
        index: &mneme_notes::vault::NoteIndex,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        let Reached {
            mut affected,
            captures,
            is_any_media,
        } = self;
        for capture in captures {
            affected.extend(index.media_dependents_of(capture));
        }
        if is_any_media {
            affected.extend(index.media_dependents());
        }
        affected
    }
}

/// Whether a changed source no map names may be a processed derivative a
/// segment is located through: a derived source, or a source whose current
/// revision left the workspace, whose acquisition is unknown.
fn may_locate_segment(added: Option<&mneme_core::RecordEnvelope>) -> bool {
    let Some(source) =
        added.and_then(|record| mneme_memory::SourceView::parse(record.clone()).ok())
    else {
        return true;
    };
    match source.acquisition {
        mneme_core::Acquisition::Authored
        | mneme_core::Acquisition::Imported
        | mneme_core::Acquisition::Captured
        | mneme_core::Acquisition::MachineRecognized
        | mneme_core::Acquisition::Corrected => false,
        mneme_core::Acquisition::Derived => true,
    }
}

/// The recognized-text view of the read revision, or `None` when a commit
/// landed since. The engine at this pin offers no point read of a capture's
/// selections, so this one read loads a view of the whole workspace; it runs
/// only when a note read again embeds media.
fn recognition_at(
    workspace: &mut mneme_store::Workspace,
    state: &ReadState,
) -> Result<Option<mneme_memory::View>, crate::model::UiError> {
    count_whole_read();
    let view = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .view_at(Some(state.custody.generation))?;
    Ok((view.revision() == state.revision).then_some(view))
}

/// The pending-draft flags that differ from the index, for the indexed notes
/// a delta does not read again. Only notes flagged now and notes the draft
/// store holds an artifact for are checked; every other note has no draft.
/// When the draft root cannot be listed within its bound, every note is
/// checked.
fn draft_changes(
    index: &mneme_notes::vault::NoteIndex,
    reread: &std::collections::BTreeSet<mneme_core::RecordId>,
    drafts: &crate::model::views::persistence::DraftStore,
) -> Vec<(mneme_core::RecordId, bool)> {
    let (candidates, stored) = match drafts.drafted_documents(DRAFT_INVENTORY_BOUND) {
        Some(stored) => (
            index
                .drafted()
                .iter()
                .chain(stored.iter())
                .copied()
                .collect::<std::collections::BTreeSet<_>>(),
            Some(stored),
        ),
        None => (index.notes().map(|note| note.document).collect(), None),
    };
    candidates
        .into_iter()
        .filter(|document| !reread.contains(document))
        .filter_map(|document| {
            let note = index.note(document)?;
            let flag = stored
                .as_ref()
                .is_none_or(|stored| stored.contains(&document))
                && has_draft(drafts, document);
            (flag != note.pending_draft).then_some((document, flag))
        })
        .collect()
}

/// Whether a recoverable draft exists for `document`, as a catalog read
/// reports it.
fn has_draft(
    drafts: &crate::model::views::persistence::DraftStore,
    document: mneme_core::RecordId,
) -> bool {
    drafts
        .load(document)
        .map(|draft| draft.is_some())
        .unwrap_or(true)
}

/// The recognized text a catalog read attaches to notes, from the catalog's
/// own view so that it describes the same revision as the notes.
struct CatalogRecognition<'a> {
    /// Present only when some note references media.
    view: Option<&'a mneme_memory::View>,
    selections: std::collections::BTreeMap<
        mneme_core::SourcePin,
        mneme_memory::beliefs::captures::Selection,
    >,
    scope: &'a mneme_core::ScopeId,
}

impl CatalogRecognition<'_> {
    /// The selected recognized texts of the media `text` references that are
    /// held in the vault's scope, in reference order.
    fn texts(
        &self,
        text: &mneme_notes::ports::NoteText,
    ) -> Vec<mneme_notes::ports::RecognizedText> {
        let (mneme_notes::ports::NoteText::Text(source), Some(view)) = (text, self.view) else {
            return Vec::new();
        };
        mneme_notes::linking::media::references(source)
            .into_iter()
            .filter_map(|reference| {
                self.selections.get(&mneme_core::SourcePin::new(
                    reference.source,
                    reference.revision,
                ))
            })
            .flat_map(|selection| {
                selection
                    .selected
                    .iter()
                    .filter(|text| text.run.record.scope == *self.scope)
                    .map(|text| recognized_text(view, selection.capture, text))
            })
            .collect()
    }
}

/// One selected text as the notes core indexes it: its content and the
/// location of each aligned segment on the capture itself.
fn recognized_text(
    view: &mneme_memory::View,
    capture: mneme_core::SourcePin,
    text: &mneme_memory::beliefs::captures::Text,
) -> mneme_notes::ports::RecognizedText {
    let content = match view
        .source_at(text.pin.source(), text.pin.revision())
        .and_then(|source| view.source_status_for(&source))
    {
        Ok(mneme_memory::SourceStatus::Retained(bytes)) => String::from_utf8(bytes).map_or_else(
            |_| {
                mneme_notes::ports::NoteText::Unavailable("recognized text is not UTF-8".to_owned())
            },
            mneme_notes::ports::NoteText::Text,
        ),
        Ok(mneme_memory::SourceStatus::Pruned) => {
            mneme_notes::ports::NoteText::Unavailable("recognized text was pruned".to_owned())
        }
        Ok(mneme_memory::SourceStatus::Erased) => {
            mneme_notes::ports::NoteText::Unavailable("recognized text was erased".to_owned())
        }
        Ok(
            mneme_memory::SourceStatus::Inaccessible(reason)
            | mneme_memory::SourceStatus::Corrupt(reason),
        ) => mneme_notes::ports::NoteText::Unavailable(reason),
        Err(error) => mneme_notes::ports::NoteText::Unavailable(error.to_string()),
    };
    mneme_notes::ports::RecognizedText {
        media: capture,
        text: text.pin,
        content,
        is_corrected: text.is_corrected,
        is_alignment_invalidated: text.is_alignment_invalidated,
        segments: text
            .segments
            .iter()
            .filter_map(|segment| {
                let location =
                    view.location_on_capture(capture, segment.media_source, &segment.location)?;
                Some(mneme_notes::ports::Segment {
                    span: segment.text_span,
                    location: mneme_notes::ports::Location::new(&location),
                })
            })
            .collect(),
    }
}

fn catalog_key(
    reads: &mneme_doc::DocumentReads,
    scope: &mneme_core::ScopeId,
) -> mneme_notes::ports::CatalogKey {
    mneme_notes::ports::CatalogKey {
        revision: reads.revision(),
        generation: reads.eligibility_generation(),
        scope: scope.clone(),
    }
}

fn references_media(source: &mneme_doc::DocumentSource) -> bool {
    source
        .source
        .as_deref()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .is_some_and(|text| !mneme_notes::linking::media::references(text).is_empty())
}

fn catalog_entries(
    sources: Vec<mneme_doc::DocumentSource>,
    suppressions: &[mneme_store::RetentionSuppression],
    drafts: &crate::model::views::persistence::DraftStore,
    view: Option<&mneme_memory::View>,
    scope: &mneme_core::ScopeId,
) -> Vec<mneme_notes::ports::CatalogNote> {
    let recognition = CatalogRecognition {
        selections: view
            .map(|view| view.capture_selections(Some(scope)))
            .unwrap_or_default(),
        view,
        scope,
    };
    sources
        .into_iter()
        .filter(|source| !super::is_forgotten(suppressions, source.document_id))
        .map(|source| catalog_note(drafts, source, &recognition))
        .collect()
}

/// One authorized document as a catalog note, its source decoded as text.
fn catalog_note(
    drafts: &crate::model::views::persistence::DraftStore,
    source: mneme_doc::DocumentSource,
    recognition: &CatalogRecognition<'_>,
) -> mneme_notes::ports::CatalogNote {
    let text = match source.source.map(String::from_utf8) {
        Some(Ok(text)) => mneme_notes::ports::NoteText::Text(text),
        Some(Err(_)) => mneme_notes::ports::NoteText::Unavailable("source is not UTF-8".to_owned()),
        None => mneme_notes::ports::NoteText::Unavailable("source unavailable".to_owned()),
    };
    mneme_notes::ports::CatalogNote {
        has_draft: drafts
            .load(source.document_id)
            .map(|draft| draft.is_some())
            .unwrap_or(true),
        document: source.document_id,
        title: source.title,
        path: source.path,
        recognized: recognition.texts(&text),
        text,
    }
}
