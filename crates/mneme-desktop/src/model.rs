//! Application-owned workspace state: drafts, canonical reads, and typed intents.
// test/fixture code fails by panic, not a production path

pub mod audio;
pub mod canvas;
pub mod cluster;
pub(crate) mod comments;
pub mod dictation;
pub mod direction;
mod drafts;
pub mod leiden;
pub mod media;
pub(crate) mod opening;
pub mod research;
pub mod review;
pub mod views;

fn io_error(error: std::io::Error) -> UiError {
    UiError::Io(error.to_string())
}

/// Errors exposed to the UI, with no unauthorized detail.
#[derive(Debug)]
pub enum UiError {
    Store(mneme_store::Failure),
    Engine(mneme_memory::EvidenceError),
    Document(mneme_doc::DocumentError),
    State(String),
    Conflict(String),
    Denied,
    Io(String),
    Json(String),
}

impl std::fmt::Display for UiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UiError::Store(error) => write!(formatter, "workspace: {error}"),
            UiError::Engine(error) => write!(formatter, "memory: {error}"),
            UiError::Document(error) => write!(formatter, "document: {error}"),
            UiError::State(message) => write!(formatter, "UI state: {message}"),
            UiError::Conflict(message) => write!(formatter, "conflict: {message}"),
            UiError::Denied => write!(formatter, "operation is not authorized"),
            UiError::Io(message) => write!(formatter, "I/O: {message}"),
            UiError::Json(message) => write!(formatter, "draft JSON: {message}"),
        }
    }
}

impl std::error::Error for UiError {}

impl From<mneme_store::Failure> for UiError {
    fn from(error: mneme_store::Failure) -> Self {
        UiError::Store(error)
    }
}
impl From<mneme_memory::EvidenceError> for UiError {
    fn from(error: mneme_memory::EvidenceError) -> Self {
        UiError::Engine(error)
    }
}
impl From<mneme_doc::DocumentError> for UiError {
    fn from(error: mneme_doc::DocumentError) -> Self {
        UiError::Document(error)
    }
}
impl From<serde_json::Error> for UiError {
    fn from(error: serde_json::Error) -> Self {
        UiError::Json(error.to_string())
    }
}

/// A local application controller over one workspace and one document.
///
/// The clone is a detached copy of the same data: it shares no live connection
/// and no mutable state, so a command or a read can run on it off the UI thread.
#[derive(Clone)]
pub struct WorkspaceController {
    workspace_root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    document: mneme_core::RecordId,
    /// The clock every handle this controller opens shares with the ledger.
    clock: std::sync::Arc<dyn mneme_store::Clock>,
    /// The fault injector every handle shares, so a test-injected fault is
    /// observed by every operation instead of only the first read.
    faults: std::sync::Arc<dyn mneme_store::FaultInjector>,
    /// Verified-record facts every handle this controller opens shares, so a
    /// controller reopened on the same root does not verify the whole
    /// workspace again (DesktopAudit-10).
    cache: mneme_store::SharedRecordCache,
    state: views::runtime::DocumentState,
    drafts: views::persistence::DraftStore,
    /// The exact durable session/version this controller currently owns.
    draft_identity: Option<views::persistence::DraftCandidate>,
    /// Responses that were lost after their command had already committed.
    recovered_saves: Vec<String>,
}

impl WorkspaceController {
    /// Open a document projection and any recoverable draft.
    pub fn open(
        workspace_root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
    ) -> Result<Self, UiError> {
        Self::open_with_config(
            workspace_root,
            actor,
            scope,
            document,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
    }

    /// Open a document projection that shares `cache` with every handle it
    /// opens, including the read this call performs.
    pub fn open_shared(
        workspace_root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        cache: mneme_store::SharedRecordCache,
    ) -> Result<Self, UiError> {
        Self::open_from(opening::ControllerOpen::with_defaults(
            workspace_root,
            actor,
            scope,
            document,
            cache,
        ))
    }

    /// Open the controller against an explicitly configured workspace.
    ///
    /// The desktop application uses the default configuration. Tests use this
    /// entry point to exercise commit/publication recovery boundaries.
    pub fn open_with_config(
        workspace_root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        document: mneme_core::RecordId,
        config: mneme_store::WorkspaceConfig,
    ) -> Result<Self, UiError> {
        Self::open_from(opening::ControllerOpen::from_config(
            workspace_root,
            actor,
            scope,
            document,
            config,
        ))
    }

    /// Open the controller one request describes.
    pub(crate) fn open_from(request: opening::ControllerOpen) -> Result<Self, UiError> {
        let mut workspace = open_workspace_with(
            &request.root,
            &request.clock,
            &request.faults,
            &request.cache,
        )?;
        let recovery = opening::recover_workspace(&mut workspace, request.recovery);
        let loaded = load_document(&mut workspace, request.document, &request.scope)?;
        Self::assemble_opened(request, &workspace, loaded, recovery)
    }

    /// Build a controller around one opened workspace and its recovered drafts.
    fn assemble_opened(
        request: opening::ControllerOpen,
        workspace: &mneme_store::Workspace,
        loaded: LoadedDocument,
        recovery: Option<String>,
    ) -> Result<Self, UiError> {
        let drafts = views::persistence::DraftStore::new(&request.root);
        let draft_recovery =
            drafts.recover_for_open(workspace, loaded.generation, request.document)?;
        let (state, draft_identity) = open_state(&request, loaded, draft_recovery, recovery);
        Ok(WorkspaceController {
            workspace_root: request.root,
            actor: request.actor,
            scope: request.scope,
            document: request.document,
            clock: request.clock,
            faults: request.faults,
            cache: request.cache,
            state,
            drafts,
            draft_identity,
            recovered_saves: Vec::new(),
        })
    }

    /// The current document state and its revision labels.
    pub fn state(&self) -> &views::runtime::DocumentState {
        &self.state
    }

    /// Save responses that arrived after their command had already committed.
    pub fn recovered_saves(&self) -> &[String] {
        &self.recovered_saves
    }

    /// Discover every recoverable draft session for this document.
    pub fn available_drafts(&self) -> Result<views::persistence::DraftInventory, UiError> {
        let workspace = self.workspace_handle()?;
        let _guard = workspace.eligibility_guard(self.state.generation)?;
        Ok(self.drafts.discover(self.document))
    }

    /// Recover a selected candidate by claiming an abandoned session or copying
    /// it into this controller's session when another editor still owns it.
    ///
    /// A live owner is never displaced; only its exact candidate bytes are read.
    pub fn recover_draft(
        &mut self,
        candidate: &views::persistence::DraftCandidate,
    ) -> Result<(), UiError> {
        if self.state.unavailable.is_some() || candidate.draft.document != self.document {
            return Err(UiError::Denied);
        }
        if self.draft_identity.as_ref() == Some(candidate) {
            return Ok(());
        }
        if self.state.draft.is_some() {
            return Err(UiError::Conflict(
                "save or discard the current draft before recovering another session".to_owned(),
            ));
        }
        let workspace = self.workspace_handle()?;
        let _guard = workspace.eligibility_guard(self.state.generation)?;
        let draft = self.drafts.read_candidate(candidate)?;
        let owned = self.adopt_or_copy_candidate(&workspace, candidate, &draft)?;
        self.install_recovered_draft(draft, owned);
        Ok(())
    }

    /// Claim or copy one candidate, removing an abandoned original once durable.
    fn adopt_or_copy_candidate(
        &mut self,
        workspace: &mneme_store::Workspace,
        candidate: &views::persistence::DraftCandidate,
        draft: &views::persistence::Draft,
    ) -> Result<views::persistence::DraftCandidate, UiError> {
        if self
            .drafts
            .adopt_candidate(workspace, self.state.generation, candidate)?
        {
            return Ok(candidate.clone());
        }
        let owned = self.drafts.persist(
            workspace,
            self.state.generation,
            draft,
            views::persistence::DraftWriteIntent::Recover,
        )?;
        // Consume an abandoned original only after the recovery copy is durable.
        // A live independent editor keeps its exact original bytes.
        self.remove_abandoned_candidate(workspace, candidate)?;
        Ok(owned)
    }

    /// Remove the abandoned original when no live session still owns it.
    fn remove_abandoned_candidate(
        &self,
        workspace: &mneme_store::Workspace,
        candidate: &views::persistence::DraftCandidate,
    ) -> Result<(), UiError> {
        let abandoned = views::persistence::DraftStore::new(&self.workspace_root);
        if candidate.session_id.is_none()
            || abandoned.adopt_candidate(workspace, self.state.generation, candidate)?
        {
            abandoned.remove(workspace, self.state.generation, candidate)?;
        }
        Ok(())
    }

    fn install_recovered_draft(
        &mut self,
        draft: views::persistence::Draft,
        owned: views::persistence::DraftCandidate,
    ) {
        self.state.diagnostics = diagnostics(&draft.source);
        self.state.cached_snippets = source_snippets(&draft.source);
        self.state.draft = Some(draft);
        self.state.status = "draft recovered".to_owned();
        self.draft_identity = Some(owned);
    }

    /// Whether a cached panel may still be redisplayed.
    ///
    /// Search results, link lists and claim inspections are caches keyed to the
    /// revision and erasure generation they were derived from. A panel is
    /// current only while this document is available and both labels still
    /// match the state, so an erasure or any newer commit invalidates it.
    pub fn panel_is_current(&self, metadata: &views::ViewMetadata) -> bool {
        self.state.unavailable.is_none()
            && metadata.revision == self.state.revision
            && metadata.generation == self.state.generation
    }

    /// A cloneable runner for an off-thread recall query.
    pub fn recall_runner(&self) -> views::search::RecallRunner {
        views::search::RecallRunner::new(
            self.workspace_root.clone(),
            self.actor.clone(),
            self.scope.clone(),
            self.cache.clone(),
        )
    }

    /// A reader over this controller's workspace.
    ///
    /// The reader shares the controller's clock, fault injector and cache, so a
    /// panel read off the UI thread sees exactly what the controller would.
    pub fn reader(&self) -> views::runtime::ViewReader {
        views::runtime::ViewReader {
            root: self.workspace_root.clone(),
            scope: self.scope.clone(),
            clock: self.clock.clone(),
            faults: self.faults.clone(),
            cache: self.cache.clone(),
        }
    }

    /// Read metadata for a fresh view of the current workspace revision.
    pub fn view_metadata(&self) -> Result<views::ViewMetadata, UiError> {
        let workspace = self.workspace_handle()?;
        views::ViewMetadata::capture(&workspace, &self.scope)
    }

    /// Open one handle on this controller's workspace.
    ///
    /// The UI draft store is registered as a retention participant on every
    /// open, so forgetting a note's source can purge the retained draft too.
    fn workspace_handle(&self) -> Result<mneme_store::Workspace, UiError> {
        self.reader().workspace_handle()
    }

    /// The source the editor shows: the draft when one exists, otherwise the
    /// committed source. An unavailable document has no displayable source.
    pub fn draft_source(&self) -> &str {
        if self.state.unavailable.is_some() {
            return "";
        }
        self.state
            .draft
            .as_ref()
            .map(|draft| draft.source.as_str())
            .unwrap_or(&self.state.source)
    }

    /// Set or replace the local draft.
    ///
    /// The draft's command identity covers its content and the revision the
    /// user's view was based on, so saving earlier content again after an
    /// intermediate save is a new command rather than a replay. Text that does
    /// not change the draft creates no draft, and text that returns to the
    /// committed source discards it.
    pub fn set_draft(&mut self, source: impl Into<String>) -> Result<(), UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let source = source.into();
        if self.is_draft_text_current(&source) {
            return Ok(());
        }
        if source == self.state.source {
            return self.discard_draft();
        }
        let draft = self.new_draft(&source);
        let workspace = self.workspace_handle()?;
        let identity = self
            .drafts
            .save(&workspace, self.state.generation, &draft)?;
        self.install_draft(draft, identity, &source);
        Ok(())
    }

    /// Whether the editor already shows this exact text, as draft or committed.
    fn is_draft_text_current(&self, source: &str) -> bool {
        match self.state.draft.as_ref() {
            Some(draft) => draft.source == source,
            None => source == self.state.source,
        }
    }

    /// Build the draft one edit of `source` would persist.
    fn new_draft(&self, source: &str) -> views::persistence::Draft {
        let base_revision = self
            .state
            .draft
            .as_ref()
            .map(|draft| draft.base_revision)
            .unwrap_or(self.state.revision);
        views::persistence::Draft {
            document: self.document,
            path: self.state.path.clone(),
            title: Some(self.state.title.clone()),
            base_revision,
            source: source.to_owned(),
            idempotency_key: save_idempotency_key(self.document, base_revision, source),
        }
    }

    fn install_draft(
        &mut self,
        draft: views::persistence::Draft,
        identity: views::persistence::DraftCandidate,
        source: &str,
    ) {
        self.state.draft = Some(draft);
        self.draft_identity = Some(identity);
        self.state.diagnostics = diagnostics(source);
        self.state.cached_snippets = source_snippets(source);
        self.state.status = "draft".to_owned();
    }

    /// Drop the recoverable draft and keep the committed source.
    pub fn discard_draft(&mut self) -> Result<(), UiError> {
        if let Some(identity) = self.draft_identity.as_ref()
            && self.drafts.owns(identity)
        {
            let workspace = self.workspace_handle()?;
            let _ = self
                .drafts
                .remove(&workspace, self.state.generation, identity)?;
        }
        self.state.draft = None;
        self.draft_identity = None;
        self.state.cached_snippets = source_snippets(&self.state.source);
        self.state.diagnostics = diagnostics(&self.state.source);
        if self.state.unavailable.is_none() {
            self.state.status = "ready".to_owned();
        }
        Ok(())
    }

    /// Move the draft's base onto the current committed revision.
    ///
    /// A rebase is safe only while the committed source this document pins has
    /// not changed, so the compare-and-swap still protects a concurrent edit of
    /// this note. Otherwise the draft stays and the caller must discard it or
    /// save it as a conflict copy.
    pub fn rebase_draft(&mut self) -> Result<(), UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        if self.state.draft.is_none() {
            return Err(UiError::State("no unsaved draft".to_owned()));
        }
        let mut workspace = self.workspace_handle()?;
        self.rebase_draft_in(&mut workspace)
    }

    /// The draft's base revision when the committed revision is ahead of it.
    ///
    /// `None` means there is no draft, or the draft is already based on the
    /// current committed revision. This is the label the shell shows as "behind
    /// revision N" and the condition [`WorkspaceController::rebase_draft`]
    /// resolves.
    pub fn draft_behind(&self) -> Result<Option<mneme_core::WorkspaceRevisionId>, UiError> {
        let Some(draft) = self.state.draft.as_ref() else {
            return Ok(None);
        };
        let head = self.view_metadata()?.revision;
        Ok((draft.base_revision != head).then_some(draft.base_revision))
    }

    /// Save the draft as a new note beside the original.
    ///
    /// A conflict copy keeps the user's text without overwriting the committed
    /// source it diverged from, so a permanent conflict never strands the draft.
    pub fn save_draft_as_copy(&mut self) -> Result<mneme_core::RecordId, UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let draft = self
            .state
            .draft
            .clone()
            .ok_or_else(|| UiError::State("no unsaved draft".to_owned()))?;
        let mut workspace = self.workspace_handle()?;
        let digest = mneme_core::ContentDigest::of_source_bytes(draft.source.as_bytes());
        let suffix = digest.to_hex().get(..8).unwrap_or("conflict").to_owned();
        let path = conflict_copy_path(&draft.path, &suffix);
        let title = format!("{} (conflict {suffix})", self.state.title);
        if mneme_doc::Documents::new(&mut workspace)
            .document_by_path(&path)?
            .is_some()
        {
            return Err(UiError::Conflict(format!(
                "a note already exists at {path}"
            )));
        }
        let base_revision = workspace.current_revision()?;
        let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
        let request = mneme_doc::ImportRequest {
            base_revision,
            idempotency_key: format!(
                "ui-copy-{}-{}-{}",
                self.document.to_hex(),
                base_revision.to_hex(),
                digest.to_hex()
            ),
            document_id: None,
            path: path.clone(),
            title: Some(title),
            ..request
        };
        let revision = mneme_doc::Documents::new(&mut workspace)
            .save_source(request, draft.source.as_bytes())?;
        if revision.path != path || revision.source_digest != digest {
            return Err(UiError::Conflict(
                "the conflict copy was not committed at its own path; draft retained".to_owned(),
            ));
        }
        let generation = workspace.eligibility_generation()?;
        let cleanup_error = self.remove_saved_draft(&workspace, generation, &draft);
        self.state.draft = None;
        self.draft_identity = None;
        self.state.diagnostics = diagnostics(&self.state.source);
        self.state.cached_snippets = source_snippets(&self.state.source);
        self.state.status = format!("draft saved as a conflict copy at {path}");
        self.cache_committed_view(&mut workspace);
        if let Some(error) = cleanup_error {
            self.state
                .status
                .push_str(&format!("; draft cleanup pending: {error}"));
        }
        Ok(revision.document_id)
    }

    /// Apply one typed UI intent. The adapter resolves canonical IDs and
    /// revalidates revision/generation before any effect.
    pub fn apply(
        &mut self,
        intent: views::runtime::UiIntent,
    ) -> Result<Option<views::runtime::UiOutcome>, UiError> {
        match intent {
            views::runtime::UiIntent::SaveDraft => self.save_draft().map(Some),
            views::runtime::UiIntent::DiscardDraft => {
                self.discard_draft()?;
                Ok(None)
            }
            views::runtime::UiIntent::RebaseDraft => {
                self.rebase_draft()?;
                Ok(None)
            }
            views::runtime::UiIntent::Refresh => {
                self.refresh()?;
                Ok(None)
            }
            views::runtime::UiIntent::EditProperty {
                selection,
                name,
                value,
            } => self.edit_property(&selection, &name, value).map(Some),
            views::runtime::UiIntent::ChangeBinding { selection, entity } => {
                self.change_binding(&selection, entity).map(Some)
            }
        }
    }

    /// Refresh canonical state without discarding a local draft.
    ///
    /// Only a successful reload may relabel the panes or clear an unavailable
    /// state: a failed refresh keeps the previous revision labels so the caller
    /// retries instead of treating stale content as current, and reports an
    /// erasure or access suppression differently from a transient failure.
    pub fn refresh(&mut self) -> Result<(), UiError> {
        let mut workspace = self.workspace_handle()?;
        match load_document(&mut workspace, self.document, &self.scope) {
            Ok(loaded) => {
                self.apply_loaded_document(&loaded);
                self.state.unavailable = None;
                if self.state.draft.is_none() {
                    self.state.status = "ready".to_owned();
                } else {
                    self.state.status = "draft (base revision changed)".to_owned();
                }
                Ok(())
            }
            Err(error) => {
                self.mark_unavailable(&error);
                Err(error)
            }
        }
    }

    /// Save the current draft through the document coordinator.
    ///
    /// The save publishes the committed bytes through a publication intent
    /// instead of installing the draft in the working file first, so a rejected
    /// save leaves the working file at the committed source rather than leaving
    /// the rejected text behind as an external edit. The draft is retained on
    /// any validation, conflict, or publication-race failure.
    pub fn save_draft(&mut self) -> Result<views::runtime::UiOutcome, UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        let mut workspace = self.workspace_handle()?;
        self.require_save_generation(&mut workspace)?;
        let draft = self.draft_for_save()?;
        verify_working_draft(&self.workspace_root, &self.state.source, &draft)?;
        let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
        // The attempt comes first: a lost response must replay from its command
        // row even though the commit that recorded it moved the head, so the
        // draft is only rebased after the store refused this exact command.
        let attempt = mneme_doc::Documents::new(&mut workspace)
            .save_source(request.clone(), draft.source.as_bytes());
        self.finish_save_attempt(&mut workspace, &draft, request, attempt)
    }

    /// Refuse a save whose erasure/authorization generation has moved.
    fn require_save_generation(
        &mut self,
        workspace: &mut mneme_store::Workspace,
    ) -> Result<(), UiError> {
        let generation = workspace.eligibility_generation()?;
        if generation == self.state.generation {
            return Ok(());
        }
        self.refresh()?;
        Err(UiError::Conflict(
            "erasure/authorization generation changed; draft retained".to_owned(),
        ))
    }

    /// Resolve one save attempt without changing the order of its outcomes.
    fn finish_save_attempt(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        draft: &views::persistence::Draft,
        request: mneme_doc::ImportRequest,
        attempt: Result<mneme_doc::DocumentRevision, mneme_doc::DocumentError>,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        match attempt {
            Ok(revision) => self.complete_draft_save(workspace, draft, revision),
            Err(error) if is_stale_base(&error) => self.save_after_stale_base(workspace),
            Err(error) if may_have_committed(&error) => {
                // The command may have committed before its response was lost.
                // Repeating the exact operation replays the recorded outcome
                // from the request fingerprint instead of committing again.
                let revision = self.retry_lost_save(workspace, request, draft, error)?;
                self.complete_draft_save(workspace, draft, revision)
            }
            Err(error) => {
                self.state.status = format!("save failed: {error}");
                Err(error.into())
            }
        }
    }

    /// Rebase onto the moved base and retry the save once.
    fn save_after_stale_base(
        &mut self,
        workspace: &mut mneme_store::Workspace,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        // The document is unchanged since the draft's base, so the base moved
        // for an unrelated commit: rebase and retry once.
        self.rebase_draft_in(workspace)?;
        let draft = self.draft_for_save()?;
        let request = draft_import_request(&self.actor, &self.scope, self.document, &draft);
        let revision = mneme_doc::Documents::new(workspace)
            .save_source(request.clone(), draft.source.as_bytes());
        match revision {
            Ok(revision) => self.complete_draft_save(workspace, &draft, revision),
            Err(error) if may_have_committed(&error) => {
                let revision = self.retry_lost_save(workspace, request, &draft, error)?;
                self.complete_draft_save(workspace, &draft, revision)
            }
            Err(error) => {
                self.state.status = format!("save failed: {error}");
                Err(error.into())
            }
        }
    }

    fn draft_for_save(&self) -> Result<views::persistence::Draft, UiError> {
        if self.state.unavailable.is_some() {
            return Err(UiError::Denied);
        }
        self.state
            .draft
            .clone()
            .ok_or_else(|| UiError::State("no unsaved draft".to_owned()))
    }

    fn rebase_draft_in(&mut self, workspace: &mut mneme_store::Workspace) -> Result<(), UiError> {
        let Some(draft) = self.state.draft.clone() else {
            return Ok(());
        };
        let _guard = workspace.eligibility_guard(self.state.generation)?;
        let head = workspace.current_revision()?;
        if draft.base_revision == head {
            return Ok(());
        }
        self.require_unchanged_committed_source(workspace, draft.base_revision, head)?;
        self.store_rebased_draft(workspace, draft, head)
    }

    /// Refuse a rebase when this document's committed source changed.
    fn require_unchanged_committed_source(
        &self,
        workspace: &mneme_store::Workspace,
        base: mneme_core::WorkspaceRevisionId,
        head: mneme_core::WorkspaceRevisionId,
    ) -> Result<(), UiError> {
        if self.committed_source_unchanged(workspace, base, head)? {
            return Ok(());
        }
        Err(UiError::Conflict(
            "the committed source changed since this draft started; discard the draft or save it as a conflict copy"
                .to_owned(),
        ))
    }

    fn store_rebased_draft(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        draft: views::persistence::Draft,
        head: mneme_core::WorkspaceRevisionId,
    ) -> Result<(), UiError> {
        let rebased = views::persistence::Draft {
            base_revision: head,
            idempotency_key: save_idempotency_key(self.document, head, &draft.source),
            ..draft
        };
        let identity = self
            .drafts
            .save(workspace, self.state.generation, &rebased)?;
        self.state.draft = Some(rebased);
        self.draft_identity = Some(identity);
        self.state.status = "draft rebased".to_owned();
        Ok(())
    }

    /// Whether this document pinned the same committed source at both revisions.
    fn committed_source_unchanged(
        &self,
        workspace: &mneme_store::Workspace,
        base: mneme_core::WorkspaceRevisionId,
        head: mneme_core::WorkspaceRevisionId,
    ) -> Result<bool, UiError> {
        let before = document_source_pin_at(workspace, self.document, base)?;
        let after = document_source_pin_at(workspace, self.document, head)?;
        Ok(matches!((before, after), (Some(before), Some(after)) if before == after))
    }

    fn retry_lost_save(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        request: mneme_doc::ImportRequest,
        draft: &views::persistence::Draft,
        error: mneme_doc::DocumentError,
    ) -> Result<mneme_doc::DocumentRevision, UiError> {
        match mneme_doc::Documents::new(workspace).save_source(request, draft.source.as_bytes()) {
            Ok(revision) => {
                self.recovered_saves.push(error.to_string());
                Ok(revision)
            }
            Err(retry) => {
                self.state.status = format!("save failed: {retry}");
                Err(retry.into())
            }
        }
    }

    fn complete_draft_save(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        draft: &views::persistence::Draft,
        revision: mneme_doc::DocumentRevision,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        self.require_committed_draft_bytes(draft, &revision)?;
        let generation = workspace.eligibility_generation()?;
        let cleanup_error = self.remove_saved_draft(workspace, generation, draft);
        self.install_committed_draft(draft);
        let outcome = committed_outcome(&revision, generation, cleanup_error);
        self.state.status = outcome.status.clone();
        self.state.publication = outcome.publication.clone();
        self.state.revision = outcome.revision;
        self.state.generation = outcome.generation;
        self.cache_committed_view(workspace);
        Ok(outcome)
    }

    /// Refuse a save response that did not commit this draft's bytes.
    fn require_committed_draft_bytes(
        &self,
        draft: &views::persistence::Draft,
        revision: &mneme_doc::DocumentRevision,
    ) -> Result<(), UiError> {
        let digest = mneme_core::ContentDigest::of_source_bytes(draft.source.as_bytes());
        if revision.document_id == self.document && revision.source_digest == digest {
            return Ok(());
        }
        Err(UiError::Conflict(
            "the save did not commit this draft's content; draft retained".to_owned(),
        ))
    }

    fn install_committed_draft(&mut self, draft: &views::persistence::Draft) {
        self.state.source = draft.source.clone();
        self.state.draft = None;
        self.draft_identity = None;
        self.state.diagnostics = diagnostics(&self.state.source);
    }

    fn remove_saved_draft(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        draft: &views::persistence::Draft,
    ) -> Option<UiError> {
        self.draft_identity
            .as_ref()
            .filter(|identity| {
                self.drafts.owns(identity)
                    && identity.draft.idempotency_key == draft.idempotency_key
            })
            .and_then(|identity| self.drafts.remove(workspace, generation, identity).err())
    }

    /// Commit one typed entity property, preserving document source bytes.
    pub fn edit_property(
        &mut self,
        selection: &views::entities::Selection,
        name: &str,
        value: mneme_core::Value,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        let entity = self.revalidate_property_edit(selection, name, &value)?;
        let mut workspace = self.workspace_handle()?;
        let key = property_edit_key(entity, name, selection.revision, &value);
        let revision = mneme_doc::Documents::new(&mut workspace).edit_entity_property(
            mneme_doc::EntityPropertyEditRequest {
                actor: &self.actor,
                scope: &self.scope,
                base_revision: selection.revision,
                idempotency_key: &key,
                entity_id: entity,
                property: name,
                value: Some(value),
            },
        )?;
        self.finish_property_edit(&mut workspace, name, revision)
    }

    /// Validate one property edit against the selection and bound entity.
    fn revalidate_property_edit(
        &mut self,
        selection: &views::entities::Selection,
        name: &str,
        value: &mneme_core::Value,
    ) -> Result<mneme_core::RecordId, UiError> {
        let entity_view = self.revalidate_selection(selection)?;
        require_editable_value(value)?;
        let entity = self.require_bound_entity(selection)?;
        require_editable_property(&entity_view, name, value)?;
        Ok(entity)
    }

    /// Refuse an edit when this document is not bound to the selected entity.
    fn require_bound_entity(
        &self,
        selection: &views::entities::Selection,
    ) -> Result<mneme_core::RecordId, UiError> {
        let entity = self
            .state
            .entity
            .ok_or_else(|| UiError::State("document has no bound entity".to_owned()))?;
        if entity == selection.canonical {
            return Ok(entity);
        }
        Err(UiError::Denied)
    }

    fn finish_property_edit(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        name: &str,
        revision: mneme_core::WorkspaceRevisionId,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision;
        self.state.generation = generation;
        self.state.status = format!("property {name} committed");
        self.cache_committed_view(workspace);
        Ok(views::runtime::UiOutcome {
            revision,
            generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// Change the document's literal entity binding through the document service.
    pub fn change_binding(
        &mut self,
        selection: &views::entities::Selection,
        entity: Option<mneme_core::RecordId>,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        self.revalidate_selection(selection)?;
        self.require_no_source_draft()?;
        let mut workspace = self.workspace_handle()?;
        let key = binding_edit_key(self.document, selection.revision, entity);
        let request = self.binding_import_request(selection.revision, key);
        let revision =
            mneme_doc::Documents::new(&mut workspace).patch_binding(mneme_doc::BindingRequest {
                import: request,
                entity,
                // A binding change is a source edit, so its bytes reach the
                // working file through the publication intent. Leaving the file
                // at the old header would make the next save look like an
                // external edit.
                publish: true,
            })?;
        self.finish_binding(&mut workspace, revision)
    }

    /// Refuse a binding change while a source draft would be overwritten.
    fn require_no_source_draft(&self) -> Result<(), UiError> {
        if self.state.draft.is_none() {
            return Ok(());
        }
        Err(UiError::Conflict(
            "save or discard the source draft before changing binding".to_owned(),
        ))
    }

    fn binding_import_request(
        &self,
        base_revision: mneme_core::WorkspaceRevisionId,
        idempotency_key: String,
    ) -> mneme_doc::ImportRequest {
        mneme_doc::ImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision,
            idempotency_key,
            document_id: Some(self.document),
            path: self.state.path.clone(),
            title: Some(self.state.title.clone()),
            policy: document_policy(),
            render_config: render_config(),
        }
    }

    fn finish_binding(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        revision: mneme_doc::DocumentRevision,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision.workspace_revision;
        self.state.generation = generation;
        self.state.status = "binding committed".to_owned();
        self.state.publication = publication_label(&revision.publications);
        self.cache_committed_view(workspace);
        Ok(views::runtime::UiOutcome {
            revision: revision.workspace_revision,
            generation,
            status: self.state.status.clone(),
            publication: self.state.publication.clone(),
        })
    }

    /// Build the Rats-facing projection. Projection IDs are separate values
    /// from canonical IDs even when their text happens to match.
    pub fn projection(&self) -> Result<views::entities::WorkspaceProjection, UiError> {
        // One snapshot supplies the labels and the entities, so a projection is
        // never labelled with a revision that did not produce its contents.
        let workspace = self.workspace_handle()?;
        let snapshot = workspace.snapshot()?;
        Ok(views::entities::WorkspaceProjection {
            revision: snapshot.revision,
            generation: snapshot.eligibility_generation,
            scope: self.scope.clone(),
            schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
            rule_version: views::VIEW_RULE_VERSION.to_owned(),
            index_version: views::VIEW_INDEX_VERSION.to_owned(),
            entities: views::entities::project_snapshot(&snapshot, &self.scope),
        })
    }

    /// Read one bounded table page from the current authorized snapshot.
    pub fn table(
        &self,
        query: &views::tables::TableQuery,
    ) -> Result<views::tables::TablePage, UiError> {
        self.reader().table(query)
    }

    /// Read one bounded entity graph from the current authorized snapshot.
    pub fn graph(
        &self,
        query: &views::relations::GraphQuery,
    ) -> Result<views::relations::GraphPage, UiError> {
        self.reader().graph(query)
    }

    /// Inspect one claim with bounded evidence, time, ancestry, and derivation
    /// details. A forgotten or missing target remains explicit.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn claim_inspector(
        &self,
        claim: mneme_core::RecordId,
    ) -> Result<views::audit::ClaimInspector, UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = views::ViewMetadata::capture(&workspace, &self.scope)?;
        let suppressions = workspace.active_suppressions()?;
        let memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let view = memory.view()?;
        views::audit::inspect_claim_view(&view, claim, &self.scope, metadata, &suppressions)
    }

    /// Inspect the claim reached by one evidence record.
    pub fn evidence_inspector(
        &self,
        evidence_id: mneme_core::RecordId,
    ) -> Result<views::audit::ClaimInspector, UiError> {
        let mut workspace = self.workspace_handle()?;
        let metadata = views::ViewMetadata::capture(&workspace, &self.scope)?;
        let suppressions = workspace.active_suppressions()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator).view()?;
        let evidence = match view.evidence(evidence_id) {
            Ok(evidence) => evidence,
            Err(error) => {
                return self.unavailable_evidence(metadata, suppressions, evidence_id, error);
            }
        };
        self.claim_inspector_for_evidence(&evidence)
    }

    /// Report a suppressed evidence target, or the underlying read failure.
    fn unavailable_evidence(
        &self,
        metadata: views::ViewMetadata,
        suppressions: Vec<mneme_store::RetentionSuppression>,
        evidence_id: mneme_core::RecordId,
        error: mneme_memory::EvidenceError,
    ) -> Result<views::audit::ClaimInspector, UiError> {
        if let Some(reason) = views::audit::suppression_reason(&suppressions, evidence_id) {
            return Ok(views::audit::ClaimInspector::Unavailable {
                metadata,
                target: evidence_id,
                reason,
            });
        }
        Err(error.into())
    }

    /// Refuse another scope's evidence before inspecting its claim.
    fn claim_inspector_for_evidence(
        &self,
        evidence: &mneme_memory::EvidenceView,
    ) -> Result<views::audit::ClaimInspector, UiError> {
        if evidence.record.scope != self.scope {
            return Err(UiError::Denied);
        }
        self.claim_inspector(evidence.assertion)
    }

    /// Accept one proposal inspected at an exact revision and generation.
    pub fn accept_proposal(
        &mut self,
        inspector: &views::audit::ClaimInspector,
        rationale: &str,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        self.decide_proposal(inspector, true, rationale)
    }

    /// Reject one proposal, preserving it as a retracted claim with a decision.
    pub fn reject_proposal(
        &mut self,
        inspector: &views::audit::ClaimInspector,
        rationale: &str,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        self.decide_proposal(inspector, false, rationale)
    }

    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    fn decide_proposal(
        &mut self,
        inspector: &views::audit::ClaimInspector,
        accept: bool,
        rationale: &str,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        let (metadata, explanation) = proposal_parts(inspector)?;
        let mut workspace = self.workspace_handle()?;
        self.require_proposal_base(&workspace, metadata)?;
        let mut memory = mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator);
        let batch = self.proposal_batch(&mut memory, metadata, explanation, accept, rationale)?;
        let outcome = memory
            .commit_at_base(batch, metadata.revision)
            .map_err(proposal_error)?;
        self.finish_proposal(&mut workspace, outcome, accept)
    }

    /// Refuse a proposal inspected at a stale revision or erasure generation.
    fn require_proposal_base(
        &self,
        workspace: &mneme_store::Workspace,
        metadata: &views::ViewMetadata,
    ) -> Result<(), UiError> {
        let current = views::ViewMetadata::capture(workspace, &self.scope)?;
        if current.revision == metadata.revision && current.generation == metadata.generation {
            return Ok(());
        }
        Err(UiError::Conflict(
            "proposal base revision or erasure generation is stale; reopen the proposal".to_owned(),
        ))
    }

    /// Validate the inspected proposal and build its decision batch.
    fn proposal_batch(
        &self,
        memory: &mut mneme_memory::Engine<'_>,
        metadata: &views::ViewMetadata,
        explanation: &mneme_memory::Explanation,
        accept: bool,
        rationale: &str,
    ) -> Result<mneme_memory::Batch, UiError> {
        let claim = explanation.assertion.record.record_id;
        let view = memory.view()?;
        let current =
            views::audit::validate_current_proposal(&view, claim, &self.scope, explanation)?;
        let batch = views::audit::proposal_decision_batch(views::audit::ProposalDecisionOptions {
            metadata,
            accept,
            rationale,
            actor: &self.actor,
            scope: &self.scope,
            claim,
            current: &current.record,
        })?;
        drop(view);
        Ok(batch)
    }

    fn finish_proposal(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        outcome: mneme_store::CommitOutcome,
        accept: bool,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        self.state.revision = outcome.revision;
        self.state.generation = outcome.eligibility_generation;
        self.state.status = if accept {
            "proposal accepted".to_owned()
        } else {
            "proposal rejected".to_owned()
        };
        self.cache_committed_view(workspace);
        Ok(views::runtime::UiOutcome {
            revision: outcome.revision,
            generation: outcome.eligibility_generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// List checkpoint records available in the current authorized snapshot.
    pub fn checkpoints(&self) -> Result<Vec<views::audit::CheckpointSummary>, UiError> {
        self.reader().checkpoints()
    }

    /// Build a read-only checkpoint/resume context. This method never executes
    /// a planned or attempted external action.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn checkpoint_inspector(
        &self,
        checkpoint: mneme_core::RecordId,
    ) -> Result<views::audit::CheckpointInspection, UiError> {
        self.reader().checkpoint_inspector(checkpoint)
    }

    /// Edit one authored table cell through its explicit property mapping.
    pub fn edit_table_cell(
        &mut self,
        page: &views::tables::TablePage,
        row: mneme_core::RecordId,
        column: &str,
        value: mneme_core::Value,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        self.require_current_table_page(page)?;
        let mapping = table_cell_mapping(page, row, column, &value)?;
        let mut workspace = self.workspace_handle()?;
        // The page's own revision is the base: an edit acts on the values the
        // user saw, and a commit since then is a conflict, not a silent
        // overwrite of the newer value.
        let key = table_cell_edit_key(&mapping, page.metadata.revision, &value);
        let revision = mneme_doc::Documents::new(&mut workspace).edit_entity_property(
            mneme_doc::EntityPropertyEditRequest {
                actor: &self.actor,
                scope: &self.scope,
                base_revision: page.metadata.revision,
                idempotency_key: &key,
                entity_id: mapping.entity,
                property: &mapping.property,
                value: Some(value),
            },
        )?;
        self.finish_table_cell_edit(&mut workspace, &mapping.property, revision)
    }

    /// Refuse a page from a stale revision, another scope, or another generation.
    fn require_current_table_page(
        &mut self,
        page: &views::tables::TablePage,
    ) -> Result<(), UiError> {
        let current = self.view_metadata()?;
        if page.metadata != current {
            self.refresh()?;
            return Err(UiError::Conflict(
                "table page is from a stale revision or erasure generation".to_owned(),
            ));
        }
        if page.metadata.scope != self.scope {
            return Err(UiError::Denied);
        }
        Ok(())
    }

    fn finish_table_cell_edit(
        &mut self,
        workspace: &mut mneme_store::Workspace,
        property: &str,
        revision: mneme_core::WorkspaceRevisionId,
    ) -> Result<views::runtime::UiOutcome, UiError> {
        let generation = workspace.eligibility_generation()?;
        self.state.revision = revision;
        self.state.generation = generation;
        self.state.status = format!("table cell {property} committed");
        self.cache_committed_view(workspace);
        Ok(views::runtime::UiOutcome {
            revision,
            generation,
            status: self.state.status.clone(),
            publication: "not-applicable".to_owned(),
        })
    }

    /// Reload the committed document after a mutation.
    ///
    /// Relabelling without reloading would show prose from one revision under
    /// another revision's label, and clearing the availability gate here would
    /// let an unrelated commit re-open an erased note. Only a successful reload
    /// updates the labels or clears the gate; a failed one is reported in the
    /// status and leaves the previous labels for the caller to retry.
    fn cache_committed_view(&mut self, workspace: &mut mneme_store::Workspace) {
        match load_document(workspace, self.document, &self.scope) {
            Ok(loaded) => {
                self.apply_loaded_document(&loaded);
                self.state.unavailable = None;
            }
            Err(error) => self.mark_unavailable(&error),
        }
    }

    /// Adopt one successfully loaded document, including its draft-derived cache.
    fn apply_loaded_document(&mut self, loaded: &LoadedDocument) {
        self.state.path = loaded.path.clone();
        self.state.title = loaded.title.clone();
        self.state.entity = loaded.entity;
        self.state.source = loaded.source.clone();
        self.state.source_pin = loaded.source_pin;
        self.state.revision = loaded.revision;
        self.state.generation = loaded.generation;
        self.state.scope = self.scope.clone();
        self.state.schema_version = mneme_core::wire::PRODUCTION_SCHEMA_VERSION;
        self.state.rule_version = views::VIEW_RULE_VERSION.to_owned();
        self.state.index_version = views::VIEW_INDEX_VERSION.to_owned();
        self.state.cached_rows = loaded.rows.clone();
        self.refresh_source_cache();
    }

    /// Rebuild the source-derived caches from the current draft or source.
    fn refresh_source_cache(&mut self) {
        let source = self
            .state
            .draft
            .as_ref()
            .map_or(self.state.source.as_str(), |draft| draft.source.as_str());
        let snippets = source_snippets(source);
        let parsed = diagnostics(source);
        self.state.cached_snippets = snippets;
        self.state.diagnostics = parsed;
    }

    /// Record that the open document cannot be redisplayed.
    ///
    /// An erasure or authorization suppression drops every copy the model
    /// holds, including the retained draft, and reports the policy reason. Any
    /// other failure is transient: the content and its labels stay, and the
    /// caller sees the real error instead of an erasure claim.
    fn mark_unavailable(&mut self, error: &UiError) {
        if !is_policy_unavailable(error) {
            let previous = self.state.status.clone();
            self.state.status = format!("{previous}; refresh failed: {error}");
            return;
        }
        self.state.path = "<unavailable>".to_owned();
        self.state.title = "Unavailable".to_owned();
        self.state.entity = None;
        self.state.source.clear();
        self.state.diagnostics.clear();
        self.state.cached_rows.clear();
        self.state.cached_snippets.clear();
        self.state.draft = None;
        self.draft_identity = None;
        self.state.unavailable =
            Some("content is unavailable under current access and erasure policy".to_owned());
        self.state.status = "unavailable".to_owned();
    }

    /// Validate one component selection against the current revision and scope.
    fn revalidate_selection(
        &mut self,
        selection: &views::entities::Selection,
    ) -> Result<views::entities::ProjectedEntity, UiError> {
        let workspace = self.workspace_handle()?;
        let revision = workspace.current_revision()?;
        let generation = workspace.eligibility_generation()?;
        if selection.revision != revision || selection.generation != generation {
            self.refresh()?;
            return Err(UiError::Conflict(
                "selection is from a stale revision or erasure generation".to_owned(),
            ));
        }
        let snapshot = workspace.snapshot()?;
        let entity = views::entities::project_snapshot(&snapshot, &self.scope)
            .into_iter()
            .find(|entity| {
                entity.canonical == selection.canonical && entity.projection == selection.projection
            })
            .ok_or(UiError::Denied)?;
        Ok(entity)
    }
}

/// Build the document state and draft identity one open recovers.
fn open_state(
    request: &opening::ControllerOpen,
    loaded: LoadedDocument,
    draft_recovery: views::persistence::RecoveredDrafts,
    recovery: Option<String>,
) -> (
    views::runtime::DocumentState,
    Option<views::persistence::DraftCandidate>,
) {
    let status = draft_recovery.status().to_owned();
    let draft = draft_recovery.draft;
    let identity = draft_recovery.identity;
    let mut state = document_state(request, loaded, draft, status, recovery);
    state.refresh_diagnostics();
    for diagnostic in draft_recovery.diagnostics {
        state.diagnostics.push(diagnostic);
    }
    (state, identity)
}

/// The initial document state for one opened document and its recovered draft.
fn document_state(
    request: &opening::ControllerOpen,
    loaded: LoadedDocument,
    draft: Option<views::persistence::Draft>,
    status: String,
    recovery: Option<String>,
) -> views::runtime::DocumentState {
    views::runtime::DocumentState {
        document: request.document,
        path: loaded.path,
        title: loaded.title,
        entity: loaded.entity,
        source: loaded.source.clone(),
        source_pin: loaded.source_pin,
        revision: loaded.revision,
        generation: loaded.generation,
        scope: request.scope.clone(),
        schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
        rule_version: views::VIEW_RULE_VERSION.to_owned(),
        index_version: views::VIEW_INDEX_VERSION.to_owned(),
        cached_rows: loaded.rows,
        cached_snippets: source_snippets(
            draft
                .as_ref()
                .map_or(loaded.source.as_str(), |draft| draft.source.as_str()),
        ),
        unavailable: None,
        draft,
        diagnostics: diagnostics(&loaded.source),
        status,
        publication: "not-applicable".to_owned(),
        recovery,
    }
}

struct LoadedDocument {
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    path: String,
    title: String,
    entity: Option<mneme_core::RecordId>,
    source: String,
    source_pin: mneme_doc::SourcePin,
    rows: Vec<views::entities::ProjectedEntity>,
}

fn load_document(
    workspace: &mut mneme_store::Workspace,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<LoadedDocument, UiError> {
    // One session serves the scope check, the document, its source and the
    // projected entities from the same committed snapshot.
    let reads = mneme_doc::Documents::new(workspace).current_reads()?;
    let snapshot = reads.snapshot();
    require_scoped_document(snapshot, document, scope)?;
    let view = reads.document(document)?;
    require_scoped_source(snapshot, view.source.source, scope)?;
    let source = read_document_source(&reads, document)?;
    Ok(LoadedDocument {
        revision: snapshot.revision,
        generation: snapshot.eligibility_generation,
        path: view.path.unwrap_or_else(|| "<document>".to_owned()),
        title: view.title,
        entity: view.entity,
        source,
        source_pin: view.source,
        rows: views::entities::project_snapshot(snapshot, scope),
    })
}

/// Refuse a document that the snapshot lacks or that belongs to another scope.
fn require_scoped_document(
    snapshot: &mneme_store::Snapshot,
    document: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<(), UiError> {
    let record = snapshot
        .records
        .iter()
        .find(|record| {
            record.record_id == document && record.kind == mneme_core::RecordKind::Document
        })
        .ok_or(mneme_doc::DocumentError::Missing(document))?;
    if record.scope != *scope {
        return Err(UiError::Denied);
    }
    Ok(())
}

/// Refuse a source record that the snapshot holds in another scope.
fn require_scoped_source(
    snapshot: &mneme_store::Snapshot,
    source: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
) -> Result<(), UiError> {
    if let Some(record) = snapshot
        .records
        .iter()
        .find(|record| record.record_id == source)
        && record.scope != *scope
    {
        return Err(UiError::Denied);
    }
    Ok(())
}

/// Read one document's source bytes as UTF-8.
fn read_document_source(
    reads: &mneme_doc::DocumentReads,
    document: mneme_core::RecordId,
) -> Result<String, UiError> {
    let bytes = reads.source_bytes(document)?;
    String::from_utf8(bytes).map_err(|_| UiError::State("document source is not UTF-8".to_owned()))
}

/// A workspace clock shared by every handle one caller opens.
struct SharedClock(std::sync::Arc<dyn mneme_store::Clock>);

impl mneme_store::Clock for SharedClock {
    fn now(&self) -> mneme_core::Timestamp {
        self.0.now()
    }
}

/// A fault injector shared by every handle one caller opens.
struct SharedFaults(std::sync::Arc<dyn mneme_store::FaultInjector>);

impl mneme_store::FaultInjector for SharedFaults {
    fn inject(&self, point: mneme_store::FaultPoint) -> bool {
        self.0.inject(point)
    }
}

/// Open one workspace with the process defaults and register the UI stores.
pub(crate) fn open_workspace(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    let clock: std::sync::Arc<dyn mneme_store::Clock> =
        std::sync::Arc::new(mneme_store::SystemClock);
    let faults: std::sync::Arc<dyn mneme_store::FaultInjector> =
        std::sync::Arc::new(mneme_store::NoFaults);
    open_workspace_with(root, &clock, &faults, cache)
}

fn open_workspace_with(
    root: &std::path::Path,
    clock: &std::sync::Arc<dyn mneme_store::Clock>,
    faults: &std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    let mut workspace = mneme_store::Workspace::open_with_cache(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(SharedClock(clock.clone())),
            Box::new(SharedFaults(faults.clone())),
        ),
        cache.clone(),
    )?;
    register_draft_participant(&mut workspace)?;
    register_draft_session_participant(&mut workspace)?;
    register_dictation_participant(&mut workspace)?;
    Ok(workspace)
}

/// Open one strictly read-only handle: no migration, no participant
/// registration and no lock file, so a reader through it writes nothing.
fn open_read_only_workspace_with(
    root: &std::path::Path,
    clock: &std::sync::Arc<dyn mneme_store::Clock>,
    faults: &std::sync::Arc<dyn mneme_store::FaultInjector>,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, UiError> {
    Ok(mneme_store::Workspace::open_read_only_with_cache(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(SharedClock(clock.clone())),
            Box::new(SharedFaults(faults.clone())),
        ),
        cache.clone(),
    )?)
}

/// Register the document-keyed draft store with the workspace.
fn register_draft_participant(workspace: &mut mneme_store::Workspace) -> Result<(), UiError> {
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: views::persistence::DRAFT_PARTICIPANT_NAME.to_owned(),
        storage_role: "document-keyed-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: views::persistence::DraftStore::INVENTORY_LOCATOR.to_owned(),
    })?;
    Ok(())
}

/// Register the draft session/version inventory with the workspace.
fn register_draft_session_participant(
    workspace: &mut mneme_store::Workspace,
) -> Result<(), UiError> {
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: views::persistence::DRAFT_SESSION_PARTICIPANT_NAME.to_owned(),
        storage_role: "document-session-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: views::persistence::DraftStore::INVENTORY_LOCATOR.to_owned(),
    })?;
    Ok(())
}

fn register_dictation_participant(workspace: &mut mneme_store::Workspace) -> Result<(), UiError> {
    workspace.register_retention_participant(mneme_store::RetentionParticipant {
        name: "mneme-live-dictation".to_owned(),
        storage_role: "document-session-files".to_owned(),
        supports_invalidation: true,
        supports_purge: true,
        checks_generation: true,
        inventory_locator: ".mneme-ui/dictation".to_owned(),
    })?;
    Ok(())
}

/// Whether a load failure is an access or erasure suppression.
fn is_policy_unavailable(error: &UiError) -> bool {
    match error {
        UiError::Denied => true,
        UiError::Store(mneme_store::Failure::RetentionSuppressed { .. }) => true,
        UiError::Document(mneme_doc::DocumentError::Missing(_)) => true,
        UiError::Document(mneme_doc::DocumentError::Diagnostics(diagnostics)) => diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "source-unavailable"),
        UiError::Store(_)
        | UiError::Engine(_)
        | UiError::Document(_)
        | UiError::State(_)
        | UiError::Conflict(_)
        | UiError::Io(_)
        | UiError::Json(_) => false,
    }
}

/// Whether a failed save could have committed before its response was lost.
pub(crate) fn may_have_committed(error: &mneme_doc::DocumentError) -> bool {
    matches!(
        error,
        mneme_doc::DocumentError::Io(_)
            | mneme_doc::DocumentError::Store(
                mneme_store::Failure::InjectedFault(_)
                    | mneme_store::Failure::Io { .. }
                    | mneme_store::Failure::Sqlite(_)
                    | mneme_store::Failure::Integrity { .. }
                    | mneme_store::Failure::MissingBlob { .. }
                    | mneme_store::Failure::CorruptBlob { .. }
            )
    )
}

/// Whether a document operation was refused because its base moved.
fn is_stale_base(error: &mneme_doc::DocumentError) -> bool {
    matches!(
        error,
        mneme_doc::DocumentError::Store(mneme_store::Failure::StaleBase { .. })
    )
}

/// The command identity of one save of `document` from `base`.
///
/// The key covers the operation, the document, the revision the user's view was
/// based on, and the exact bytes, so re-saving earlier content after an
/// intermediate save is a new command and a lost-response retry is not.
fn save_idempotency_key(
    document: mneme_core::RecordId,
    base: mneme_core::WorkspaceRevisionId,
    source: &str,
) -> String {
    let digest = mneme_core::ContentDigest::of_source_bytes(source.as_bytes());
    format!(
        "ui-save-{}-{}-{}",
        document.to_hex(),
        base.to_hex(),
        digest.to_hex()
    )
}

/// The command identity of one property edit at a selection.
fn property_edit_key(
    entity: mneme_core::RecordId,
    name: &str,
    revision: mneme_core::WorkspaceRevisionId,
    value: &mneme_core::Value,
) -> String {
    format!(
        "ui-property-{}-{}-{}-{}",
        entity.to_hex(),
        name,
        revision.to_hex(),
        mneme_core::request_fingerprint(value).to_hex()
    )
}

/// The command identity of one binding change at a selection.
fn binding_edit_key(
    document: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
    entity: Option<mneme_core::RecordId>,
) -> String {
    format!(
        "ui-binding-{}-{}-{}",
        document.to_hex(),
        revision.to_hex(),
        match entity {
            Some(entity) => entity.to_hex(),
            None => "none".to_owned(),
        }
    )
}

/// The command identity of one table-cell edit at a page revision.
fn table_cell_edit_key(
    mapping: &views::tables::TableCellMapping,
    base: mneme_core::WorkspaceRevisionId,
    value: &mneme_core::Value,
) -> String {
    format!(
        "ui-table-{}-{}-{}-{}",
        mapping.entity.to_hex(),
        mapping.property,
        base.to_hex(),
        mneme_core::request_fingerprint(value).to_hex()
    )
}

/// The path a conflict copy of `path` takes, keeping its directory and suffix.
fn conflict_copy_path(path: &str, suffix: &str) -> String {
    let (directory, name) = match path.rsplit_once('/') {
        Some((directory, name)) => (format!("{directory}/"), name.to_owned()),
        None => (String::new(), path.to_owned()),
    };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) => (stem.to_owned(), format!(".{extension}")),
        None => (name, String::new()),
    };
    format!("{directory}{stem}.conflict-{suffix}{extension}")
}

/// The source this document pinned at one workspace revision.
fn document_source_pin_at(
    workspace: &mneme_store::Workspace,
    document: mneme_core::RecordId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<Option<mneme_doc::SourcePin>, UiError> {
    let snapshot = workspace.snapshot_at(revision, None)?;
    let Some(record) = snapshot
        .records
        .iter()
        .find(|record| {
            record.record_id == document && record.kind == mneme_core::RecordKind::Document
        })
        .cloned()
    else {
        return Ok(None);
    };
    let view = match mneme_doc::DocumentView::parse(record) {
        Ok(view) => view,
        Err(_) => return Ok(None),
    };
    let mut pin = view.source;
    if !view.source_is_pinned
        && let Some(source) = snapshot.records.iter().find(|record| {
            record.record_id == pin.source && record.kind == mneme_core::RecordKind::SourceRevision
        })
    {
        pin.revision = source.revision_id;
    }
    Ok(Some(pin))
}

/// Refuse an edit that would turn a typed or read-only property into a string.
fn require_editable_property(
    entity: &views::entities::ProjectedEntity,
    name: &str,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    let Some(control) = entity
        .editable_properties
        .iter()
        .find(|control| control.name == name)
    else {
        return Ok(());
    };
    if !control.editable {
        return Err(UiError::State(format!(
            "property {name} is read-only typed data and cannot be edited as a value"
        )));
    }
    require_same_scalar_kind(&control.value, value)
}

/// Refuse a typed value the property editor cannot represent.
fn require_editable_value(value: &mneme_core::Value) -> Result<(), UiError> {
    if matches!(
        value,
        mneme_core::Value::String(_)
            | mneme_core::Value::Boolean(_)
            | mneme_core::Value::SignedInteger(_)
            | mneme_core::Value::Double(_)
    ) {
        return Ok(());
    }
    Err(UiError::State(
        "unsupported typed value is not editable".to_owned(),
    ))
}

/// Require a replacement value to keep the existing scalar type.
fn require_same_scalar_kind(
    existing: &mneme_core::Value,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    if std::mem::discriminant(existing) == std::mem::discriminant(value) {
        return Ok(());
    }
    Err(UiError::State(format!(
        "property holds a {} value; an edit must supply that type",
        mneme_core::text::render(existing)
    )))
}

/// Resolve one authored cell and its property mapping for an edit.
fn table_cell_mapping(
    page: &views::tables::TablePage,
    row: mneme_core::RecordId,
    column: &str,
    value: &mneme_core::Value,
) -> Result<views::tables::TableCellMapping, UiError> {
    let cell = page
        .cell(row, column)
        .ok_or_else(|| UiError::State("table cell is not present in this page".to_owned()))?;
    let mapping = cell.mapping.clone().ok_or_else(|| {
        UiError::State(
            cell.explanation
                .clone()
                .unwrap_or_else(|| "cell is read-only".to_owned()),
        )
    })?;
    if mapping.entity != row {
        return Err(UiError::Denied);
    }
    require_table_value(cell.typed.as_ref(), value)?;
    Ok(mapping)
}

/// Require an editable scalar that keeps the cell's existing kind.
fn require_table_value(
    existing: Option<&mneme_core::Value>,
    value: &mneme_core::Value,
) -> Result<(), UiError> {
    if !views::entities::editable_scalar(value) {
        return Err(UiError::State(
            "unsupported typed value is not editable".to_owned(),
        ));
    }
    match existing {
        Some(existing) => require_same_scalar_kind(existing, value),
        None => Ok(()),
    }
}

fn verify_working_draft(
    root: &std::path::Path,
    source: &str,
    draft: &views::persistence::Draft,
) -> Result<(), UiError> {
    let working =
        mneme_store::payload::working_directory(root)?.join(draft.path.trim_start_matches('/'));
    if let Ok(existing) = std::fs::read(&working)
        && existing != source.as_bytes()
        && existing != draft.source.as_bytes()
    {
        return Err(UiError::Conflict(
            "working file changed externally; draft retained".to_owned(),
        ));
    }
    Ok(())
}

/// The document policy every desktop import request uses.
fn document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The render configuration every desktop import request uses.
fn render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn draft_import_request(
    actor: &str,
    scope: &mneme_core::ScopeId,
    document: mneme_core::RecordId,
    draft: &views::persistence::Draft,
) -> mneme_doc::ImportRequest {
    mneme_doc::ImportRequest {
        actor: actor.to_owned(),
        scope: scope.clone(),
        base_revision: draft.base_revision,
        idempotency_key: draft.idempotency_key.clone(),
        document_id: Some(document),
        path: draft.path.clone(),
        title: draft.title.clone(),
        policy: document_policy(),
        render_config: render_config(),
    }
}

/// Derive a stable record identity from a seed.
///
/// The encoding is total for a SHA-256 hex digest, but the parse is still
/// propagated instead of asserted: an unreachable panic is still a panic path in
/// a long-lived UI process.
fn derived_record_id(seed: &str) -> Result<mneme_core::RecordId, UiError> {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    let prefix = digest.get(..32).ok_or_else(|| {
        UiError::State("derived identity digest is shorter than a record id".to_owned())
    })?;
    mneme_core::RecordId::from_hex(prefix).map_err(|message| UiError::State(message.to_owned()))
}

/// Derive a stable revision identity from a seed.
fn derived_revision_id(seed: &str) -> Result<mneme_core::RevisionId, UiError> {
    let digest = mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex();
    let suffix = digest.get(32..64).ok_or_else(|| {
        UiError::State("derived identity digest is shorter than a revision id".to_owned())
    })?;
    mneme_core::RevisionId::from_hex(suffix).map_err(|message| UiError::State(message.to_owned()))
}

fn proposal_error(error: mneme_memory::EvidenceError) -> UiError {
    match error {
        mneme_memory::EvidenceError::Store(mneme_store::Failure::StaleBase { .. }) => {
            UiError::Conflict(
                "proposal base revision is stale; reopen the proposal before deciding".to_owned(),
            )
        }
        other => other.into(),
    }
}

/// Destructure one inspected proposal, refusing an unavailable one.
fn proposal_parts(
    inspector: &views::audit::ClaimInspector,
) -> Result<(&views::ViewMetadata, &mneme_memory::Explanation), UiError> {
    let views::audit::ClaimInspector::Available {
        metadata,
        explanation,
        ..
    } = inspector
    else {
        return Err(UiError::Conflict(
            "proposal is unavailable under the current access policy".to_owned(),
        ));
    };
    Ok((metadata, &**explanation))
}

fn reference_target(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    match mneme_core::Reference::from_value(value, &mneme_core::Path::root()).ok()? {
        mneme_core::Reference::Local { target, .. }
        | mneme_core::Reference::Pinned { target, .. } => Some(target),
        mneme_core::Reference::External { .. } | mneme_core::Reference::Unresolved { .. } => None,
    }
}

fn entity_property_controls(
    record: &mneme_core::RecordEnvelope,
) -> Vec<views::entities::PropertyControl> {
    record
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|(key, value)| {
                    key.as_symbol().map(|name| {
                        views::entities::PropertyControl::from_value(
                            name.as_str().to_owned(),
                            value.clone(),
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn source_snippets(source: &str) -> Vec<String> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .take(8)
        .map(|(index, line)| {
            let bounded = line.chars().take(160).collect::<String>();
            let suffix = if line.chars().count() > 160 {
                "…"
            } else {
                ""
            };
            format!("line {}: {bounded}{suffix}", index + 1)
        })
        .collect()
}

fn diagnostics(source: &str) -> Vec<String> {
    let mut output = Vec::with_capacity(source.lines().count());
    if let Err(diagnostics) = mneme_doc::asciidoc::parse_header(source) {
        output.extend(diagnostics.into_iter().map(|diagnostic| {
            format!(
                "{}:{} {}: {}",
                diagnostic.line, diagnostic.column, diagnostic.code, diagnostic.message
            )
        }));
    }
    for include in mneme_doc::asciidoc::scan_includes(source) {
        if include.target.starts_with("http://") || include.target.starts_with("https://") {
            output.push(format!(
                "remote include is not permitted: {}",
                include.target
            ));
        }
    }
    output
}

fn publication_label(publications: &[mneme_store::PublicationOutcome]) -> String {
    if publications.is_empty() {
        return "no external publication".to_owned();
    }
    publications
        .iter()
        .map(|publication| publication.state.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The commit status label for one set of publication outcomes.
fn publication_status(publications: &[mneme_store::PublicationOutcome]) -> String {
    let is_published = publications
        .iter()
        .all(|publication| publication.state == mneme_store::PublicationState::Published);
    if is_published {
        "committed".to_owned()
    } else {
        "committed; publication pending".to_owned()
    }
}

/// The outcome one completed draft save reports to the UI.
fn committed_outcome(
    revision: &mneme_doc::DocumentRevision,
    generation: u64,
    cleanup_error: Option<UiError>,
) -> views::runtime::UiOutcome {
    let mut outcome = views::runtime::UiOutcome {
        revision: revision.workspace_revision,
        generation,
        status: publication_status(&revision.publications),
        publication: publication_label(&revision.publications),
    };
    if let Some(error) = cleanup_error {
        outcome
            .status
            .push_str(&format!("; draft cleanup pending: {error}"));
    }
    outcome
}
