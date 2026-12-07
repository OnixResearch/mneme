//! The vault shell: note mutations and the catalog adapter.
//!
//! The vault creates, renames, archives and restores notes through the
//! document coordinator, and its catalog adapter reads every authorized note of
//! one committed revision for the pure index in `mneme_notes`, which derives
//! the listing, wiki links, backlinks and search. Nothing here is a second
//! source of truth: derived results are presentation state bound to one
//! workspace revision and eligibility generation.
//!
//! A folder vault keeps its notes as files in an existing folder and its
//! workspace in the folder's hidden `.mneme` directory; [`Vault::sync_folder`]
//! imports the files other editors added or changed (see [`folder`]).
#![forbid(unsafe_code)]

pub(crate) mod cluster;
pub mod creation;
pub mod daily;
pub mod exchange;
pub mod folder;
pub(crate) mod graph;
pub mod intake;
pub mod pins;
pub mod prefs;
pub mod query;
pub mod replace;
pub mod revisions;
pub mod workers;

/// Note files one import commit carries at most.
const FOLDER_IMPORT_BATCH: usize = 500;
/// Aggregate source bytes accepted by one document batch.
const DOCUMENT_SOURCE_BYTE_LIMIT: usize = 4 * 1024 * 1024;
/// Aggregate source bytes one replace review holds before and after.
const REPLACEMENT_SOURCE_BYTE_LIMIT: usize = 2 * DOCUMENT_SOURCE_BYTE_LIMIT;
/// Changed source lines one replace review displays at most.
const REPLACEMENT_LINE_LIMIT: usize = 10_000;

/// Maximum record revisions returned by one engine history page.
const HISTORY_RECORD_PAGE_ENTRIES: usize = 10;

impl query::NoteListing {
    /// The listing of one index, in listing order.
    pub fn of(index: &mneme_notes::vault::NoteIndex) -> query::NoteListing {
        query::NoteListing {
            notes: index.notes().cloned().collect(),
            total: index.total(),
            truncated: index.is_truncated(),
        }
    }
}

impl query::NoteSearch {
    /// Label one core search report with the index's revision.
    pub fn from_report(
        index: &mneme_notes::vault::NoteIndex,
        report: mneme_notes::search::Report,
    ) -> query::NoteSearch {
        query::NoteSearch {
            metadata: catalog_metadata(index.key()),
            query: report.query,
            hits: report.hits,
            scanned: report.scanned,
            total: index.total(),
            index_truncated: index.is_truncated(),
            skipped: report.skipped,
            truncated: report.truncated,
            exhaustive: report.exhaustive,
        }
    }
}

struct ReplacementReviewBuilder<'a> {
    index: &'a mneme_notes::vault::NoteIndex,
    drafts: &'a crate::model::views::persistence::DraftStore,
    find: &'a str,
    replacement: &'a str,
    source_bytes: usize,
    sources: Vec<replace::ReplacementSource>,
    changes: Vec<replace::ReplacementChange>,
}

struct ReplacementCommitInputs {
    documents: Vec<mneme_doc::BatchDocument>,
    originals: Vec<(String, Vec<u8>)>,
}

struct ReplacementText<'a> {
    find: &'a str,
    replacement: &'a str,
}

impl query::NoteLinks {
    /// Label one core link report with the index's revision.
    pub fn from_report(
        index: &mneme_notes::vault::NoteIndex,
        document: mneme_core::RecordId,
        report: mneme_notes::vault::LinkReport,
    ) -> query::NoteLinks {
        query::NoteLinks {
            metadata: catalog_metadata(index.key()),
            outgoing: report.outgoing,
            backlinks: report.backlinks,
            blocks: report.blocks,
            mentions: pending_mentions(index, document),
            outgoing_unavailable: report.outgoing_unavailable,
            scanned: report.scanned,
            total_in_scope: report.total_in_scope,
            skipped: report.skipped,
            truncated: report.truncated,
            exhaustive: report.exhaustive,
        }
    }
}

/// A workspace-level notes controller.
#[derive(Clone)]
pub struct Vault {
    root: std::path::PathBuf,
    /// Folder-vault or configuration-directory location of JSON Canvas files.
    canvas_directory: Option<std::path::PathBuf>,
    /// Local ignore setup failures and detected sync-folder warnings at open.
    folder_warning: Option<String>,
    actor: String,
    scope: mneme_core::ScopeId,
    /// Startup recovery failure, when `ensure` could not recover the workspace.
    recovery: Option<String>,
    /// The recovery a note open runs: startup recovery until this vault has run
    /// it successfully, then only the resumption of pending publications.
    note_recovery: crate::model::opening::OpenRecovery,
    /// Verified-record facts every handle this vault opens shares, so a note
    /// reopened through the same vault does not verify the workspace again
    /// (DesktopAudit-10).
    cache: mneme_store::SharedRecordCache,
    /// The note index this vault last served, shared by its clones, so a
    /// later read updates it from the records later commits changed instead
    /// of reading and parsing every note again. The slot holds a shared
    /// value: a read clones the pointer and releases the lock, and a refresh
    /// replaces it only with a newer index, so concurrent readers keep the
    /// served base while another refresh runs. The slot also numbers draft
    /// observations, so of two reads of one revision the one that sampled
    /// the draft store later wins.
    index_cache: std::sync::Arc<std::sync::Mutex<IndexSlot>>,
}

/// How [`Vault::refresh_index`] produced the index it returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexRefresh {
    /// The cached index already described the current revision; only draft
    /// flags were read again.
    Cached,
    /// The cached index was updated from the records the later commits
    /// changed: the notes in `reread` were read and indexed again and the
    /// notes in `dropped` left the index.
    Updated {
        reread: Vec<mneme_core::RecordId>,
        dropped: Vec<mneme_core::RecordId>,
    },
    /// Every note was read and indexed again, for the stated reason.
    Rebuilt(String),
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Vault")
            .field("root", &self.root)
            .field("canvas_directory", &self.canvas_directory)
            .field("actor", &self.actor)
            .field("scope", &self.scope)
            .field("recovery", &self.recovery)
            .finish_non_exhaustive()
    }
}

/// Resolve the desktop's default workspace root.
///
/// Order: `MNEME_WORKSPACE`, then `$XDG_DATA_HOME/mneme`, then
/// `$HOME/.local/share/mneme`, then `./mneme`.
pub(crate) fn default_workspace_path(
    read_env: impl Fn(&'static str) -> Option<std::ffi::OsString>,
) -> std::path::PathBuf {
    creation::workspace_path_for(
        read_env("MNEME_WORKSPACE").map(std::path::PathBuf::from),
        read_env("XDG_DATA_HOME").map(std::path::PathBuf::from),
        read_env("HOME").map(std::path::PathBuf::from),
    )
}

impl Vault {
    /// The shared project-direction command and bounded context boundary.
    pub fn direction(&self) -> crate::model::direction::Service {
        crate::model::direction::Service::new(
            &self.root,
            &self.actor,
            self.scope.clone(),
            self.cache.clone(),
        )
    }

    /// Open a workspace, creating it first when the directory is missing or
    /// empty.
    ///
    /// A non-empty directory without a ledger is refused rather than
    /// initialized over unrelated files.
    pub fn ensure(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
    ) -> Result<Self, crate::model::UiError> {
        Self::ensure_with_cache(root, actor, scope, mneme_store::SharedRecordCache::new())
    }

    /// Like [`Vault::ensure`], but every handle this vault opens shares `cache`.
    pub fn ensure_with_cache(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        cache: mneme_store::SharedRecordCache,
    ) -> Result<Self, crate::model::UiError> {
        let root = root.as_ref();
        if !root.join(mneme_store::LEDGER_FILE).exists() {
            match mneme_store::Workspace::create(
                root,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            ) {
                Ok(_) => {}
                Err(mneme_store::Failure::UnsupportedLayout(message)) => {
                    return Err(crate::model::UiError::State(format!(
                        "refusing to initialize {}: {message}",
                        root.display()
                    )));
                }
                Err(error) => return Err(error.into()),
            }
        }
        let mut workspace = crate::model::open_workspace(root, &cache)?;
        let recovery = crate::model::opening::recover_workspace(
            &mut workspace,
            crate::model::opening::OpenRecovery::Startup,
        );
        let note_recovery = match recovery {
            None => crate::model::opening::OpenRecovery::Publications,
            Some(_) => crate::model::opening::OpenRecovery::Startup,
        };
        Ok(Vault {
            root: root.to_path_buf(),
            canvas_directory: None,
            folder_warning: None,
            actor: actor.into(),
            scope,
            recovery,
            note_recovery,
            cache,
            index_cache: std::sync::Arc::default(),
        })
    }

    /// Bind a vault to one workspace root and authorized scope.
    pub fn open(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
    ) -> Self {
        Self::open_with_cache(root, actor, scope, mneme_store::SharedRecordCache::new())
    }

    /// Like [`Vault::open`], but every handle this vault opens shares `cache`.
    pub fn open_with_cache(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        Vault {
            root: root.as_ref().to_path_buf(),
            canvas_directory: None,
            folder_warning: None,
            actor: actor.into(),
            scope,
            recovery: None,
            note_recovery: crate::model::opening::OpenRecovery::Startup,
            cache,
            index_cache: std::sync::Arc::default(),
        }
    }

    /// The workspace root.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    /// Open the vault of an existing folder of notes in place, creating its
    /// workspace in the folder's hidden `.mneme` directory on first use. The
    /// files stay where they are; [`Vault::sync_folder`] imports them.
    pub fn ensure_folder(
        folder: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
    ) -> Result<Self, crate::model::UiError> {
        let folder = folder.as_ref();
        if !folder.is_dir() {
            return Err(crate::model::UiError::State(format!(
                "{} is not a folder",
                folder.display()
            )));
        }
        let warning = folder::protection::prepare(folder);
        let root = folder.join(mneme_store::FOLDER_WORKSPACE_DIRECTORY);
        if !root.join(mneme_store::LEDGER_FILE).exists() {
            mneme_store::Workspace::create_for_folder(
                folder,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )?;
        }
        let mut vault = Self::ensure(root, actor, scope)?.with_canvas_directory(folder);
        vault.folder_warning = warning;
        Ok(vault)
    }

    /// An unresolved folder protection warning observed at startup.
    pub fn folder_warning(&self) -> Option<&str> {
        self.folder_warning.as_deref()
    }

    /// Open the vault of an existing folder of notes whose workspace lives at
    /// `workspace`, outside the folder, creating it on first use. A folder on a
    /// file system without advisory locks, such as Android's shared storage,
    /// keeps only its notes this way, and a sync tool never sees the workspace.
    pub fn ensure_external_folder(
        workspace: impl AsRef<std::path::Path>,
        folder: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
    ) -> Result<Self, crate::model::UiError> {
        let (workspace, folder) = (workspace.as_ref(), folder.as_ref());
        if !folder.is_dir() {
            return Err(crate::model::UiError::State(format!(
                "{} is not a folder",
                folder.display()
            )));
        }
        if !workspace.join(mneme_store::LEDGER_FILE).exists() {
            mneme_store::Workspace::create_for_external_folder(
                workspace,
                folder,
                mneme_store::WorkspaceConfig::new(
                    Box::new(mneme_store::SystemClock),
                    Box::new(mneme_store::NoFaults),
                ),
            )?;
        }
        Self::ensure(workspace, actor, scope).map(|vault| vault.with_canvas_directory(folder))
    }

    /// Set the directory holding this vault's JSON Canvas files.
    pub fn with_canvas_directory(mut self, directory: impl AsRef<std::path::Path>) -> Self {
        self.canvas_directory = Some(directory.as_ref().to_path_buf());
        self
    }

    /// The configured directory holding this vault's JSON Canvas files.
    pub fn canvas_directory(&self) -> Option<&std::path::Path> {
        self.canvas_directory.as_deref()
    }

    /// The folder whose files are this vault's notes, when the vault keeps its
    /// notes in place.
    pub fn folder(&self) -> Option<std::path::PathBuf> {
        let tree = mneme_store::payload::WorkingTree::of(&self.root).ok()?;
        (tree != mneme_store::payload::WorkingTree::Internal)
            .then(|| tree.directory(&self.root))
            .and_then(|folder| std::fs::canonicalize(folder).ok())
    }

    /// Bring a folder vault up to date with its files: walk the folder, compare
    /// it with the committed notes, and import every added or changed note
    /// file, in commits of at most 500 files. A file whose import fails is
    /// reported and skipped until its bytes change; a committed note whose file
    /// is gone is reported and stays committed; a copy a file-sync tool left
    /// beside a note is reported with how it differs from the note.
    pub fn sync_folder(
        &self,
        previous: &folder::Scan,
    ) -> Result<folder::Report, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        // Pending publications are written first, so a file Mneme has not yet
        // replaced is never read back as an external edit.
        if let Some(failure) = crate::model::opening::recover_workspace(
            &mut workspace,
            crate::model::opening::OpenRecovery::Publications,
        ) {
            return Err(crate::model::UiError::State(failure));
        }
        let unpublished = unpublished_paths(&workspace)?;
        drop(workspace);
        let mut scan = folder::walk(&self.root, previous)?;
        let refused = scan.refusals();
        let plan = mneme_notes::vault::scan::plan(&scan.found(), &self.index()?)
            .map_err(|refusal| crate::model::UiError::State(refusal.reason()))?;
        let members: Vec<mneme_doc::BatchDocument> = plan
            .added
            .iter()
            .map(|path| (path, None))
            .chain(
                plan.changed
                    .iter()
                    .map(|located| (&located.path, Some(located.document))),
            )
            .filter(|(path, _)| !unpublished.contains(*path) && !scan.is_refused(path))
            .map(|(path, document_id)| mneme_doc::BatchDocument {
                path: path.clone(),
                title: None,
                document_id,
            })
            .collect();
        let mut failed = Vec::with_capacity(members.len());
        for batch in members.chunks(FOLDER_IMPORT_BATCH) {
            for (path, reason) in self.import_folder_batch(batch)? {
                scan = scan.refusing(&path, &reason);
                failed.push((path, reason));
            }
        }
        let imported = members
            .iter()
            .filter(|member| !failed.iter().any(|(path, _)| *path == member.path));
        let (added, changed): (Vec<_>, Vec<_>) =
            imported.partition(|member| member.document_id.is_none());
        let (conflicts, missing) = self.review_folder_changes(plan)?;
        Ok(folder::Report {
            added: added.len(),
            changed: changed.len(),
            missing,
            failed,
            refused,
            conflicts,
            scan,
        })
    }

    /// Import one batch of note files as one commit. When the batch is refused,
    /// each file is imported on its own and the files that still fail are
    /// returned with their reason.
    fn import_folder_batch(
        &self,
        batch: &[mneme_doc::BatchDocument],
    ) -> Result<Vec<(String, String)>, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let base = workspace.current_revision()?;
        let members = batch
            .iter()
            .map(|member| member.path.as_str())
            .collect::<Vec<_>>()
            .join("\u{0}");
        let digest = mneme_core::ContentDigest::of_source_bytes(members.as_bytes());
        let request = mneme_doc::BatchImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: base,
            idempotency_key: format!("ui-folder-{}-{}", base.to_hex(), digest.to_hex()),
            documents: batch.to_vec(),
            policy: import_policy(),
            render_config: import_render_config(),
        };
        if mneme_doc::Documents::new(&mut workspace)
            .import_working_files(request)
            .is_ok()
        {
            return Ok(Vec::new());
        }
        let mut failed = Vec::with_capacity(batch.len());
        for member in batch {
            let base = workspace.current_revision()?;
            let request = mneme_doc::ImportRequest {
                actor: self.actor.clone(),
                scope: self.scope.clone(),
                base_revision: base,
                idempotency_key: format!("ui-folder-{}-{}", base.to_hex(), member.path),
                document_id: member.document_id,
                path: member.path.clone(),
                title: None,
                policy: import_policy(),
                render_config: import_render_config(),
            };
            if let Err(error) =
                mneme_doc::Documents::new(&mut workspace).import_working_file(request)
            {
                failed.push((member.path.clone(), error.to_string()));
            }
        }
        Ok(failed)
    }

    /// The startup recovery failure reported by [`Vault::ensure`], if any.
    pub fn recovery(&self) -> Option<&str> {
        self.recovery.as_deref()
    }

    /// The authorized scope.
    pub fn scope(&self) -> &mneme_core::ScopeId {
        &self.scope
    }

    /// The actor this vault commits as.
    pub fn actor(&self) -> &str {
        &self.actor
    }

    /// Open a workspace handle that shares this vault's verified-record cache.
    /// Image import and preview reads use the same custody path as note reads.
    pub fn open_workspace_handle(&self) -> Result<mneme_store::Workspace, crate::model::UiError> {
        crate::model::open_workspace(&self.root, &self.cache)
    }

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
    ) -> Result<(mneme_notes::vault::NoteIndex, IndexRefresh), crate::model::UiError> {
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

    /// Read the inbox of this vault's scope: the proposals waiting for a
    /// decision and what actors other than this vault's own recorded.
    pub fn inbox(&self) -> Result<crate::model::review::Inbox, crate::model::UiError> {
        self.view_reader().inbox(&self.actor)
    }

    pub(crate) fn view_reader(&self) -> crate::model::views::runtime::ViewReader {
        crate::model::views::runtime::ViewReader::open(
            &self.root,
            self.scope.clone(),
            self.cache.clone(),
        )
    }

    /// List committed notes in the authorized scope.
    ///
    /// A note whose retained source is forgotten is absent from the committed
    /// snapshot and is never listed, so an erased note leaves the vault.
    pub fn notes(&self) -> Result<query::NoteListing, crate::model::UiError> {
        Ok(query::NoteListing::of(&self.index()?))
    }

    /// Open one committed note with the shared document controller.
    pub fn open_note(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<crate::model::WorkspaceController, crate::model::UiError> {
        let mut request = crate::model::opening::ControllerOpen::with_defaults(
            &self.root,
            &self.actor,
            self.scope.clone(),
            document,
            self.cache.clone(),
        );
        request.recovery = self.note_recovery;
        crate::model::WorkspaceController::open_from(request)
    }

    /// Bring a note file from outside the vault in as a new note: its title is
    /// the file's name, its format the file's extension and its source the
    /// file's text, committed as the note's first edit. Returns the new note.
    pub fn import_note(
        &self,
        path: &std::path::Path,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let format = mneme_notes::Format::of_path(&path.to_string_lossy());
        let title = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| {
                crate::model::UiError::State(format!("{} has no usable name", path.display()))
            })?;
        let size = std::fs::metadata(path)
            .map_err(|error| crate::model::UiError::Io(error.to_string()))?
            .len();
        if size > mneme_store::payload::MAX_WORKING_FILE_BYTES {
            return Err(crate::model::UiError::State(format!(
                "{} is larger than a note may be",
                path.display()
            )));
        }
        let text = std::fs::read_to_string(path).map_err(|_| {
            crate::model::UiError::State(format!("{} is not UTF-8 text", path.display()))
        })?;
        let document = self.create_note(title, format)?;
        let mut controller = self.open_note(document)?;
        controller.set_draft(text)?;
        if controller.state().draft.is_some() {
            controller.save_draft()?;
        }
        Ok(document)
    }

    /// Create a new note in `format` and return its canonical document
    /// identity.
    ///
    /// The coordinator refuses an occupied path and commits the initial bytes
    /// before publishing the working file.
    /// If publication is not confirmed, the error reports that the note was
    /// committed rather than implying that creation was rolled back.
    pub fn create_note(
        &self,
        title: &str,
        format: mneme_notes::Format,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = validate_title(title)?;
        let initial = format.initial_source(&title);
        let slug = mneme_notes::linking::slug(&title);
        let path = format!("{slug}.{}", format.extension());
        self.create_source(creation::SourceAtPath {
            title: &title,
            path: &path,
            text: &initial,
        })
    }

    /// Create a new note whose first committed bytes are `source`, refusing a
    /// source larger than a note may be.
    pub fn create_note_from_source(
        &self,
        note: creation::AuthoredNote<'_>,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let creation::AuthoredNote {
            title,
            format,
            source,
        } = note;
        let title = validate_title(title)?;
        let path = format!(
            "{}.{}",
            mneme_notes::linking::slug(&title),
            format.extension()
        );
        self.create_source(creation::SourceAtPath {
            title: &title,
            path: &path,
            text: source,
        })
    }

    /// Create a new note at one validated relative path with authored source.
    pub fn create_note_at_path(
        &self,
        path: &str,
        note: creation::AuthoredNote<'_>,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = validate_title(note.title)?;
        let path = validate_note_path(path)?;
        if mneme_notes::Format::of_path(&path) != note.format {
            return Err(crate::model::UiError::State(format!(
                "a {} note needs a .{} path",
                note.format.label(),
                note.format.extension()
            )));
        }
        self.create_source(creation::SourceAtPath {
            title: &title,
            path: &path,
            text: note.source,
        })
    }

    /// Open the daily note at its logical path, creating it once if absent.
    pub fn open_or_create_daily(
        &self,
        note: creation::SourceAtPath<'_>,
    ) -> Result<(mneme_core::RecordId, bool), crate::model::UiError> {
        if let Some(existing) = self.index()?.at_path(note.path) {
            return Ok((existing.document, false));
        }
        self.create_note_at_path(
            note.path,
            creation::AuthoredNote {
                title: note.title,
                format: mneme_notes::Format::Markdown,
                source: note.text,
            },
        )
        .map(|document| (document, true))
    }

    /// The commit identity for exact initial bytes at one logical path.
    fn source_import_request(
        &self,
        source: &creation::SourceAtPath<'_>,
        base: mneme_core::WorkspaceRevisionId,
        bytes: &[u8],
    ) -> mneme_doc::ImportRequest {
        mneme_doc::ImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: base,
            idempotency_key: created_source_key(source, base, bytes),
            document_id: None,
            path: source.path.to_owned(),
            title: Some(source.title.to_owned()),
            policy: import_policy(),
            render_config: import_render_config(),
        }
    }

    /// Commit and publish exact initial bytes as one new note at `path`.
    fn create_source(
        &self,
        creation::SourceAtPath { title, path, text }: creation::SourceAtPath<'_>,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let source = creation::SourceAtPath { title, path, text };
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let base = workspace.current_revision()?;
        let bytes = source.text.as_bytes();
        let mut documents = mneme_doc::Documents::new(&mut workspace);
        let result = match documents
            .create_source(self.source_import_request(&source, base, bytes), bytes)
        {
            Err(error) if crate::model::may_have_committed(&error) => {
                documents.create_source(self.source_import_request(&source, base, bytes), bytes)
            }
            other => other,
        };
        let revision = result.map_err(|error| document_error(error, path))?;
        created_document(path, &revision)
    }

    /// Rename a note's title and logical path in one committed revision.
    pub fn rename_note(
        &self,
        document: mneme_core::RecordId,
        request: creation::RenameRequest<'_>,
    ) -> Result<creation::NoteChange, crate::model::UiError> {
        let creation::RenameRequest { title, path } = request;
        let title = validate_title(title)?;
        let path = validate_note_path(path)?;
        // The source bytes move unchanged, so the path must keep naming the
        // format they are written in.
        let current = self.scoped_document(document)?.path.unwrap_or_default();
        let (from, to) = (
            mneme_notes::Format::of_path(&current),
            mneme_notes::Format::of_path(&path),
        );
        if from != to {
            return Err(crate::model::UiError::State(format!(
                "a {} note cannot be renamed to a {} path; keep its .{} extension",
                from.label(),
                to.label(),
                from.extension()
            )));
        }
        self.move_note(document, &path, Some(title))
    }

    /// Move a note under the archive prefix without changing identity or source.
    pub fn archive_note(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<creation::NoteChange, crate::model::UiError> {
        let view = self.scoped_document(document)?;
        let path = view
            .path
            .ok_or_else(|| crate::model::UiError::State("note has no logical path".to_owned()))?;
        if mneme_notes::linking::is_archived_path(&path) {
            return Err(crate::model::UiError::State(
                "note is already archived".to_owned(),
            ));
        }
        let destination = format!("{}{path}", mneme_notes::linking::ARCHIVE_PREFIX);
        self.move_note(document, &destination, None)
    }

    /// Restore an archived note to the path without the archive prefix.
    pub fn restore_note(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<creation::NoteChange, crate::model::UiError> {
        let view = self.scoped_document(document)?;
        let path = view
            .path
            .ok_or_else(|| crate::model::UiError::State("note has no logical path".to_owned()))?;
        let restored = path
            .strip_prefix(mneme_notes::linking::ARCHIVE_PREFIX)
            .ok_or_else(|| crate::model::UiError::State("note is not archived".to_owned()))?;
        let restored = validate_note_path(restored)?;
        self.move_note(document, &restored, None)
    }

    /// The current document view of a note in this vault's scope; a document
    /// in another scope is denied as if absent.
    pub fn scoped_document(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<mneme_doc::DocumentView, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let view = mneme_doc::Documents::new(&mut workspace).document(document)?;
        if view.record.scope != self.scope {
            return Err(crate::model::UiError::Denied);
        }
        Ok(view)
    }

    fn move_note(
        &self,
        document: mneme_core::RecordId,
        path: &str,
        title: Option<String>,
    ) -> Result<creation::NoteChange, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let state: NoteState = self.current_note_state(&mut workspace, document)?.into();
        let mut plan = self.prepare_move(path, title, state)?;
        let committed = self.commit_move(&mut workspace, document, &mut plan, path)?;
        self.finish_move(document, path, plan, committed)
    }

    /// Check one requested move and plan the work that must commit with it.
    fn prepare_move(
        &self,
        path: &str,
        title: Option<String>,
        state: NoteState,
    ) -> Result<MovePlan, crate::model::UiError> {
        ensure_move_is_changed(path, &state, title.as_deref())?;
        let working_root = mneme_store::payload::working_directory(&self.root)?;
        ensure_move_destination(&working_root, path, &state.source)?;
        let canvas_rewrite = self.canvas_rewrite_for(path, &state)?;
        Ok(MovePlan {
            current_path: state.path,
            current_title: state.title,
            title,
            source: state.source,
            working_root,
            canvas_rewrite,
        })
    }

    /// Plan the canvas reference rewrite a committed move needs, if any.
    fn canvas_rewrite_for(
        &self,
        path: &str,
        state: &NoteState,
    ) -> Result<Option<crate::model::canvas::RewritePlan>, crate::model::UiError> {
        let Some(directory) = self.canvas_directory.as_deref() else {
            return Ok(None);
        };
        if path == state.path {
            return Ok(None);
        }
        crate::model::canvas::Store::plan_rewrite(directory, &state.path, path)
            .map(Some)
            .map_err(crate::model::UiError::State)
    }

    /// Commit the planned move and apply its canvas rewrite.
    fn commit_move(
        &self,
        workspace: &mut mneme_store::Workspace,
        document: mneme_core::RecordId,
        plan: &mut MovePlan,
        path: &str,
    ) -> Result<CommittedMove, crate::model::UiError> {
        let request = self.move_request(workspace, document, plan, path)?;
        let target = plan.title.as_deref().unwrap_or(plan.current_title.as_str());
        let updates = self.link_updates(document, target)?;
        let relinked = updates.documents.len();
        let revision = mneme_doc::Documents::new(workspace).move_with_updates(request, updates)?;
        ensure_move_reached(&revision, path)?;
        apply_canvas_rewrite(plan.canvas_rewrite.take(), path)?;
        Ok(CommittedMove { revision, relinked })
    }

    /// The move command for this view's intended destination and title.
    fn move_request(
        &self,
        workspace: &mneme_store::Workspace,
        document: mneme_core::RecordId,
        plan: &MovePlan,
        path: &str,
    ) -> Result<mneme_doc::MoveRequest, crate::model::UiError> {
        // The command identity names the move this view intended, so archiving,
        // restoring and archiving again are three distinct commands instead of
        // a replay of the first one.
        let base = workspace.current_revision()?;
        let digest = move_digest(plan, path);
        Ok(mneme_doc::MoveRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: base,
            idempotency_key: format!(
                "ui-move-{}-{}-{}",
                document.to_hex(),
                base.to_hex(),
                digest.to_hex()
            ),
            document_id: document,
            path: path.to_owned(),
            title: plan.title.clone(),
        })
    }

    /// Publish the committed move's working file and report the change.
    fn finish_move(
        &self,
        document: mneme_core::RecordId,
        path: &str,
        plan: MovePlan,
        committed: CommittedMove,
    ) -> Result<creation::NoteChange, crate::model::UiError> {
        self.publish_moved_working_file(
            &plan.working_root,
            path,
            &plan.current_path,
            &plan.source,
        )?;
        let mut change = note_change(
            document,
            path,
            plan.title,
            plan.current_title,
            committed.revision,
        )?;
        change.relinked = committed.relinked;
        Ok(change)
    }

    /// New sources for every other note whose wiki links name `document`,
    /// with those links pointed at `target`. A note whose source is not
    /// indexed keeps its links.
    fn link_updates(
        &self,
        document: mneme_core::RecordId,
        target: &str,
    ) -> Result<mneme_doc::SourceUpdates, crate::model::UiError> {
        let index = self.index()?;
        let backlinks = index
            .links(document)
            .map(|report| report.backlinks)
            .unwrap_or_default();
        let aliases: std::collections::BTreeSet<String> = index
            .aliases(document)
            .iter()
            .map(|alias| mneme_notes::linking::normalize(alias))
            .collect();
        let names_note = |candidate: &str| {
            !aliases.contains(&mneme_notes::linking::normalize(candidate))
                && index.resolve(candidate) == mneme_notes::linking::Resolution::Resolved(document)
        };
        let documents = backlinks
            .iter()
            .filter(|note| note.document != document)
            .filter_map(|note| {
                let source = index.source(note.document)?;
                let format = mneme_notes::Format::of_path(&note.path);
                let rewritten =
                    mneme_notes::linking::rewrite::retarget(source, format, &names_note, target)?;
                Some(mneme_doc::SourceUpdate {
                    document_id: note.document,
                    bytes: rewritten.into_bytes(),
                })
            })
            .collect();
        Ok(mneme_doc::SourceUpdates {
            policy: import_policy(),
            render_config: import_render_config(),
            documents,
        })
    }

    /// Set property `name` of a note other than the one being edited to
    /// `value`, committing the change; a note with unsaved changes is
    /// refused so its draft is never overwritten. Returns the note's title.
    pub fn set_property(
        &self,
        document: mneme_core::RecordId,
        name: &str,
        value: &str,
    ) -> Result<String, crate::model::UiError> {
        let mut controller = self.open_note(document)?;
        let title = controller.state().title.clone();
        ensure_no_note_draft(&controller, "open it to change its properties")?;
        let format = mneme_notes::Format::of_path(&controller.state().path);
        let updated =
            mneme_notes::vault::properties::set(controller.draft_source(), format, name, value)
                .ok_or_else(|| {
                    crate::model::UiError::State(
                        "a property is one line, named with letters, digits, spaces, - and _"
                            .to_owned(),
                    )
                })?;
        controller.set_draft(updated)?;
        controller.save_draft()?;
        Ok(title)
    }

    /// Toggle one unchanged checklist item in another note and commit it.
    /// Unsaved drafts are refused rather than replaced by the indexed source.
    pub fn toggle_task(
        &self,
        document: mneme_core::RecordId,
        expected: &mneme_notes::editing::tasks::Item,
    ) -> Result<String, crate::model::UiError> {
        let mut controller = self.open_note(document)?;
        let title = controller.state().title.clone();
        if controller.state().draft.is_some() {
            return Err(crate::model::UiError::State(format!(
                "\"{title}\" has unsaved changes; open it to change its tasks"
            )));
        }
        let source = controller.draft_source().to_owned();
        let format = mneme_notes::Format::of_path(&controller.state().path);
        let is_current = mneme_notes::editing::tasks::items(&source, format)
            .iter()
            .any(|item| item == expected);
        if !is_current {
            return Err(crate::model::UiError::State(format!(
                "a task in \"{title}\" changed; reload the task view before ticking it"
            )));
        }
        let updated =
            mneme_notes::editing::tasks::toggle(&source, expected.line).ok_or_else(|| {
                crate::model::UiError::State(format!(
                    "a task in \"{title}\" changed; reload the task view before ticking it"
                ))
            })?;
        controller.set_draft(updated)?;
        controller.save_draft()?;
        Ok(title)
    }

    /// Forget a note and return the managed cleanup outcome. A durable barrier
    /// may withdraw the note even when a working copy cannot be purged.
    pub fn delete_note(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<mneme_retention::Outcome, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let reads = mneme_doc::Documents::new(&mut workspace).current_reads()?;
        let view = reads.document(document)?;
        if view.record.scope != self.scope {
            return Err(crate::model::UiError::Denied);
        }
        self.forget_note_version(&mut workspace, document, view.source, reads.revision())
    }

    fn forget_note_version(
        &self,
        workspace: &mut mneme_store::Workspace,
        document: mneme_core::RecordId,
        source: mneme_doc::SourcePin,
        base: mneme_core::WorkspaceRevisionId,
    ) -> Result<mneme_retention::Outcome, crate::model::UiError> {
        mneme_retention::Engine::new(workspace)
            .execute(mneme_retention::Request {
                actor: self.actor.clone(),
                scope: self.scope.clone(),
                base_revision: base,
                idempotency_key: format!("ui-delete-{}-{}", document.to_hex(), base.to_hex()),
                operation: mneme_retention::OperationKind::Forget,
                selector: mneme_retention::Selector::Source(source.source),
                effective: None,
                policy: mneme_retention::Policy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            })
            .map_err(|error| crate::model::UiError::State(error.to_string()))
    }

    /// Read one note's current path, title and source, refusing a foreign scope.
    fn current_note_state(
        &self,
        workspace: &mut mneme_store::Workspace,
        document: mneme_core::RecordId,
    ) -> Result<(String, String, Vec<u8>), crate::model::UiError> {
        let documents = mneme_doc::Documents::new(workspace);
        let view = documents.document(document)?;
        if view.record.scope != self.scope {
            return Err(crate::model::UiError::Denied);
        }
        let path = view
            .path
            .ok_or_else(|| crate::model::UiError::State("note has no logical path".to_owned()))?;
        let title = view.title.clone();
        let source = documents.source_bytes(document)?;
        Ok((path, title, source))
    }

    /// Publish a committed move's working file and drop the old one when equal.
    ///
    /// Only the working copy is published here, after the move committed. A
    /// failure is reported as the committed-but-unpublished state instead of an
    /// I/O error that reads like a rejected move, and the old working file is
    /// kept so the note still has a readable copy at its old path.
    fn publish_moved_working_file(
        &self,
        working_root: &std::path::Path,
        path: &str,
        current_path: &str,
        source: &[u8],
    ) -> Result<(), crate::model::UiError> {
        if let Err(error) = mneme_store::payload::publish_working_file(&self.root, path, source) {
            return Err(crate::model::UiError::State(format!(
                "the move to {path} was committed but its working file was not published: {error}"
            )));
        }
        let old = working_root.join(current_path);
        if old != working_root.join(path)
            && old.exists()
            && std::fs::read(&old).ok().as_deref() == Some(source)
        {
            match std::fs::remove_file(&old) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(crate::model::UiError::Io(error.to_string())),
            }
        }
        Ok(())
    }

    /// Search titles, paths, and committed sources of every authorized note.
    ///
    /// Results are one hit per note with the strongest matching field. The
    /// result reports skipped notes and whether the result set was cut; it
    /// never claims factual absence.
    #[allow(unknown_lints, usize_in_public_api)] // result limits mirror collection lengths
    pub fn search_notes(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<query::NoteSearch, crate::model::UiError> {
        let query = mneme_notes::search::validated_query(query)
            .map_err(|refusal| crate::model::UiError::State(refusal.reason()))?;
        let index = self.index()?;
        let report = mneme_notes::search::run(&index, &query, limit)
            .map_err(|refusal| crate::model::UiError::State(refusal.reason()))?;
        Ok(query::NoteSearch::from_report(&index, report))
    }

    /// Preview a literal replacement in every note matched by an exhaustive query.
    pub fn preview_replace(
        &self,
        request: replace::PreviewRequest<'_>,
    ) -> Result<replace::ReplacementPreview, crate::model::UiError> {
        let replace::PreviewRequest {
            query,
            find,
            replacement,
        } = request;
        validate_replacement_text(find, replacement)?;
        let index = self.index()?;
        let report =
            mneme_notes::search::run(&index, query, mneme_notes::search::SEARCH_RESULT_LIMIT)
                .map_err(|refusal| crate::model::UiError::State(refusal.reason()))?;
        require_exhaustive_replacement_search(&index, &report)?;
        self.preview_from_report(&index, report, ReplacementText { find, replacement })
    }

    fn preview_from_report(
        &self,
        index: &mneme_notes::vault::NoteIndex,
        report: mneme_notes::search::Report,
        text: ReplacementText<'_>,
    ) -> Result<replace::ReplacementPreview, crate::model::UiError> {
        let drafts = crate::model::views::persistence::DraftStore::new(&self.root);
        let mut review = ReplacementReviewBuilder {
            index,
            drafts: &drafts,
            find: text.find,
            replacement: text.replacement,
            source_bytes: 0,
            sources: Vec::with_capacity(report.hits.len().min(mneme_doc::MAX_BATCH_DOCUMENTS)),
            changes: Vec::new(),
        };
        for hit in report.hits {
            review.append_hit(hit)?;
        }
        finish_replacement_review(review, report.query)
    }

    /// Commit a reviewed replacement as one revision, updating the working files too.
    pub fn commit_replace(
        &self,
        preview: &replace::ReplacementPreview,
    ) -> Result<mneme_core::WorkspaceRevisionId, crate::model::UiError> {
        validate_replacement_preview(preview)?;
        let mut workspace = self.workspace_for_replacement()?;
        let index = self.index()?;
        let metadata = catalog_metadata(index.key());
        let base_revision = workspace.current_revision()?;
        verify_replacement_revision(&metadata, &self.scope, base_revision, preview)?;
        let drafts = crate::model::views::persistence::DraftStore::new(&self.root);
        let ReplacementCommitInputs {
            documents,
            originals,
        } = replacement_commit_inputs(&self.root, &index, &drafts, preview)?;
        let request =
            replacement_batch_request(&self.actor, &self.scope, base_revision, preview, documents);
        self.stage_replacement(&mut workspace, request, &originals, &preview.sources)
    }

    fn workspace_for_replacement(&self) -> Result<mneme_store::Workspace, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        if let Some(failure) = crate::model::opening::recover_workspace(
            &mut workspace,
            crate::model::opening::OpenRecovery::Publications,
        ) {
            return Err(crate::model::UiError::State(failure));
        }
        Ok(workspace)
    }

    fn stage_replacement(
        &self,
        workspace: &mut mneme_store::Workspace,
        request: mneme_doc::BatchImportRequest,
        originals: &[(String, Vec<u8>)],
        sources: &[replace::ReplacementSource],
    ) -> Result<mneme_core::WorkspaceRevisionId, crate::model::UiError> {
        stage_replacement_files(&self.root, originals, sources)?;
        commit_replacement_batch(workspace, request, &self.root, originals, sources)
    }

    /// Derive outgoing links and backlinks for one committed note.
    pub fn links_for(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<query::NoteLinks, crate::model::UiError> {
        let index = self.index()?;
        let report = index.links(document).ok_or(crate::model::UiError::Denied)?;
        let mut links = query::NoteLinks::from_report(&index, document, report);
        links.mentions = index
            .unlinked_occurrences(document)
            .ok_or(crate::model::UiError::Denied)?;
        Ok(links)
    }

    /// Turn one exact listed occurrence into a committed wiki link.
    ///
    /// Both the catalog revision and source bytes must still match the
    /// occurrence. A note with a recoverable draft is refused rather than
    /// overwritten.
    pub fn link_mention(
        &self,
        target: mneme_core::RecordId,
        occurrence: &mneme_notes::linking::mentions::Occurrence,
    ) -> Result<String, crate::model::UiError> {
        let index = self.index()?;
        if index.key().revision != occurrence.revision {
            return Err(crate::model::UiError::Conflict(
                "the vault changed since this mention was listed; refresh Links before linking it"
                    .to_owned(),
            ));
        }
        let target = index.note(target).ok_or(crate::model::UiError::Denied)?;
        let source_note = index
            .note(occurrence.note.document)
            .ok_or(crate::model::UiError::Denied)?;
        let indexed_source = index.source(source_note.document).ok_or_else(|| {
            crate::model::UiError::State("the mentioned note source is unavailable".to_owned())
        })?;
        if mneme_core::ContentDigest::of_source_bytes(indexed_source.as_bytes())
            != occurrence.source_digest
            || indexed_source.get(occurrence.start..occurrence.end)
                != Some(occurrence.text.as_str())
        {
            return Err(stale_mention());
        }
        self.commit_mention(target.title.as_str(), occurrence, indexed_source)
    }

    /// Re-open and compare the source, then commit the one replacement.
    fn commit_mention(
        &self,
        target_title: &str,
        occurrence: &mneme_notes::linking::mentions::Occurrence,
        indexed_source: &str,
    ) -> Result<String, crate::model::UiError> {
        let mut controller = self.open_note(occurrence.note.document)?;
        let state = controller.state();
        ensure_no_note_draft(
            &controller,
            "save or discard its draft before linking this mention",
        )?;
        if state.revision != occurrence.revision
            || state.source != indexed_source
            || mneme_core::ContentDigest::of_source_bytes(state.source.as_bytes())
                != occurrence.source_digest
            || state.source.get(occurrence.start..occurrence.end) != Some(occurrence.text.as_str())
        {
            return Err(stale_mention());
        }
        let replacement = if occurrence.text == target_title {
            format!("[[{target_title}]]")
        } else {
            format!("[[{target_title}|{}]]", occurrence.text)
        };
        let mut updated = String::with_capacity(
            state
                .source
                .len()
                .saturating_add(replacement.len())
                .saturating_sub(occurrence.end.saturating_sub(occurrence.start)),
        );
        updated.push_str(&state.source[..occurrence.start]);
        updated.push_str(&replacement);
        updated.push_str(&state.source[occurrence.end..]);
        let source_title = state.title.clone();
        controller.set_draft(updated)?;
        controller.save_draft()?;
        Ok(format!(
            "linked the mention in \"{source_title}\" to \"{target_title}\""
        ))
    }

    /// Read one bounded page of retained committed versions for a note.
    pub fn history_page(
        &self,
        document: mneme_core::RecordId,
        before_sequence: Option<u64>,
    ) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
        read_history_page(self, document, before_sequence)
    }

    /// Compare one retained version with the current editor text.
    pub fn compare_history(
        &self,
        document: mneme_core::RecordId,
        sequence: u64,
        current_text: &str,
    ) -> Result<revisions::NoteHistoryComparison, crate::model::UiError> {
        let source = self.history_source(document, sequence)?;
        let lines = mneme_notes::listing::revisions::compare(&source.text, current_text).map_err(
            |error| {
                crate::model::UiError::State(format!(
                    "history comparison unavailable: {}",
                    error.message()
                ))
            },
        )?;
        Ok(revisions::NoteHistoryComparison {
            sequence,
            revision: source.revision,
            generation: source.generation,
            source: source.text,
            lines,
        })
    }

    /// Re-read one retained version for a restore command running off-thread.
    pub fn read_history_revision(
        &self,
        document: mneme_core::RecordId,
        sequence: u64,
    ) -> Result<revisions::NoteHistorySource, crate::model::UiError> {
        let source = self.history_source(document, sequence)?;
        Ok(revisions::NoteHistorySource {
            sequence,
            revision: source.revision,
            generation: source.generation,
            source: source.text,
        })
    }

    fn history_source(
        &self,
        document: mneme_core::RecordId,
        sequence: u64,
    ) -> Result<HistorySourceRead, crate::model::UiError> {
        read_history_source(self, document, sequence)
    }

    /// Resolve a link target from unsaved draft text against every committed
    /// note in the authorized scope.
    pub fn resolve_draft_link(
        &self,
        target: &str,
    ) -> Result<mneme_notes::linking::Resolution, crate::model::UiError> {
        Ok(self.index()?.resolve(target))
    }
}

fn stale_mention() -> crate::model::UiError {
    crate::model::UiError::Conflict(
        "the mentioned note changed since this occurrence was listed; refresh Links before linking it"
            .to_owned(),
    )
}

fn ensure_no_note_draft(
    controller: &crate::model::WorkspaceController,
    action: &str,
) -> Result<(), crate::model::UiError> {
    let title = controller.state().title.clone();
    if controller.state().draft.is_some() {
        return Err(crate::model::UiError::State(format!(
            "\"{title}\" has unsaved changes; {action}"
        )));
    }
    let inventory = controller.available_drafts()?;
    if !inventory.complete {
        return Err(crate::model::UiError::State(format!(
            "could not verify whether \"{title}\" has unsaved changes; refusing this edit"
        )));
    }
    if !inventory.candidates.is_empty() {
        return Err(crate::model::UiError::State(format!(
            "\"{title}\" has unsaved changes; {action}"
        )));
    }
    Ok(())
}

fn validate_replacement_text(find: &str, replacement: &str) -> Result<(), crate::model::UiError> {
    if find.is_empty() || find.contains('\n') || find.contains('\r') {
        return Err(crate::model::UiError::State(
            "find text must be a nonempty, single-line literal".to_owned(),
        ));
    }
    if replacement.contains('\n') || replacement.contains('\r') {
        return Err(crate::model::UiError::State(
            "replacement text must be a single line".to_owned(),
        ));
    }
    Ok(())
}

impl ReplacementReviewBuilder<'_> {
    fn append_hit(&mut self, hit: mneme_notes::search::Hit) -> Result<(), crate::model::UiError> {
        let note = hit.note;
        let source = replacement_hit_source(self.index, &note)?;
        let after = source.replace(self.find, self.replacement);
        if after == source {
            return Ok(());
        }
        ensure_replacement_note_is_clean(self.drafts, &note)?;
        self.reserve_source_bytes((source.len(), after.len()))?;
        self.collect_changes(&note, (source, &after))?;
        self.sources.push(replace::ReplacementSource {
            document: note.document,
            title: note.title,
            path: note.path,
            before: source.to_owned(),
            after,
        });
        Ok(())
    }

    fn reserve_source_bytes(&mut self, sizes: (usize, usize)) -> Result<(), crate::model::UiError> {
        let (before, after) = sizes;
        self.source_bytes = self
            .source_bytes
            .saturating_add(before)
            .saturating_add(after);
        self.ensure_replacement_capacity()
    }

    fn ensure_replacement_capacity(&self) -> Result<(), crate::model::UiError> {
        if self.source_bytes > REPLACEMENT_SOURCE_BYTE_LIMIT {
            return Err(crate::model::UiError::State(
                "replace preview exceeds its 8 MiB source bound".to_owned(),
            ));
        }
        if self.sources.len() >= mneme_doc::MAX_BATCH_DOCUMENTS {
            return Err(crate::model::UiError::State(format!(
                "replace preview exceeds the {}-note batch bound",
                mneme_doc::MAX_BATCH_DOCUMENTS
            )));
        }
        Ok(())
    }

    fn collect_changes(
        &mut self,
        note: &mneme_notes::vault::NoteSummary,
        texts: (&str, &str),
    ) -> Result<(), crate::model::UiError> {
        let (source, after) = texts;
        // A literal replacement cannot introduce or remove line separators.
        // `lines` keeps LF/CRLF handling, but omits an empty final segment:
        // put it back so deleting the last line's text still gets reviewed.
        let after_lines = after.lines().chain(std::iter::once(""));
        for (line, (before, after)) in source.lines().zip(after_lines).enumerate() {
            if before == after {
                continue;
            }
            self.push_change(note, (line, before, after))?;
        }
        Ok(())
    }

    fn push_change(
        &mut self,
        note: &mneme_notes::vault::NoteSummary,
        change: (usize, &str, &str),
    ) -> Result<(), crate::model::UiError> {
        let (line, before, after) = change;
        if self.changes.len() >= REPLACEMENT_LINE_LIMIT {
            return Err(crate::model::UiError::State(format!(
                "replace preview exceeds its {REPLACEMENT_LINE_LIMIT}-line review bound"
            )));
        }
        self.changes.push(replace::ReplacementChange {
            document: note.document,
            title: note.title.clone(),
            path: note.path.clone(),
            line: line.saturating_add(1),
            before: before.to_owned(),
            after: after.to_owned(),
        });
        Ok(())
    }
}

fn replacement_hit_source<'a>(
    index: &'a mneme_notes::vault::NoteIndex,
    note: &mneme_notes::vault::NoteSummary,
) -> Result<&'a str, crate::model::UiError> {
    index.source(note.document).ok_or_else(|| {
        crate::model::UiError::State(format!(
            "replace preview could not read {}'s committed source",
            note.title
        ))
    })
}

fn require_exhaustive_replacement_search(
    index: &mneme_notes::vault::NoteIndex,
    report: &mneme_notes::search::Report,
) -> Result<(), crate::model::UiError> {
    if report.exhaustive {
        return Ok(());
    }
    let reason = if index.is_truncated() {
        "the vault index reached its note bound"
    } else if !report.skipped.is_empty() {
        "one or more note sources could not be searched"
    } else {
        "the search result bound was reached"
    };
    Err(crate::model::UiError::State(format!(
        "replace preview requires exhaustive search; {reason}"
    )))
}

fn ensure_replacement_note_is_clean(
    drafts: &crate::model::views::persistence::DraftStore,
    note: &mneme_notes::vault::NoteSummary,
) -> Result<(), crate::model::UiError> {
    let inventory = drafts.discover(note.document);
    if !inventory.complete {
        return Err(crate::model::UiError::State(format!(
            "replace refused for {}: its draft inventory is incomplete",
            note.title
        )));
    }
    if !inventory.candidates.is_empty() || note.pending_draft {
        return Err(crate::model::UiError::State(format!(
            "replace refused for {}: it has unsaved changes (draft)",
            note.title
        )));
    }
    Ok(())
}

/// The links panel's mention scan has not run for this index yet.
fn pending_mentions(
    index: &mneme_notes::vault::NoteIndex,
    document: mneme_core::RecordId,
) -> mneme_notes::linking::mentions::ScanReport {
    mneme_notes::linking::mentions::ScanReport {
        target: document,
        occurrences: Vec::new(),
        scanned: 0,
        total_in_scope: index.total(),
        skipped: Vec::new(),
        truncated: false,
        exhaustive: false,
    }
}

fn validate_replacement_preview(
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    ensure_replacement_review_present(preview)?;
    ensure_replacement_review_bounded(preview)?;
    Ok(())
}

fn ensure_replacement_review_present(
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    if preview.sources.is_empty() || preview.changes.is_empty() {
        return Err(crate::model::UiError::State(
            "replace review has no changes".to_owned(),
        ));
    }
    Ok(())
}

fn ensure_replacement_review_bounded(
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    if preview.sources.len() > mneme_doc::MAX_BATCH_DOCUMENTS
        || preview.changes.len() > REPLACEMENT_LINE_LIMIT
    {
        return Err(crate::model::UiError::State(
            "replace review exceeds its committed bounds".to_owned(),
        ));
    }
    if replacement_source_bytes(preview) > REPLACEMENT_SOURCE_BYTE_LIMIT {
        return Err(crate::model::UiError::State(
            "replace review exceeds its committed source bound".to_owned(),
        ));
    }
    Ok(())
}

fn replacement_source_bytes(preview: &replace::ReplacementPreview) -> usize {
    preview.sources.iter().fold(0_usize, |total, source| {
        total
            .saturating_add(source.before.len())
            .saturating_add(source.after.len())
    })
}

fn verify_replacement_revision(
    metadata: &crate::model::views::ViewMetadata,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    preview: &replace::ReplacementPreview,
) -> Result<(), crate::model::UiError> {
    if metadata.revision != preview.metadata.revision
        || metadata.generation != preview.metadata.generation
        || metadata.scope != *scope
        || base_revision != metadata.revision
    {
        return Err(crate::model::UiError::Conflict(
            "the vault changed after the replacement review; preview it again".to_owned(),
        ));
    }
    Ok(())
}

fn replacement_commit_inputs(
    root: &std::path::Path,
    index: &mneme_notes::vault::NoteIndex,
    drafts: &crate::model::views::persistence::DraftStore,
    preview: &replace::ReplacementPreview,
) -> Result<ReplacementCommitInputs, crate::model::UiError> {
    let mut inputs = ReplacementCommitInputs {
        documents: Vec::with_capacity(preview.sources.len()),
        originals: Vec::with_capacity(preview.sources.len()),
    };
    for source in &preview.sources {
        let (document, original) = replacement_commit_input(root, index, drafts, source)?;
        inputs.documents.push(document);
        inputs.originals.push(original);
    }
    Ok(inputs)
}

fn replacement_commit_input(
    root: &std::path::Path,
    index: &mneme_notes::vault::NoteIndex,
    drafts: &crate::model::views::persistence::DraftStore,
    source: &replace::ReplacementSource,
) -> Result<(mneme_doc::BatchDocument, (String, Vec<u8>)), crate::model::UiError> {
    let note = index.note(source.document).ok_or_else(|| {
        crate::model::UiError::Conflict(format!(
            "{} is no longer in the reviewed vault index",
            source.title
        ))
    })?;
    if note.path != source.path
        || note.title != source.title
        || index.source(source.document) != Some(source.before.as_str())
    {
        return Err(crate::model::UiError::Conflict(format!(
            "{} changed after the replacement review; preview it again",
            source.title
        )));
    }
    ensure_replacement_note_is_clean(drafts, note)?;
    let current =
        mneme_store::payload::read_working_file(root, &source.path)?.ok_or_else(|| {
            crate::model::UiError::Conflict(format!(
                "{} has no managed working file; sync the folder and preview again",
                source.title
            ))
        })?;
    if current != source.before.as_bytes() {
        return Err(crate::model::UiError::Conflict(format!(
            "{}'s working file differs from its committed source; sync and preview again",
            source.title
        )));
    }
    Ok((
        mneme_doc::BatchDocument {
            path: source.path.clone(),
            title: Some(source.title.clone()),
            document_id: Some(source.document),
        },
        (source.path.clone(), current),
    ))
}

fn replacement_batch_request(
    actor: &str,
    scope: &mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
    preview: &replace::ReplacementPreview,
    documents: Vec<mneme_doc::BatchDocument>,
) -> mneme_doc::BatchImportRequest {
    let capacity = preview.sources.iter().fold(0_usize, |total, source| {
        total
            .saturating_add(3 * std::mem::size_of::<u64>())
            .saturating_add(mneme_core::RecordId::LENGTH.saturating_mul(2))
            .saturating_add(source.path.len())
            .saturating_add(source.after.len())
    });
    let mut fingerprint = Vec::with_capacity(capacity);
    for source in &preview.sources {
        append_fingerprint_field(&mut fingerprint, source.document.to_hex().as_bytes());
        append_fingerprint_field(&mut fingerprint, source.path.as_bytes());
        append_fingerprint_field(&mut fingerprint, source.after.as_bytes());
    }
    let digest = mneme_core::ContentDigest::of_source_bytes(&fingerprint);
    mneme_doc::BatchImportRequest {
        actor: actor.to_owned(),
        scope: scope.clone(),
        base_revision,
        idempotency_key: format!(
            "ui-search-replace-{}-{}",
            base_revision.to_hex(),
            digest.to_hex()
        ),
        documents,
        policy: import_policy(),
        render_config: import_render_config(),
    }
}

fn append_fingerprint_field(fingerprint: &mut Vec<u8>, value: &[u8]) {
    // Source and path bounds keep every field well below u64::MAX.
    let length = (value.len() as u64).to_be_bytes();
    fingerprint.extend_from_slice(&length);
    fingerprint.extend_from_slice(value);
}

fn stage_replacement_files(
    root: &std::path::Path,
    originals: &[(String, Vec<u8>)],
    sources: &[replace::ReplacementSource],
) -> Result<(), crate::model::UiError> {
    for (position, source) in sources.iter().enumerate() {
        if let Err(error) =
            mneme_store::payload::publish_working_file(root, &source.path, source.after.as_bytes())
        {
            let rollback = restore_replacement_files(root, originals, sources, position + 1);
            return Err(crate::model::UiError::State(match rollback {
                Some(rollback) => format!(
                    "could not stage {} for replacement: {error}; rollback also failed: {rollback}",
                    source.path
                ),
                None => format!("could not stage {} for replacement: {error}", source.path),
            }));
        }
    }
    Ok(())
}

fn commit_replacement_batch(
    workspace: &mut mneme_store::Workspace,
    request: mneme_doc::BatchImportRequest,
    root: &std::path::Path,
    originals: &[(String, Vec<u8>)],
    sources: &[replace::ReplacementSource],
) -> Result<mneme_core::WorkspaceRevisionId, crate::model::UiError> {
    let outcome = mneme_doc::Documents::new(workspace).import_working_files(request.clone());
    let revisions = match outcome {
        Ok(revisions) => revisions,
        Err(error) if crate::model::may_have_committed(&error) => {
            match mneme_doc::Documents::new(workspace).import_working_files(request) {
                Ok(revisions) => revisions,
                Err(retry) => {
                    return Err(crate::model::UiError::State(format!(
                        "replace commit result is uncertain; staged files were kept for recovery: {retry}"
                    )));
                }
            }
        }
        Err(error) => {
            let rollback = restore_replacement_files(root, originals, sources, originals.len());
            return Err(crate::model::UiError::State(match rollback {
                Some(rollback) => format!(
                    "replace was not committed: {error}; restoring staged files also failed: {rollback}"
                ),
                None => format!("replace was not committed: {error}"),
            }));
        }
    };
    revisions
        .first()
        .map(|revision| revision.workspace_revision)
        .ok_or_else(|| {
            crate::model::UiError::State(
                "replace batch committed without a revision receipt".to_owned(),
            )
        })
}

/// Restore only files that still contain this operation's staged bytes.
fn restore_replacement_files(
    root: &std::path::Path,
    originals: &[(String, Vec<u8>)],
    sources: &[replace::ReplacementSource],
    count: usize,
) -> Option<String> {
    let bounded_count = count.min(originals.len()).min(sources.len());
    let mut failures = Vec::with_capacity(bounded_count);
    for position in (0..bounded_count).rev() {
        let (path, before) = &originals[position];
        let after = &sources[position].after;
        match mneme_store::payload::read_working_file(root, path) {
            Ok(Some(current)) if current == after.as_bytes() => {
                if let Err(error) = mneme_store::payload::publish_working_file(root, path, before) {
                    failures.push(format!("{path}: {error}"));
                }
            }
            Ok(Some(current)) if current == *before => {}
            Ok(_) => failures.push(format!(
                "{path}: working file changed during rollback and was kept"
            )),
            Err(error) => failures.push(format!("{path}: {error}")),
        }
    }
    (!failures.is_empty()).then(|| failures.join("; "))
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

/// The index a vault and its clones served last, and the number of the last
/// draft observation a read made.
#[derive(Default)]
struct IndexSlot {
    cached: Option<std::sync::Arc<CachedIndex>>,
    observations: u64,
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
    media: std::sync::Arc<MediaReaders>,
    bounds: DocumentBounds,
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

/// The recognition records that reach each capture's selected text, kept
/// apart from the notes reading sources, so a change to any candidate
/// output of a capture, selected or an alternative, schedules every note
/// embedding that capture, under the selection before the change and after.
///
/// - `runs`: each recognition run, with the text it outputs and the capture
///   it reads;
/// - `outputs`: each text any run outputs, with the runs naming it, so the
///   captures a text is a candidate of are known whether or not it is
///   selected;
/// - `segments`: each recognition segment, with the text it aligns;
/// - `through`: each source a segment's location is mapped through on its
///   way to the capture, with those captures.
///
/// `through` is read from a recognized-text view. A segment added without
/// one, located on media other than its capture, leaves it unknown
/// (`chains_known` false) until the next such view.
#[derive(Clone, Debug, Default)]
struct MediaReaders {
    runs: std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RecordId, mneme_core::RecordId),
    >,
    outputs: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    segments: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordId>,
    through: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    chains_known: bool,
}

impl MediaReaders {
    /// Every run and segment `view` holds, with the location chains of the
    /// segments when `view` is the view recognized text is read through.
    fn of_view(view: &mneme_memory::View, has_chains: bool) -> MediaReaders {
        let mut media = MediaReaders {
            chains_known: has_chains,
            ..MediaReaders::default()
        };
        let records = &view.snapshot().records;
        for record in records {
            if record.kind == mneme_core::RecordKind::RecognitionRun
                && let Ok(run) = mneme_memory::RecognitionRunView::parse(record.clone())
            {
                media.add_run(&run);
            }
        }
        for record in records {
            if record.kind != mneme_core::RecordKind::RecognitionSegment {
                continue;
            }
            let Ok(segment) = mneme_memory::RecognitionSegmentView::parse(record.clone()) else {
                continue;
            };
            media
                .segments
                .insert(segment.record.record_id, segment.text_source.source());
            if has_chains {
                let captures = media.captures_of_text(segment.text_source.source());
                for source in location_chain(view, segment.media_source) {
                    media
                        .through
                        .entry(source)
                        .or_default()
                        .extend(captures.iter().copied());
                }
            }
        }
        media
    }

    fn add_run(&mut self, run: &mneme_memory::RecognitionRunView) {
        let record = run.record.record_id;
        self.runs
            .insert(record, (run.output.source(), run.input.source()));
        self.outputs
            .entry(run.output.source())
            .or_default()
            .insert(record);
    }

    fn remove_run(&mut self, record: mneme_core::RecordId) {
        let Some((output, _)) = self.runs.remove(&record) else {
            return;
        };
        if let Some(runs) = self.outputs.get_mut(&output) {
            runs.remove(&record);
            if runs.is_empty() {
                self.outputs.remove(&output);
            }
        }
    }

    /// The captures `text` is a candidate output of, through any run.
    fn captures_of_text(
        &self,
        text: mneme_core::RecordId,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        self.outputs
            .get(&text)
            .into_iter()
            .flatten()
            .filter_map(|run| self.runs.get(run).map(|(_, capture)| *capture))
            .collect()
    }

    /// The captures whose selection a change to `record` may change: as a
    /// candidate text, a run, a segment, or a source a segment is located
    /// through.
    fn captures_reached(
        &self,
        record: mneme_core::RecordId,
    ) -> std::collections::BTreeSet<mneme_core::RecordId> {
        let mut captures = self.captures_of_text(record);
        if let Some((output, capture)) = self.runs.get(&record) {
            captures.insert(*capture);
            captures.extend(self.captures_of_text(*output));
        }
        if let Some(text) = self.segments.get(&record) {
            captures.extend(self.captures_of_text(*text));
        }
        captures.extend(self.through.get(&record).into_iter().flatten().copied());
        captures
    }

    /// Whether any map names `record`.
    fn knows(&self, record: mneme_core::RecordId) -> bool {
        self.runs.contains_key(&record)
            || self.outputs.contains_key(&record)
            || self.segments.contains_key(&record)
            || self.through.contains_key(&record)
    }

    /// The maps after `changes`, read from the changed records alone and
    /// shared unchanged when no run or segment changed. A run or segment
    /// that cannot be read is skipped, as the engine skips it when it
    /// selects recognized text. The location chains of the segments added
    /// are not followed here: a segment located on media other than its
    /// capture leaves the chains unknown.
    fn after(
        media: &std::sync::Arc<MediaReaders>,
        changes: &mneme_store::RevisionDelta,
    ) -> std::sync::Arc<MediaReaders> {
        let is_recognition = |kind: mneme_core::RecordKind| {
            matches!(
                kind,
                mneme_core::RecordKind::RecognitionRun | mneme_core::RecordKind::RecognitionSegment
            )
        };
        let changed = changes
            .removed
            .iter()
            .map(|record| record.kind)
            .chain(changes.added.iter().map(|record| record.kind))
            .any(is_recognition);
        if !changed {
            return std::sync::Arc::clone(media);
        }
        let mut next = (**media).clone();
        for record in &changes.removed {
            if record.kind == mneme_core::RecordKind::RecognitionRun {
                next.remove_run(record.record_id);
            } else if record.kind == mneme_core::RecordKind::RecognitionSegment {
                next.segments.remove(&record.record_id);
            }
        }
        for record in changes
            .added
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::RecognitionRun)
        {
            if let Ok(run) = mneme_memory::RecognitionRunView::parse(record.clone()) {
                next.add_run(&run);
            }
        }
        for record in changes
            .added
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::RecognitionSegment)
        {
            let Ok(segment) = mneme_memory::RecognitionSegmentView::parse(record.clone()) else {
                continue;
            };
            let text = segment.text_source.source();
            next.segments.insert(record.record_id, text);
            if !next
                .captures_of_text(text)
                .contains(&segment.media_source.source())
            {
                next.chains_known = false;
            }
        }
        std::sync::Arc::new(next)
    }
}

/// The sources a segment located on `media` is mapped through toward its
/// capture, as [`mneme_memory::View::location_on_capture`] walks them: the
/// media itself, then each processed derivative's origin, up to the first
/// step the view cannot read, which is kept too since a change to it may
/// make the walk go on.
fn location_chain(
    view: &mneme_memory::View,
    media: mneme_core::SourcePin,
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let mut chain = std::collections::BTreeSet::new();
    let mut pin = media;
    for _ in 0..=MEDIA_TRANSFORM_STEPS {
        chain.insert(pin.source());
        match view
            .source_at(pin.source(), pin.revision())
            .ok()
            .and_then(|step| step.derived_from)
        {
            Some(parent) => pin = parent,
            None => break,
        }
    }
    chain
}

/// What a full document read of a revision refuses, kept so a delta refuses
/// the same revisions and the full read reports them: a revision holding
/// more records than one document context admits, two current documents of
/// any scope sharing one logical path, an unreadable changed document, or a
/// document of any scope whose unpinned source is missing.
#[derive(Clone, Debug)]
struct DocumentBounds {
    /// The records the revision holds, as a snapshot lists them.
    records: usize,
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
}

impl DocumentBounds {
    fn of_reads(reads: &mneme_doc::DocumentReads) -> DocumentBounds {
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
        DocumentBounds {
            records: reads.snapshot().records.len(),
            paths: std::sync::Arc::new(paths),
            path_of: std::sync::Arc::new(path_of),
            unpinned: std::sync::Arc::new(unpinned),
            unpinned_readers: std::sync::Arc::new(unpinned_readers),
        }
    }

    /// The bounds after `changes`, or why a full read must decide the later
    /// revision. Only the changed records are read: the record count moves
    /// by the records the delta adds and removes, and the path and source
    /// maps by the changed documents, each copied only when it changes. A
    /// source record leaving the workspace is looked up among the documents
    /// reading it unpinned.
    fn after(
        &self,
        changes: &mneme_store::RevisionDelta,
        workspace: &mneme_store::Workspace,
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
        if records > CONTEXT_RECORD_BOUND {
            return Err(format!(
                "the revision holds {records} records, beyond the {CONTEXT_RECORD_BOUND}-record bound of one document read"
            ));
        }
        let mut placed = std::collections::BTreeMap::new();
        let mut reads = std::collections::BTreeMap::new();
        for record in &changes.added {
            if record.kind != mneme_core::RecordKind::Document {
                continue;
            }
            let Ok(view) = mneme_doc::DocumentView::parse(record.clone()) else {
                return Err("a changed document is not readable".to_owned());
            };
            if !view.source_is_pinned {
                let source = workspace.current_record(view.source.source);
                if !matches!(&source, Ok(Some(source)) if source.kind == mneme_core::RecordKind::SourceRevision)
                {
                    return Err("a changed document's source is missing".to_owned());
                }
                reads.insert(record.record_id, view.source.source);
            }
            placed.insert(record.record_id, view.path);
        }
        let mut next = self.clone();
        next.records = records;
        next.unpinned_after(changes, reads)?;
        let mut moved: std::collections::BTreeMap<mneme_core::RecordId, Option<String>> = changes
            .removed
            .iter()
            .filter(|record| record.kind == mneme_core::RecordKind::Document)
            .map(|record| (record.record_id, None))
            .collect();
        moved.extend(placed);
        moved.retain(|document, path| self.path_of.get(document) != path.as_ref());
        if moved.is_empty() {
            return Ok(next);
        }
        let paths = std::sync::Arc::make_mut(&mut next.paths);
        let path_of = std::sync::Arc::make_mut(&mut next.path_of);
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
        Ok(next)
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

/// One refresh attempt's outcome.
enum Attempt {
    Served(mneme_notes::vault::NoteIndex, IndexRefresh),
    /// The workspace moved under the attempt; everything it read is discarded.
    Moved(String),
}

/// What one attempt read before it is checked against the workspace.
enum Read {
    Candidate(Box<CachedIndex>, IndexRefresh),
    Moved(String),
}

fn candidate(cached: CachedIndex, refresh: IndexRefresh) -> Read {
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
/// refuses the committed state, or the workspace kept moving under every
/// attempt. Every holder of an earlier index, the vault's cache and the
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
    )
}

impl Vault {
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

    /// Number one observation of the draft store, taken right before a read
    /// samples it; later observations number higher.
    fn observe_drafts(&self) -> u64 {
        let mut slot = self
            .index_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.observations = slot.observations.saturating_add(1);
        slot.observations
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
    /// Not every writer that changes what may be served takes the lock the
    /// guard opposes: marking a restore pending (`Workspace::open_restored`)
    /// and merging portable retention (`merge_portable_retention`, from
    /// portable ingest) commit their SQLite transactions without it, and a
    /// key puncture records its barrier without it. So after the index is
    /// cached, one more handle is opened, which reads the restore marker
    /// anew, and the state is read again before the index is returned: when
    /// any of it moved, the index is withdrawn from the cache and discarded,
    /// or the engine's denial is returned. The index is served only as of a
    /// moment no such writer had landed; a writer landing later changes a
    /// token the next read compares, so the cached index is not reused.
    /// Closing the window entirely needs those writers to take the
    /// workspace's exclusive lock, which belongs to the engine.
    ///
    /// The index replaces the cached one only when it is newer, so a slower
    /// concurrent read never overwrites a newer index or newer draft flags.
    fn publish(
        &self,
        reader: &mneme_store::Workspace,
        cached: CachedIndex,
        refresh: IndexRefresh,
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
        let observed = self.observe_drafts();
        let (catalog, recognition) = self.catalog_from(workspace, &reads, &suppressions, drafts)?;
        let sources = SourceReaders::of_reads(&reads, &catalog);
        let media = match &recognition {
            Some(view) => MediaReaders::of_view(view, true),
            None => MediaReaders::of_view(reads.view(), false),
        };
        Ok(candidate(
            CachedIndex {
                index: mneme_notes::vault::NoteIndex::build(catalog),
                sequence: state.sequence,
                observed,
                custody: state.custody.clone(),
                sources: std::sync::Arc::new(sources),
                media: std::sync::Arc::new(media),
                bounds: DocumentBounds::of_reads(&reads),
            },
            IndexRefresh::Rebuilt(reason),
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
        let observed = self.observe_drafts();
        let flags = draft_changes(&cached.index, &std::collections::BTreeSet::new(), drafts);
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
            IndexRefresh::Cached,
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
        // What a full read refuses, the delta refuses too, and the full read
        // reports it: the error, not only the index, matches a cold read.
        let bounds = match cached.bounds.after(changes, workspace) {
            Ok(bounds) => bounds,
            Err(reason) => return self.rebuild(workspace, state, drafts, reason),
        };
        let media = MediaReaders::after(&cached.media, changes);
        let affected = match affected_documents(changes, cached, &media) {
            Ok(affected) => affected,
            Err(reason) => return self.rebuild(workspace, state, drafts, reason),
        };
        let suppressions = workspace.active_suppressions()?;
        let mut points = PointReads::new(workspace, state, changes);
        let mut found = Vec::with_capacity(affected.len());
        for document in &affected {
            match points.document(*document, &self.scope)? {
                Point::Present(note) => found.push(*note),
                Point::Absent => {}
                Point::Unknown(reason) => return self.rebuild(workspace, state, drafts, reason),
            }
        }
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
            Some(view) => std::sync::Arc::new(MediaReaders::of_view(view, true)),
            None => media,
        };
        let observed = self.observe_drafts();
        let upserted = catalog_entries(sources, &suppressions, drafts, view.as_ref(), &self.scope);
        let reread: std::collections::BTreeSet<mneme_core::RecordId> =
            upserted.iter().map(|note| note.document).collect();
        let index = &cached.index;
        // On an index that omitted notes, any note named here may have been
        // one of the omitted ones, so it is passed on and the delta refused.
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
        let delta = mneme_notes::ports::CatalogDelta {
            from: index.key().clone(),
            key: state.key(&self.scope),
            upserted,
            removed,
            drafts: draft_changes(index, &affected, drafts),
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
            IndexRefresh::Updated {
                reread: reread.into_iter().collect(),
                dropped,
            },
        ))
    }
}

/// The source readers after a delta: each reread note reads the sources it
/// was just read through, and every other affected note reads none. The map
/// is copied only when a note's sources changed.
fn readers_after(
    readers: &std::sync::Arc<SourceReaders>,
    affected: &std::collections::BTreeSet<mneme_core::RecordId>,
    found: &[PointNote],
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
///   alternative) or source a segment is located through schedules the
///   notes embedding every capture it reaches, through the media maps both
///   before and after the change: a correction that makes an alternative
///   preferred, a new competing run, a moved segment and a removed run all
///   reach the captures whose selection they may change, and nothing else.
/// - While the location chains of some segment are unknown, a changed
///   derived source, or a source leaving that no map names, may be one a
///   segment is located through, so it schedules every note that reads
///   media.
/// - Every other kind of record is never read into a catalog entry.
///
/// A changed retention directive may change which sources are retained
/// without touching a document, so it refuses the delta; so does a changed
/// source while some note's ancestry was cut at its bound, since the sources
/// that note reads are then unknown.
fn affected_documents(
    changes: &mneme_store::RevisionDelta,
    cached: &CachedIndex,
    media: &MediaReaders,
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
    let index = &cached.index;
    let before = &*cached.media;
    let chains_known = before.chains_known && media.chains_known;
    let mut affected = std::collections::BTreeSet::new();
    let mut captures = std::collections::BTreeSet::new();
    let mut is_any_media = false;
    for (record, kind) in changed {
        match kind {
            mneme_core::RecordKind::Document => {
                affected.insert(record);
            }
            mneme_core::RecordKind::RetentionDirective => {
                return Err("a retention directive changed".to_owned());
            }
            mneme_core::RecordKind::SourceRevision => {
                if !cached.sources.incomplete.is_empty() {
                    return Err(
                        "a source changed while a note's source ancestry exceeds its bound"
                            .to_owned(),
                    );
                }
                affected.extend(cached.sources.readers(record));
                affected.extend(index.media_dependents_of(record));
                captures.extend(before.captures_reached(record));
                captures.extend(media.captures_reached(record));
                let is_unknown = !before.knows(record) && !media.knows(record);
                if !chains_known && is_unknown && may_locate_segment(added.get(&record).copied()) {
                    is_any_media = true;
                }
            }
            mneme_core::RecordKind::RecognitionRun | mneme_core::RecordKind::RecognitionSegment => {
                captures.extend(before.captures_reached(record));
                captures.extend(media.captures_reached(record));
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
            | mneme_core::RecordKind::Comment => {}
        }
    }
    for capture in captures {
        affected.extend(index.media_dependents_of(capture));
    }
    if is_any_media {
        affected.extend(index.media_dependents());
    }
    Ok(affected)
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

/// One note a delta reads again: its document with the source pin resolved,
/// and the source records its bytes are read through.
struct PointNote {
    view: mneme_doc::DocumentView,
    sources: std::collections::BTreeSet<mneme_core::RecordId>,
}

/// What a point read found for one changed document.
enum Point {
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
struct PointReads<'w> {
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
    histories: std::collections::BTreeSet<mneme_core::RecordId>,
}

impl<'w> PointReads<'w> {
    fn new(
        workspace: &'w mneme_store::Workspace,
        state: &ReadState,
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
            histories: std::collections::BTreeSet::new(),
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

    /// Read one changed document.
    fn document(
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
            Ok(sources) => Ok(Point::Present(Box::new(PointNote { view, sources }))),
            Err(reason) => Ok(Point::Unknown(reason)),
        }
    }

    /// Load the source `pin` names, its derivation ancestry and the retained
    /// history of every revision pinned behind its record's current one, as
    /// a full document read loads them; the source records visited.
    fn ancestry(
        &mut self,
        pin: mneme_doc::SourcePin,
    ) -> Result<
        Result<std::collections::BTreeSet<mneme_core::RecordId>, String>,
        crate::model::UiError,
    > {
        let mut sources = std::collections::BTreeSet::new();
        let mut visited = std::collections::BTreeSet::new();
        let mut pending = vec![(pin.source, pin.revision)];
        while let Some((source, revision)) = pending.pop() {
            if !visited.insert((source, revision)) {
                continue;
            }
            if visited.len() > SOURCE_ANCESTRY_BOUND {
                return Ok(Err(
                    "a changed note's source ancestry exceeds its bound".to_owned()
                ));
            }
            sources.insert(source);
            let current = match self.source(source)? {
                Ok(Some(current)) => current,
                Ok(None) => continue,
                Err(reason) => return Ok(Err(reason)),
            };
            let pinned = if current.revision_id == revision {
                Some(current)
            } else {
                self.load_history(&current)?;
                self.history.get(&(source, revision)).cloned()
            };
            if let Some(parent) = pinned
                .and_then(|record| mneme_memory::SourceView::parse(record).ok())
                .and_then(|parsed| parsed.derived_from)
            {
                pending.push((parent.source(), parent.revision()));
            }
        }
        Ok(Ok(sources))
    }

    /// Load the retained history of one source record, once.
    fn load_history(
        &mut self,
        current: &mneme_core::RecordEnvelope,
    ) -> Result<(), crate::model::UiError> {
        if !self.histories.insert(current.record_id) {
            return Ok(());
        }
        let snapshot = self.snapshot(vec![current.clone()]);
        let loaded = self.workspace.record_histories_of(
            &snapshot,
            &std::collections::BTreeSet::from([current.record_id]),
        )?;
        self.history.extend(
            loaded
                .into_values()
                .flatten()
                .map(|record| ((record.record_id, record.revision_id), record)),
        );
        Ok(())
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
    fn sources(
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

/// The document policy notes are imported under.
fn import_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: DOCUMENT_SOURCE_BYTE_LIMIT,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The preview configuration notes are imported under.
fn import_render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

/// The idempotency key for creating one note from exact source bytes.
fn created_source_key(
    source: &creation::SourceAtPath<'_>,
    base: mneme_core::WorkspaceRevisionId,
    bytes: &[u8],
) -> String {
    let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
    let path_digest = mneme_core::ContentDigest::of_source_bytes(source.path.as_bytes());
    format!(
        "ui-create-{}-{}-{}",
        path_digest.to_hex(),
        base.to_hex(),
        digest.to_hex()
    )
}

/// Paths whose newest publication is still pending or failed: their files may
/// hold bytes older than the committed source, so a sync does not read them as
/// edits.
fn unpublished_paths(
    workspace: &mneme_store::Workspace,
) -> Result<std::collections::BTreeSet<String>, crate::model::UiError> {
    // Later intents replace earlier ones for the same path.
    let newest: std::collections::BTreeMap<String, mneme_store::PublicationState> = workspace
        .publication_intents()?
        .into_iter()
        .map(|intent| (intent.path, intent.state))
        .collect();
    Ok(newest
        .into_iter()
        .filter(|(_, state)| {
            matches!(
                state,
                mneme_store::PublicationState::Pending | mneme_store::PublicationState::Failed
            )
        })
        .map(|(path, _)| path)
        .collect())
}

/// The labels of the revision one note catalog was read from.
fn catalog_metadata(key: &mneme_notes::ports::CatalogKey) -> crate::model::views::ViewMetadata {
    crate::model::views::ViewMetadata {
        revision: key.revision,
        generation: key.generation,
        scope: key.scope.clone(),
        schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
        rule_version: crate::model::views::VIEW_RULE_VERSION.to_owned(),
        index_version: crate::model::views::VIEW_INDEX_VERSION.to_owned(),
    }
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
        .filter(|source| !is_forgotten(suppressions, source.document_id))
        .map(|source| catalog_note(drafts, source, &recognition))
        .collect()
}

fn finish_replacement_review(
    review: ReplacementReviewBuilder<'_>,
    query: String,
) -> Result<replace::ReplacementPreview, crate::model::UiError> {
    if review.sources.is_empty() {
        return Err(crate::model::UiError::State(
            "no matching text was found in the searched notes".to_owned(),
        ));
    }
    Ok(replace::ReplacementPreview {
        metadata: catalog_metadata(review.index.key()),
        query,
        find: review.find.to_owned(),
        replacement: review.replacement.to_owned(),
        changes: review.changes,
        sources: review.sources,
    })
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

/// Whether retention has forgotten one document identity.
fn is_forgotten(
    suppressions: &[mneme_store::RetentionSuppression],
    document: mneme_core::RecordId,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.target == document
            && suppression.revision.is_none()
            && suppression.mode == mneme_store::SuppressionMode::Forgotten
    })
}

fn is_history_revision_forgotten(
    suppressions: &[mneme_store::RetentionSuppression],
    record: &mneme_core::RecordEnvelope,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.target == record.record_id
            && suppression
                .revision
                .is_none_or(|revision| revision == record.revision_id)
            && suppression.mode == mneme_store::SuppressionMode::Forgotten
    })
}

fn read_history_page(
    vault: &Vault,
    document: mneme_core::RecordId,
    before_sequence: Option<u64>,
) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
    let workspace = vault.open_workspace_handle()?;
    let snapshot = workspace.snapshot()?;
    let suppressions = workspace.active_suppressions()?;
    let Some(current) = history_current_document(vault, &snapshot, &suppressions, document)? else {
        return Ok(empty_history_page(&snapshot));
    };
    read_history_page_entries(
        vault,
        HistorySnapshot {
            workspace,
            snapshot,
            suppressions,
            current,
        },
        before_sequence,
    )
}

/// The current document view history reads from, unless it is forgotten.
fn history_current_document(
    vault: &Vault,
    snapshot: &mneme_store::Snapshot,
    suppressions: &[mneme_store::RetentionSuppression],
    document: mneme_core::RecordId,
) -> Result<Option<mneme_doc::DocumentView>, crate::model::UiError> {
    if is_forgotten(suppressions, document) {
        return Ok(None);
    }
    let Some(record) = history_record(snapshot, document) else {
        return Ok(None);
    };
    if record.scope != vault.scope {
        return Err(crate::model::UiError::Denied);
    }
    let current = mneme_doc::DocumentView::parse(record)?;
    if is_history_revision_forgotten(suppressions, &current.record) {
        return Ok(None);
    }
    Ok(Some(current))
}

/// The snapshot record naming one document, if it is present.
fn history_record(
    snapshot: &mneme_store::Snapshot,
    document: mneme_core::RecordId,
) -> Option<mneme_core::RecordEnvelope> {
    snapshot
        .records
        .iter()
        .find(|record| record.record_id == document)
        .cloned()
}

fn read_history_page_entries(
    vault: &Vault,
    history: HistorySnapshot,
    before_sequence: Option<u64>,
) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
    let page = history_commit_page(&history, before_sequence)?;
    history_page_result(vault, history, page)
}

/// One history page result for a revision page read at this snapshot.
fn history_page_result(
    vault: &Vault,
    mut history: HistorySnapshot,
    page: mneme_store::RecordRevisionCommitPage,
) -> Result<revisions::NoteHistoryPage, crate::model::UiError> {
    let Some(entries) = history_page_entries(vault, &mut history, page.entries)? else {
        return Ok(empty_history_page(&history.snapshot));
    };
    let page_fields = (page.has_more, page.next_before_sequence);
    check_history_snapshot(&history.workspace, &history.snapshot)?;
    Ok(history_page(page_fields, entries, &history.snapshot))
}

/// The committed revisions of one note at this read's snapshot.
fn history_commit_page(
    history: &HistorySnapshot,
    before_sequence: Option<u64>,
) -> Result<mneme_store::RecordRevisionCommitPage, crate::model::UiError> {
    let cursor = history_page_cursor(&history.snapshot, before_sequence);
    history
        .workspace
        .record_revision_commits(history.current.record.record_id, cursor)
        .map_err(crate::model::UiError::from)
}

fn history_page_cursor(
    snapshot: &mneme_store::Snapshot,
    before_sequence: Option<u64>,
) -> Option<u64> {
    before_sequence.or_else(|| snapshot.sequence.checked_add(1))
}

/// Retained revisions, their sources, and the current source's size.
fn history_page_entries(
    vault: &Vault,
    history: &mut HistorySnapshot,
    records: Vec<mneme_store::RecordRevisionCommit>,
) -> Result<Option<Vec<revisions::NoteHistoryEntry>>, crate::model::UiError> {
    let retained = retained_history(history, &vault.scope, records)?;
    let reader = HistorySourceReader::open_for_page(history, &vault.scope, &retained.pins)?;
    let Some(current_bytes) = reader.source_bytes(history.current.source)? else {
        return Ok(None);
    };
    Ok(Some(history_entries(
        retained.documents,
        &reader,
        history_byte_size(current_bytes.len())?,
    )?))
}

fn retained_history(
    history: &HistorySnapshot,
    scope: &mneme_core::ScopeId,
    records: Vec<mneme_store::RecordRevisionCommit>,
) -> Result<RetainedHistoryDocuments, crate::model::UiError> {
    let mut retained = history_documents(
        records,
        history.snapshot.sequence,
        scope,
        &history.suppressions,
    )?;
    retained
        .pins
        .push((history.current.source, history.snapshot.sequence));
    Ok(retained)
}

/// One history page DTO for a revision page and its retained entries.
fn history_page(
    fields: (bool, Option<u64>),
    entries: Vec<revisions::NoteHistoryEntry>,
    snapshot: &mneme_store::Snapshot,
) -> revisions::NoteHistoryPage {
    let (has_more, next_before_sequence) = fields;
    revisions::NoteHistoryPage {
        entries,
        has_more,
        next_before_sequence,
        revision: snapshot.revision,
        generation: snapshot.eligibility_generation,
    }
}

fn history_documents(
    records: Vec<mneme_store::RecordRevisionCommit>,
    snapshot_sequence: u64,
    scope: &mneme_core::ScopeId,
    suppressions: &[mneme_store::RetentionSuppression],
) -> Result<RetainedHistoryDocuments, crate::model::UiError> {
    let mut documents = Vec::with_capacity(records.len());
    let mut pins = Vec::with_capacity(records.len());
    for entry in records {
        if entry.commit.sequence > snapshot_sequence
            || is_history_revision_forgotten(suppressions, &entry.record)
        {
            continue;
        }
        if &entry.record.scope != scope {
            return Err(crate::model::UiError::Denied);
        }
        let document = mneme_doc::DocumentView::parse(entry.record.clone())?;
        pins.push((document.source, entry.commit.sequence));
        documents.push((entry, document));
    }
    Ok(RetainedHistoryDocuments { documents, pins })
}

fn history_entries(
    documents: Vec<(mneme_store::RecordRevisionCommit, mneme_doc::DocumentView)>,
    reader: &HistorySourceReader,
    current_size: i64,
) -> Result<Vec<revisions::NoteHistoryEntry>, crate::model::UiError> {
    let mut entries = Vec::with_capacity(documents.len());
    for (entry, document) in documents {
        if let Some(retained) = history_entry(entry, document, reader, current_size)? {
            entries.push(retained);
        }
    }
    Ok(entries)
}

/// One retained history entry, unless its revision is forgotten or unreadable.
fn history_entry(
    entry: mneme_store::RecordRevisionCommit,
    document: mneme_doc::DocumentView,
    reader: &HistorySourceReader,
    current_size: i64,
) -> Result<Option<revisions::NoteHistoryEntry>, crate::model::UiError> {
    if reader.is_forgotten(&entry.record) {
        return Ok(None);
    }
    let Some(source) = reader.source_bytes(document.source)? else {
        return Ok(None);
    };
    let size = history_byte_size(source.len())?;
    let current_minus_revision_bytes = current_size.checked_sub(size).ok_or_else(|| {
        crate::model::UiError::State("history source size change overflows".to_owned())
    })?;
    Ok(Some(revisions::NoteHistoryEntry {
        revision: entry.commit.revision,
        sequence: entry.commit.sequence,
        actor: entry.commit.actor,
        committed_at_ns: entry.commit.committed_at_ns,
        current_minus_revision_bytes,
    }))
}

fn read_history_source(
    vault: &Vault,
    document: mneme_core::RecordId,
    sequence: u64,
) -> Result<HistorySourceRead, crate::model::UiError> {
    let workspace = vault.open_workspace_handle()?;
    let snapshot = workspace.snapshot()?;
    let suppressions = workspace.active_suppressions()?;
    if is_forgotten(&suppressions, document) {
        return Err(history_source_unavailable());
    }
    let record = snapshot
        .records
        .iter()
        .find(|record| record.record_id == document)
        .ok_or_else(history_source_unavailable)?;
    if record.scope != vault.scope {
        return Err(crate::model::UiError::Denied);
    }
    let current = mneme_doc::DocumentView::parse(record.clone())?;
    if is_history_revision_forgotten(&suppressions, &current.record) {
        return Err(history_source_unavailable());
    }
    read_history_source_entry(
        vault,
        HistorySnapshot {
            workspace,
            snapshot,
            suppressions,
            current,
        },
        sequence,
    )
}

fn read_history_source_entry(
    vault: &Vault,
    history: HistorySnapshot,
    sequence: u64,
) -> Result<HistorySourceRead, crate::model::UiError> {
    let HistorySnapshot {
        workspace,
        snapshot,
        suppressions,
        current,
    } = history;
    let page =
        workspace.record_revision_commits(current.record.record_id, sequence.checked_add(1))?;
    let entry = page
        .entries
        .into_iter()
        .find(|entry| entry.commit.sequence == sequence)
        .ok_or_else(history_source_unavailable)?;
    if entry.record.scope != vault.scope
        || is_history_revision_forgotten(&suppressions, &entry.record)
    {
        return Err(history_source_unavailable());
    }
    let previous = mneme_doc::DocumentView::parse(entry.record)?;
    let pins = [
        (current.source, snapshot.sequence),
        (previous.source, sequence),
    ];
    let reader =
        HistorySourceReader::open(&workspace, &snapshot, &vault.scope, &pins, suppressions)?;
    if reader.source_bytes(current.source)?.is_none() {
        return Err(history_source_unavailable());
    }
    let source = reader
        .source_bytes(previous.source)?
        .ok_or_else(history_source_unavailable)?;
    let text = String::from_utf8(source).map_err(|_| {
        crate::model::UiError::State("history source is not valid UTF-8".to_owned())
    })?;
    check_history_snapshot(&workspace, &snapshot)?;
    Ok(HistorySourceRead {
        text,
        revision: snapshot.revision,
        generation: snapshot.eligibility_generation,
    })
}

fn history_source_unavailable() -> crate::model::UiError {
    crate::model::UiError::State("history source is no longer retained".to_owned())
}

fn empty_history_page(snapshot: &mneme_store::Snapshot) -> revisions::NoteHistoryPage {
    revisions::NoteHistoryPage {
        entries: Vec::new(),
        has_more: false,
        next_before_sequence: None,
        revision: snapshot.revision,
        generation: snapshot.eligibility_generation,
    }
}

fn history_byte_size(size: usize) -> Result<i64, crate::model::UiError> {
    i64::try_from(size).map_err(|_| {
        crate::model::UiError::State(
            "history source size is outside the supported range".to_owned(),
        )
    })
}

fn check_history_snapshot(
    workspace: &mneme_store::Workspace,
    snapshot: &mneme_store::Snapshot,
) -> Result<(), crate::model::UiError> {
    workspace.recheck(snapshot)?;
    if workspace.current_revision()? != snapshot.revision {
        return Err(crate::model::UiError::Conflict(
            "workspace changed while note history was read; reload history".to_owned(),
        ));
    }
    Ok(())
}

struct HistorySourceRead {
    text: String,
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
}

struct HistorySnapshot {
    workspace: mneme_store::Workspace,
    snapshot: mneme_store::Snapshot,
    suppressions: Vec<mneme_store::RetentionSuppression>,
    current: mneme_doc::DocumentView,
}

struct RetainedHistoryDocuments {
    documents: Vec<(mneme_store::RecordRevisionCommit, mneme_doc::DocumentView)>,
    pins: Vec<(mneme_doc::SourcePin, u64)>,
}

struct HistorySourceReader {
    view: mneme_memory::View,
    scope: mneme_core::ScopeId,
}

impl HistorySourceReader {
    fn open_for_page(
        history: &mut HistorySnapshot,
        scope: &mneme_core::ScopeId,
        pins: &[(mneme_doc::SourcePin, u64)],
    ) -> Result<Self, crate::model::UiError> {
        Self::open(
            &history.workspace,
            &history.snapshot,
            scope,
            pins,
            std::mem::take(&mut history.suppressions),
        )
    }

    fn open(
        workspace: &mneme_store::Workspace,
        snapshot: &mneme_store::Snapshot,
        scope: &mneme_core::ScopeId,
        pins: &[(mneme_doc::SourcePin, u64)],
        suppressions: Vec<mneme_store::RetentionSuppression>,
    ) -> Result<Self, crate::model::UiError> {
        let capacity = pins
            .len()
            .checked_mul(HISTORY_RECORD_PAGE_ENTRIES)
            .and_then(|capacity| capacity.checked_add(1))
            .ok_or_else(|| {
                crate::model::UiError::State("history read capacity overflows".to_owned())
            })?;
        let mut history_entries = Vec::with_capacity(capacity.saturating_sub(1));
        let mut sequence_entries = Vec::with_capacity(capacity);
        sequence_entries.push((snapshot.revision, snapshot.sequence));
        for (pin, sequence) in pins {
            if is_forgotten(&suppressions, pin.source) {
                continue;
            }
            let source_page =
                workspace.record_revision_commits(pin.source, sequence.checked_add(1))?;
            for entry in source_page.entries {
                if entry.commit.sequence <= *sequence {
                    sequence_entries.push((entry.commit.revision, entry.commit.sequence));
                    history_entries.push((
                        (entry.record.record_id, entry.record.revision_id),
                        entry.record,
                    ));
                }
            }
        }
        workspace.recheck(snapshot)?;
        let history = history_entries.into_iter().collect();
        let sequences = sequence_entries.into_iter().collect();
        let view = mneme_memory::View::with_retention(
            snapshot.clone(),
            workspace.root(),
            history,
            sequences,
            suppressions,
        )
        .with_access(mneme_memory::Access::Operator);
        Ok(HistorySourceReader {
            view,
            scope: scope.clone(),
        })
    }

    fn is_forgotten(&self, record: &mneme_core::RecordEnvelope) -> bool {
        self.view
            .suppression_for(record)
            .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Forgotten)
    }

    fn source_bytes(
        &self,
        pin: mneme_doc::SourcePin,
    ) -> Result<Option<Vec<u8>>, crate::model::UiError> {
        let source = match self.view.source_at(pin.source, pin.revision) {
            Ok(source) => source,
            Err(mneme_memory::EvidenceError::Missing { .. }) => return Ok(None),
            Err(error) => return Err(crate::model::UiError::Engine(error)),
        };
        if source.record.scope != self.scope || self.is_forgotten(&source.record) {
            return Ok(None);
        }
        match self.view.source_status_for(&source)? {
            mneme_memory::SourceStatus::Retained(bytes) => Ok(Some(bytes)),
            mneme_memory::SourceStatus::Pruned
            | mneme_memory::SourceStatus::Erased
            | mneme_memory::SourceStatus::Inaccessible(_) => Ok(None),
            mneme_memory::SourceStatus::Corrupt(_) => Err(crate::model::UiError::State(
                "history source failed its integrity check".to_owned(),
            )),
        }
    }
}

/// Report a document-layer failure against the note path the reader chose.
fn document_error(error: mneme_doc::DocumentError, path: &str) -> crate::model::UiError {
    match error {
        mneme_doc::DocumentError::Conflict(reason) => {
            crate::model::UiError::Conflict(format!("{reason} at {path}"))
        }
        error => error.into(),
    }
}

/// The single publication receipt that must match a newly committed note.
fn published_receipt<'a>(
    path: &str,
    revision: &'a mneme_doc::DocumentRevision,
) -> Result<&'a mneme_store::PublicationOutcome, crate::model::UiError> {
    let [publication] = revision.publications.as_slice() else {
        return Err(crate::model::UiError::State(format!(
            "note committed, but there is no single publication receipt for {path}"
        )));
    };
    if publication.path != path || revision.path != path {
        return Err(crate::model::UiError::State(format!(
            "note committed, but the publication receipt does not match {path}"
        )));
    }
    Ok(publication)
}

fn created_document(
    path: &str,
    revision: &mneme_doc::DocumentRevision,
) -> Result<mneme_core::RecordId, crate::model::UiError> {
    let publication = published_receipt(path, revision)?;
    match publication.state {
        mneme_store::PublicationState::Published => Ok(revision.document_id),
        mneme_store::PublicationState::Diverged => Err(crate::model::UiError::Conflict(format!(
            "note committed but not published: an external edit was kept at {path}"
        ))),
        state => Err(crate::model::UiError::State(format!(
            "note committed, but publication is {} at {path}",
            state.as_str()
        ))),
    }
}

/// The current committed path, title, and source of a note being moved.
struct NoteState {
    path: String,
    title: String,
    source: Vec<u8>,
}

impl From<(String, String, Vec<u8>)> for NoteState {
    fn from((path, title, source): (String, String, Vec<u8>)) -> Self {
        Self {
            path,
            title,
            source,
        }
    }
}

/// One planned note move and the work that must commit with it.
struct MovePlan {
    current_path: String,
    current_title: String,
    title: Option<String>,
    source: Vec<u8>,
    working_root: std::path::PathBuf,
    canvas_rewrite: Option<crate::model::canvas::RewritePlan>,
}

/// The committed revision and relink count of one note move.
struct CommittedMove {
    revision: mneme_doc::DocumentRevision,
    relinked: usize,
}

/// Refuse a move that would leave both the title and path unchanged.
fn ensure_move_is_changed(
    path: &str,
    state: &NoteState,
    title: Option<&str>,
) -> Result<(), crate::model::UiError> {
    let is_title_changed = title.is_some_and(|title| title != state.title);
    if path == state.path && !is_title_changed {
        return Err(crate::model::UiError::State(
            "title and path are unchanged".to_owned(),
        ));
    }
    Ok(())
}

/// Refuse to overwrite a working file whose bytes differ from the source.
fn ensure_move_destination(
    working_root: &std::path::Path,
    path: &str,
    source: &[u8],
) -> Result<(), crate::model::UiError> {
    let destination = working_root.join(path);
    if !destination.exists() {
        return Ok(());
    }
    let existing = std::fs::read(&destination)
        .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
    if existing == source {
        return Ok(());
    }
    Err(crate::model::UiError::Conflict(format!(
        "a working file already exists at {path}"
    )))
}

/// The command identity digest for one intended move.
fn move_digest(plan: &MovePlan, path: &str) -> mneme_core::ContentDigest {
    mneme_core::ContentDigest::of_source_bytes(
        format!(
            "{}\u{0}{}\u{0}{path}",
            plan.current_path,
            plan.title.as_deref().unwrap_or_default()
        )
        .as_bytes(),
    )
}

/// Refuse a committed move that did not reach the requested path.
fn ensure_move_reached(
    revision: &mneme_doc::DocumentRevision,
    path: &str,
) -> Result<(), crate::model::UiError> {
    if revision.path == path {
        return Ok(());
    }
    Err(crate::model::UiError::Conflict(
        "the committed move did not reach the requested path".to_owned(),
    ))
}

/// Apply a planned canvas rewrite, reporting a committed-but-unpublished move.
fn apply_canvas_rewrite(
    rewrite: Option<crate::model::canvas::RewritePlan>,
    path: &str,
) -> Result<(), crate::model::UiError> {
    let Some(rewrite) = rewrite else {
        return Ok(());
    };
    crate::model::canvas::Store::apply_rewrite(rewrite).map_err(|error| {
        crate::model::UiError::State(format!(
            "the move to {path} was committed but canvas references were not fully updated: {error}"
        ))
    })
}

fn note_change(
    document: mneme_core::RecordId,
    path: &str,
    title: Option<String>,
    current_title: String,
    revision: mneme_doc::DocumentRevision,
) -> Result<creation::NoteChange, crate::model::UiError> {
    Ok(creation::NoteChange {
        document,
        title: title.unwrap_or(current_title),
        path: path.to_owned(),
        revision: revision.workspace_revision,
        relinked: 0,
    })
}

/// Validate a logical note path for rename, archive, or restore.
fn validate_note_path(path: &str) -> Result<String, crate::model::UiError> {
    let path = path.trim().trim_start_matches('/');
    if path.is_empty() {
        return Err(crate::model::UiError::State(
            "note path is required".to_owned(),
        ));
    }
    if path.chars().count() > 300 {
        return Err(crate::model::UiError::State(
            "note path exceeds 300 characters".to_owned(),
        ));
    }
    mneme_store::payload::validate_relative_path(path)
        .map_err(|error| crate::model::UiError::State(error.to_string()))?;
    Ok(path.to_owned())
}

pub(crate) fn validate_title(title: &str) -> Result<String, crate::model::UiError> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    ensure_title_present(&title)?;
    ensure_title_well_formed(&title)?;
    Ok(title)
}

fn ensure_title_present(title: &str) -> Result<(), crate::model::UiError> {
    if title.is_empty() {
        return Err(crate::model::UiError::State(
            "note title is required".to_owned(),
        ));
    }
    Ok(())
}

fn ensure_title_well_formed(title: &str) -> Result<(), crate::model::UiError> {
    if title.chars().count() > creation::NOTE_TITLE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "note title exceeds {} characters",
            creation::NOTE_TITLE_LIMIT
        )));
    }
    if title.chars().any(char::is_control) {
        return Err(crate::model::UiError::State(
            "note title cannot contain control characters".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    fn scope() -> mneme_core::ScopeId {
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
    }

    #[test]
    fn titles_reject_empty_long_and_control_input() {
        assert!(validate_title("  ").is_err());
        assert!(validate_title(&"x".repeat(creation::NOTE_TITLE_LIMIT + 1)).is_err());
        assert!(validate_title("bad\u{7}title").is_err());
        assert_eq!(
            validate_title("  Good\tTitle ").expect("title"),
            "Good Title"
        );
    }

    #[test]
    fn workspace_path_resolution_prefers_explicit_then_xdg_then_home() {
        assert_eq!(
            creation::workspace_path_for(
                Some(std::path::PathBuf::from("/explicit")),
                Some(std::path::PathBuf::from("/xdg")),
                Some(std::path::PathBuf::from("/home/user")),
            ),
            std::path::PathBuf::from("/explicit")
        );
        assert_eq!(
            creation::workspace_path_for(
                None,
                Some(std::path::PathBuf::from("/xdg")),
                Some(std::path::PathBuf::from("/home/user")),
            ),
            std::path::PathBuf::from("/xdg/mneme")
        );
        assert_eq!(
            creation::workspace_path_for(None, None, Some(std::path::PathBuf::from("/home/user"))),
            std::path::PathBuf::from("/home/user/.local/share/mneme")
        );
        assert_eq!(
            creation::workspace_path_for(None, None, None),
            std::path::PathBuf::from("./mneme")
        );
    }

    #[test]
    fn workspace_path_resolution_ignores_empty_and_relative_values() {
        assert_eq!(
            creation::workspace_path_for(
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("relative/data")),
                Some(std::path::PathBuf::from("/home/user")),
            ),
            std::path::PathBuf::from("/home/user/.local/share/mneme")
        );
        assert_eq!(
            creation::workspace_path_for(
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("")),
            ),
            std::path::PathBuf::from("./mneme")
        );
        assert_eq!(
            creation::workspace_path_for(None, Some(std::path::PathBuf::from("/xdg")), None),
            std::path::PathBuf::from("/xdg/mneme")
        );
    }

    #[test]
    fn ensure_creates_a_missing_workspace_and_refuses_a_non_empty_directory() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("vault");
        let vault = Vault::ensure(&root, "ui-test", scope()).expect("create missing");
        vault
            .create_note("First", mneme_notes::Format::AsciiDoc)
            .expect("first note");
        assert_eq!(vault.notes().expect("notes").total, 1);
        assert!(root.join(mneme_store::LEDGER_FILE).exists());

        let occupied = temp.path().join("occupied");
        std::fs::create_dir_all(&occupied).expect("occupied");
        std::fs::write(occupied.join("unrelated.txt"), b"keep").expect("file");
        let error = Vault::ensure(&occupied, "ui-test", scope()).expect_err("refuse non-empty");
        assert!(error.to_string().contains("refusing to initialize"));
        assert_eq!(
            std::fs::read(occupied.join("unrelated.txt")).expect("file"),
            b"keep"
        );
    }

    type Outcome = Result<(), Box<dyn std::error::Error>>;

    /// The index the vault cached last.
    fn cached(vault: &Vault) -> Result<std::sync::Arc<CachedIndex>, Box<dyn std::error::Error>> {
        Ok(vault.cached_index().ok_or("no index was cached")?)
    }

    /// Cache `index` in place of the cached one, keeping the state that one
    /// was read under.
    fn recache(vault: &Vault, index: mneme_notes::vault::NoteIndex) -> Outcome {
        let current = cached(vault)?;
        replace_cached(
            vault,
            CachedIndex {
                index,
                ..copy_of(&current)
            },
        );
        Ok(())
    }

    /// Every part of `cached`, shared.
    fn copy_of(cached: &CachedIndex) -> CachedIndex {
        CachedIndex {
            index: cached.index.clone(),
            sequence: cached.sequence,
            observed: cached.observed,
            custody: cached.custody.clone(),
            sources: std::sync::Arc::clone(&cached.sources),
            media: std::sync::Arc::clone(&cached.media),
            bounds: cached.bounds.clone(),
        }
    }

    /// Put `cached` in the vault's slot, whatever it holds.
    fn replace_cached(vault: &Vault, cached: CachedIndex) -> std::sync::Arc<CachedIndex> {
        let cached = std::sync::Arc::new(cached);
        vault
            .index_cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .cached = Some(std::sync::Arc::clone(&cached));
        cached
    }

    /// Read a candidate index of the current revision without publishing it.
    fn read_candidate(
        vault: &Vault,
    ) -> Result<(mneme_store::Workspace, Box<CachedIndex>, IndexRefresh), Box<dyn std::error::Error>>
    {
        let mut workspace = vault.open_workspace_handle()?;
        let state = ReadState::read(&workspace, vault.scope())?;
        let drafts = crate::model::views::persistence::DraftStore::new(vault.root());
        match vault.rebuild(&mut workspace, &state, &drafts, "test read".to_owned())? {
            Read::Candidate(candidate, refresh) => Ok((workspace, candidate, refresh)),
            Read::Moved(reason) => Err(reason.into()),
        }
    }

    /// Commit a new revision of `document` in `to`, as promoting a
    /// hypothesis record into an operational scope does.
    fn promote(
        root: &std::path::Path,
        document: mneme_core::RecordId,
        to: &mneme_core::ScopeId,
    ) -> Outcome {
        let mut workspace = mneme_store::Workspace::open(
            root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )?;
        let current = workspace
            .current_record(document)?
            .ok_or("the note is missing")?;
        let base = workspace.current_revision()?;
        workspace.commit(mneme_store::CommitCommand {
            base,
            actor: "ui-test".to_owned(),
            scope: to.clone(),
            idempotency_key: format!("promote-{document}"),
            records: vec![mneme_store::RecordDraft {
                schema_version: current.schema_version,
                kind: current.kind,
                record_id: document,
                revision_id: mneme_core::RevisionId::from_bytes(
                    mneme_store::payload::random_bytes()?,
                ),
                predecessor: Some(current.revision_id),
                scope: to.clone(),
                payload: current.payload,
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })?;
        Ok(())
    }

    #[test]
    fn a_cached_index_whose_revision_the_ledger_lacks_is_rebuilt() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        let note = vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        let (served, _) = vault.refresh_index()?;
        // Cache an index of a revision the ledger never committed, holding a
        // note the current revision does not list.
        let mut key = served.key().clone();
        key.revision = mneme_core::WorkspaceRevisionId::from_bytes([0xEE; 16]);
        let ghost = mneme_core::RecordId::from_bytes([0xEF; 16]);
        let stale = mneme_notes::vault::NoteIndex::build(mneme_notes::ports::Catalog {
            key,
            notes: vec![mneme_notes::ports::CatalogNote {
                document: ghost,
                title: "Ghost".to_owned(),
                path: Some("ghost.adoc".to_owned()),
                text: mneme_notes::ports::NoteText::Text("= Ghost\n".to_owned()),
                has_draft: false,
                recognized: Vec::new(),
            }],
        });
        recache(&vault, stale)?;
        let (index, refresh) = vault.refresh_index()?;
        assert!(
            matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("revision delta")),
            "{refresh:?}"
        );
        assert!(index.note(ghost).is_none());
        assert!(index.note(note).is_some());
        assert_eq!(index, served);
        Ok(())
    }

    #[test]
    fn an_omitted_note_leaving_a_truncated_index_rebuilds_it() -> Outcome {
        let temp = tempfile::tempdir()?;
        let hypothesis = mneme_core::ScopeId::new(mneme_core::ScopeClass::Hypothesis, "ideas")?;
        let vault = Vault::ensure(temp.path(), "ui-test", hypothesis)?;
        for title in ["Alpha", "Beta", "Gamma"] {
            vault.create_note(title, mneme_notes::Format::AsciiDoc)?;
        }
        let (full, _) = vault.refresh_index()?;
        let omitted = full
            .notes()
            .find(|note| note.title == "Gamma")
            .map(|note| note.document)
            .ok_or("Gamma is not indexed")?;
        // The vault indexed up to a bound of two notes: Gamma sorts last and
        // is omitted, so the index reports three notes and is incomplete.
        let bounded = mneme_notes::vault::NoteIndex::build_with_limit(vault.catalog()?, 2);
        assert!(bounded.is_truncated());
        assert!(bounded.note(omitted).is_none());
        recache(&vault, bounded)?;
        // The omitted note leaves the vault's scope without an erasure
        // barrier. A delta cannot remove a note the index never held, so the
        // whole catalog is read again: 3 -> 2 notes, complete.
        promote(temp.path(), omitted, &scope())?;
        let (index, refresh) = vault.refresh_index()?;
        assert!(
            matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("bound")),
            "{refresh:?}"
        );
        assert_eq!(index.total(), 2);
        assert!(!index.is_truncated());
        assert!(index.note(omitted).is_none());
        assert_eq!(
            index,
            mneme_notes::vault::NoteIndex::build(vault.catalog()?)
        );
        Ok(())
    }

    #[test]
    fn a_read_overtaken_by_an_erasure_barrier_is_neither_cached_nor_served() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        vault.refresh_index()?;
        let before = cached(&vault)?;
        let (reader, candidate, refresh) = read_candidate(&vault)?;
        // The barrier lands after the read and before its publication.
        vault
            .open_workspace_handle()?
            .advance_eligibility_barrier()?;
        assert!(matches!(
            vault.publish(&reader, *candidate, refresh)?,
            Attempt::Moved(_)
        ));
        assert!(std::sync::Arc::ptr_eq(&before, &cached(&vault)?));
        let (_, refresh) = vault.refresh_index()?;
        assert!(
            matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("erasure generation")),
            "{refresh:?}"
        );
        Ok(())
    }

    #[test]
    fn a_restore_marked_after_the_publication_check_is_withdrawn_and_denied() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        vault.refresh_index()?;
        let (reader, candidate, refresh) = read_candidate(&vault)?;
        // The restore marker is set after the handle under the guard read
        // it and checked the index: `open_restored` takes no workspace lock.
        let marked = std::rc::Rc::new(std::cell::Cell::new(false));
        let root = temp.path().to_path_buf();
        let landed = std::rc::Rc::clone(&marked);
        BEFORE_CACHING.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                let restored = mneme_store::Workspace::open_restored(
                    &root,
                    mneme_store::WorkspaceConfig::new(
                        Box::new(mneme_store::SystemClock),
                        Box::new(mneme_store::NoFaults),
                    ),
                );
                landed.set(restored.is_ok());
            }));
        });
        let published = vault.publish(&reader, *candidate, refresh);
        assert!(marked.get(), "the restore was not marked");
        let Err(error) = published else {
            return Err("an index was served after a restore became pending".into());
        };
        assert!(withholds_index(&error), "{error}");
        assert!(
            vault.cached_index().is_none(),
            "the index cached before the recheck stayed cached"
        );
        assert!(vault.refresh_index().is_err());
        Ok(())
    }

    #[test]
    fn portable_retention_merged_after_the_publication_check_is_never_served() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        let note = vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        vault.refresh_index()?;
        let generation = vault.open_workspace_handle()?.eligibility_generation()?;
        let (reader, candidate, refresh) = read_candidate(&vault)?;
        // Portable ingest merges a stronger suppression of the note after
        // the check: the merge commits without the exclusive lock the
        // eligibility guard opposes.
        let root = temp.path().to_path_buf();
        let vault_scope = scope();
        let delta = mneme_store::portability::PortableDelta {
            scope: vault_scope.clone(),
            remote_revision: reader.current_revision()?,
            remote_sequence: reader.current_sequence()?,
            revisions: Vec::new(),
            blobs: Vec::new(),
            retention: Some(mneme_store::portability::PortableRetentionState {
                generation: generation.max(1),
                suppressions: vec![mneme_store::portability::PortableSuppression {
                    target: note,
                    revision: None,
                    target_kind: "document".to_owned(),
                    mode: mneme_store::SuppressionMode::Withdrawn,
                    content_digest: None,
                    generation: generation.max(1),
                }],
                prunings: Vec::new(),
                key_punctures: Vec::new(),
            }),
        };
        BEFORE_CACHING.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                if let Ok(mut workspace) = mneme_store::Workspace::open(
                    &root,
                    mneme_store::WorkspaceConfig::new(
                        Box::new(mneme_store::SystemClock),
                        Box::new(mneme_store::NoFaults),
                    ),
                ) {
                    drop(mneme_store::portability::ingest_delta(
                        &delta,
                        &mut workspace,
                    ));
                }
            }));
        });
        let published = vault.publish(&reader, *candidate, refresh)?;
        let after = vault.open_workspace_handle()?;
        assert!(
            after.eligibility_generation()? > generation,
            "the portable retention merge did not land"
        );
        assert!(
            matches!(published, Attempt::Moved(_)),
            "an index read before the merge was served"
        );
        assert!(
            vault.cached_index().is_none(),
            "the index read before the merge stayed cached"
        );
        let (_, refresh) = vault.refresh_index()?;
        assert!(matches!(refresh, IndexRefresh::Rebuilt(_)), "{refresh:?}");
        Ok(())
    }

    #[test]
    fn a_delta_beyond_the_document_record_bound_is_decided_by_a_full_read() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        vault.refresh_index()?;
        let current = cached(&vault)?;
        // The indexed revision held exactly as many records as one document
        // read admits; any commit adding a record goes beyond it.
        let mut bounds = current.bounds.clone();
        bounds.records = CONTEXT_RECORD_BOUND;
        replace_cached(
            &vault,
            CachedIndex {
                bounds,
                ..copy_of(&current)
            },
        );
        vault.create_note("Second", mneme_notes::Format::AsciiDoc)?;
        let (index, refresh) = vault.refresh_index()?;
        assert!(
            matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("record bound")),
            "{refresh:?}"
        );
        assert_eq!(
            index,
            mneme_notes::vault::NoteIndex::build(vault.catalog()?)
        );
        Ok(())
    }

    #[test]
    fn a_source_change_while_an_ancestry_is_cut_at_its_bound_reads_every_note() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        let first = vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        let second = vault.create_note("Second", mneme_notes::Format::AsciiDoc)?;
        vault.refresh_index()?;
        let current = cached(&vault)?;
        // The second note's ancestry was cut at its bound: which sources it
        // reads is unknown, so a changed source cannot be mapped to notes.
        let mut sources = (*current.sources).clone();
        sources.incomplete.insert(second);
        replace_cached(
            &vault,
            CachedIndex {
                sources: std::sync::Arc::new(sources),
                ..copy_of(&current)
            },
        );
        let mut controller = vault.open_note(first)?;
        controller.set_draft("= First\n\nnew words\n")?;
        controller.save_draft()?;
        let (_, refresh) = vault.refresh_index()?;
        assert!(
            matches!(&refresh, IndexRefresh::Rebuilt(reason) if reason.contains("ancestry")),
            "{refresh:?}"
        );
        Ok(())
    }

    #[test]
    fn a_slower_read_never_replaces_newer_draft_flags_of_the_same_revision() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        vault.refresh_index()?;
        let current = cached(&vault)?;
        // A clone sampled the draft store after the read below starts.
        let later = replace_cached(
            &vault,
            CachedIndex {
                observed: current.observed.saturating_add(1_000),
                ..copy_of(&current)
            },
        );
        let (_, refresh) = vault.clone().refresh_index()?;
        assert_eq!(refresh, IndexRefresh::Cached);
        assert!(std::sync::Arc::ptr_eq(&later, &cached(&vault)?));
        Ok(())
    }

    #[test]
    fn an_older_read_never_replaces_a_newer_cached_index() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        vault.create_note("First", mneme_notes::Format::AsciiDoc)?;
        let (served, _) = vault.refresh_index()?;
        let current = cached(&vault)?;
        // A concurrent clone already cached the index of a later commit.
        let later = replace_cached(
            &vault,
            CachedIndex {
                sequence: current.sequence.saturating_add(1),
                ..copy_of(&current)
            },
        );
        let (index, _) = vault.clone().refresh_index()?;
        assert_eq!(index, served);
        assert!(std::sync::Arc::ptr_eq(&later, &cached(&vault)?));
        Ok(())
    }

    #[test]
    fn a_delta_reads_only_the_changed_notes_and_never_the_whole_workspace() -> Outcome {
        let temp = tempfile::tempdir()?;
        let vault = Vault::ensure(temp.path(), "ui-test", scope())?;
        let mut notes = Vec::new();
        for title in ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"] {
            notes.push(vault.create_note(title, mneme_notes::Format::AsciiDoc)?);
        }
        let (_, first) = vault.refresh_index()?;
        assert!(matches!(first, IndexRefresh::Rebuilt(_)), "{first:?}");
        WHOLE_READS.with(|reads| reads.set(0));
        let [alpha, beta, ..] = notes[..] else {
            return Err("the notes were not created".into());
        };
        let only = |reread: Vec<mneme_core::RecordId>| IndexRefresh::Updated {
            reread,
            dropped: Vec::new(),
        };
        let mut controller = vault.open_note(alpha)?;
        controller.set_draft("= Alpha\n\nSee [[Gamma]] #edited.\n")?;
        controller.save_draft()?;
        assert_eq!(vault.refresh_index()?.1, only(vec![alpha]));
        vault.rename_note(
            beta,
            creation::RenameRequest {
                title: "Bravo",
                path: "bravo.adoc",
            },
        )?;
        assert_eq!(vault.refresh_index()?.1, only(vec![beta]));
        let zeta = vault.create_note("Zeta", mneme_notes::Format::Markdown)?;
        assert_eq!(vault.refresh_index()?.1, only(vec![zeta]));
        Vault::open(
            temp.path(),
            "ui-test",
            mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "birch")?,
        )
        .create_note("Elsewhere", mneme_notes::Format::AsciiDoc)?;
        assert_eq!(vault.refresh_index()?.1, only(Vec::new()));
        assert_eq!(vault.refresh_index()?.1, IndexRefresh::Cached);
        assert_eq!(
            WHOLE_READS.with(std::cell::Cell::get),
            0,
            "a delta loaded a snapshot of the whole workspace"
        );
        let (index, _) = vault.refresh_index()?;
        assert_eq!(
            index,
            mneme_notes::vault::NoteIndex::build(vault.catalog()?)
        );
        Ok(())
    }
}
