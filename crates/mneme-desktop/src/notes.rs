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

pub mod daily;
pub mod folder;
pub mod graph;
pub mod pins;
pub mod prefs;
pub mod transfer;
pub mod workers;

/// Maximum title length accepted by note creation.
pub const NOTE_TITLE_LIMIT: usize = 200;

/// Note files one import commit carries at most.
const FOLDER_IMPORT_BATCH: usize = 500;

/// The vault inventory of one committed revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteListing {
    pub notes: Vec<mneme_notes::vault::NoteSummary>,
    /// Notes in the authorized scope, including any beyond the index bound.
    pub total: usize,
    /// Set when the scope holds more notes than the index bound.
    pub truncated: bool,
}

impl NoteListing {
    /// The listing of one index, in listing order.
    pub fn of(index: &mneme_notes::vault::NoteIndex) -> NoteListing {
        NoteListing {
            notes: index.notes().cloned().collect(),
            total: index.total(),
            truncated: index.is_truncated(),
        }
    }
}

/// A committed note after a rename, archive, or restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteChange {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
    pub revision: mneme_core::WorkspaceRevisionId,
    /// Other notes whose links to this one were pointed at its new name in
    /// the same revision.
    #[allow(unknown_lints, usize_in_public_api)] // a count of notes
    pub relinked: usize,
}

/// One search over the committed sources of one revision, with the labels of
/// the revision it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSearch {
    pub metadata: crate::model::ViewMetadata,
    pub query: String,
    pub hits: Vec<mneme_notes::search::Hit>,
    /// In-scope notes examined, whether decided by title, path or source text.
    pub scanned: usize,
    /// In-scope notes whose source was not searched, with the reason.
    pub skipped: Vec<String>,
    /// Set when hits were cut at the limit or the index was bounded.
    pub truncated: bool,
    /// Set when every in-scope note was searched and every hit returned.
    pub exhaustive: bool,
}

impl NoteSearch {
    /// Label one core search report with the index's revision.
    pub fn from_report(
        index: &mneme_notes::vault::NoteIndex,
        report: mneme_notes::search::Report,
    ) -> NoteSearch {
        NoteSearch {
            metadata: catalog_metadata(index.key()),
            query: report.query,
            hits: report.hits,
            scanned: report.scanned,
            skipped: report.skipped,
            truncated: report.truncated,
            exhaustive: report.exhaustive,
        }
    }
}

/// Derived link state for one note, with the labels of the revision it read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLinks {
    pub metadata: crate::model::ViewMetadata,
    pub outgoing: Vec<mneme_notes::linking::NoteLink>,
    pub backlinks: Vec<mneme_notes::vault::NoteSummary>,
    pub mentions: mneme_notes::linking::mentions::ScanReport,
    /// Why this note's own source produced no outgoing links, when it has none.
    ///
    /// An unavailable or non-UTF-8 source is a failure to read, never evidence
    /// that the note contains no links.
    pub outgoing_unavailable: Option<String>,
    /// Other in-scope notes whose source was parsed for links.
    pub scanned: usize,
    /// Number of notes in the authorized scope at the scanned revision.
    pub total_in_scope: usize,
    /// Other notes whose source was not parsed, with the reason.
    pub skipped: Vec<String>,
    /// Set when the scope held more notes than the index bound.
    pub truncated: bool,
    /// Set when every other in-scope note was parsed.
    pub exhaustive: bool,
}

impl NoteLinks {
    /// Label one core link report with the index's revision.
    pub fn from_report(
        index: &mneme_notes::vault::NoteIndex,
        document: mneme_core::RecordId,
        report: mneme_notes::vault::LinkReport,
    ) -> NoteLinks {
        NoteLinks {
            metadata: catalog_metadata(index.key()),
            outgoing: report.outgoing,
            backlinks: report.backlinks,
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
}

impl std::fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Vault")
            .field("root", &self.root)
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
#[allow(unknown_lints, ambient_env)] // launcher default-path resolution boundary
pub fn default_workspace_path() -> std::path::PathBuf {
    workspace_path_for(
        std::env::var_os("MNEME_WORKSPACE").map(std::path::PathBuf::from),
        std::env::var_os("XDG_DATA_HOME").map(std::path::PathBuf::from),
        std::env::var_os("HOME").map(std::path::PathBuf::from),
    )
}

pub fn workspace_path_for(
    explicit: Option<std::path::PathBuf>,
    xdg_data_home: Option<std::path::PathBuf>,
    home: Option<std::path::PathBuf>,
) -> std::path::PathBuf {
    // An empty variable is an unset variable, and a relative data directory is
    // not a data directory: both fall through to the next documented choice
    // instead of resolving to a path relative to whatever the cwd happens to be.
    if let Some(path) = explicit.filter(|path| !path.as_os_str().is_empty()) {
        return path;
    }
    let data_home = xdg_data_home
        .filter(|path| is_usable_base(path))
        .or_else(|| {
            home.filter(|path| is_usable_base(path))
                .map(|home| home.join(".local/share"))
        });
    data_home
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("mneme")
}

fn is_usable_base(path: &std::path::Path) -> bool {
    !path.as_os_str().is_empty() && path.is_absolute()
}

impl Vault {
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
            actor: actor.into(),
            scope,
            recovery,
            note_recovery,
            cache,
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
            actor: actor.into(),
            scope,
            recovery: None,
            note_recovery: crate::model::opening::OpenRecovery::Startup,
            cache,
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
        Self::ensure(root, actor, scope)
    }

    /// The folder whose files are this vault's notes, when the vault keeps its
    /// notes in place.
    pub fn folder(&self) -> Option<std::path::PathBuf> {
        let tree = mneme_store::payload::WorkingTree::of(&self.root).ok()?;
        (tree == mneme_store::payload::WorkingTree::Parent)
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
                scan = scan.refusing(&path);
                failed.push((path, reason));
            }
        }
        let imported = members
            .iter()
            .filter(|member| !failed.iter().any(|(path, _)| *path == member.path));
        let (added, changed): (Vec<_>, Vec<_>) =
            imported.partition(|member| member.document_id.is_none());
        let conflicts = if plan.conflicts.is_empty() {
            Vec::new()
        } else {
            folder::compared(&self.root, &self.index()?, plan.conflicts)
        };
        Ok(folder::Report {
            added: added.len(),
            changed: changed.len(),
            missing: plan
                .missing
                .into_iter()
                .map(|located| located.path)
                .collect(),
            failed,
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
        let sources = reads.list_sources_in(&self.scope);
        let suppressions = workspace.active_suppressions()?;
        let drafts = crate::model::DraftStore::new(&self.root);
        let notes = sources
            .into_iter()
            .filter(|source| !is_forgotten(&suppressions, source.document_id))
            .map(|source| catalog_note(&drafts, source))
            .collect();
        Ok(mneme_notes::ports::Catalog {
            key: mneme_notes::ports::CatalogKey {
                revision: reads.revision(),
                generation: reads.eligibility_generation(),
                scope: self.scope.clone(),
            },
            notes,
        })
    }

    /// Index every authorized note of the current revision.
    pub fn index(&self) -> Result<mneme_notes::vault::NoteIndex, crate::model::UiError> {
        mneme_notes::ports::read_index(&VaultCatalog { vault: self })
    }

    /// Read the inbox of this vault's scope: the proposals waiting for a
    /// decision and what actors other than this vault's own recorded.
    pub fn inbox(&self) -> Result<crate::model::review::Inbox, crate::model::UiError> {
        crate::model::ViewReader::open(&self.root, self.scope.clone(), self.cache.clone())
            .inbox(&self.actor)
    }

    /// List committed notes in the authorized scope.
    ///
    /// A note whose retained source is forgotten is absent from the committed
    /// snapshot and is never listed, so an erased note leaves the vault.
    pub fn notes(&self) -> Result<NoteListing, crate::model::UiError> {
        Ok(NoteListing::of(&self.index()?))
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
    /// The working file is the source of truth for the import. A pre-existing
    /// working file is reused only when it is byte-identical to the initial
    /// source, so an interrupted creation can be retried without overwriting
    /// someone else's file. The command identity covers the path, the revision
    /// the attempt was based on and the initial bytes, so creating a title that
    /// an earlier, since-moved note used is a new command; a working file this
    /// attempt created is removed when the import fails.
    pub fn create_note(
        &self,
        title: &str,
        format: mneme_notes::Format,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = validate_title(title)?;
        let initial = format.initial_source(&title);
        let slug = mneme_notes::linking::slug(&title);
        let path = format!("{slug}.{}", format.extension());
        self.create_source(&title, &path, &initial)
    }

    /// Create a new note whose first committed bytes are `source`, refusing a
    /// source larger than a note may be.
    pub fn create_note_from_source(
        &self,
        title: &str,
        format: mneme_notes::Format,
        source: &str,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = validate_title(title)?;
        let source_length = u64::try_from(source.len()).map_err(|_| {
            crate::model::UiError::State("source is larger than a note may be".to_owned())
        })?;
        if source_length > mneme_store::payload::MAX_WORKING_FILE_BYTES {
            return Err(crate::model::UiError::State(
                "source is larger than a note may be".to_owned(),
            ));
        }
        let path = format!(
            "{}.{}",
            mneme_notes::linking::slug(&title),
            format.extension()
        );
        self.create_source(&title, &path, source)
    }

    /// Create a new note at one validated relative path with authored source.
    pub fn create_note_at_path(
        &self,
        title: &str,
        path: &str,
        format: mneme_notes::Format,
        source: &str,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = validate_title(title)?;
        let path = validate_note_path(path)?;
        if mneme_notes::Format::of_path(&path) != format {
            return Err(crate::model::UiError::State(format!(
                "a {} note needs a .{} path",
                format.label(),
                format.extension()
            )));
        }
        self.create_source(&title, &path, source)
    }

    /// Open the daily note at `path`, creating it once with `source` when it
    /// does not exist.
    pub fn open_or_create_daily(
        &self,
        title: &str,
        path: &str,
        source: &str,
    ) -> Result<(mneme_core::RecordId, bool), crate::model::UiError> {
        if let Some(note) = self.index()?.at_path(path) {
            return Ok((note.document, false));
        }
        self.create_note_at_path(title, path, mneme_notes::Format::Markdown, source)
            .map(|document| (document, true))
    }

    /// Import exact initial bytes as one new note at `path`.
    fn create_source(
        &self,
        title: &str,
        path: &str,
        initial: &str,
    ) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        ensure_available(path, &mut workspace)?;
        let base = workspace.current_revision()?;
        let digest = mneme_core::ContentDigest::of_source_bytes(initial.as_bytes());
        let idempotency_key = format!("ui-create-{}-{}-{}", path, base.to_hex(), digest.to_hex());
        let working = mneme_store::payload::working_directory(&self.root)?.join(path);
        let mut needs_working_file_cleanup = false;
        match std::fs::read(&working) {
            Ok(bytes) if bytes == initial.as_bytes() => {}
            Ok(_) => {
                return Err(crate::model::UiError::Conflict(format!(
                    "a working file already exists at {path}"
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                mneme_store::payload::publish_working_file(&self.root, path, initial.as_bytes())
                    .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
                needs_working_file_cleanup = true;
            }
            Err(error) => return Err(crate::model::UiError::Io(error.to_string())),
        }
        let request = mneme_doc::ImportRequest {
            actor: self.actor.clone(),
            scope: self.scope.clone(),
            base_revision: base,
            idempotency_key,
            document_id: None,
            path: path.to_owned(),
            title: Some(title.to_owned()),
            policy: import_policy(),
            render_config: import_render_config(),
        };
        let result = mneme_doc::Documents::new(&mut workspace).import_working_file(request.clone());
        let result = match result {
            Err(error) if crate::model::may_have_committed(&error) => {
                mneme_doc::Documents::new(&mut workspace).import_working_file(request)
            }
            other => other,
        };
        match result {
            Ok(revision) if revision.path == path => Ok(revision.document_id),
            Ok(_) => Err(crate::model::UiError::Conflict(
                "the created note was not committed at its own path".to_owned(),
            )),
            Err(error) => {
                if needs_working_file_cleanup {
                    // The import failure is the outcome the caller acts on;
                    // removing the working file this attempt created is
                    // best-effort cleanup.
                    #[allow(unknown_lints, ignored_result)]
                    // best-effort cleanup after the reported import failure
                    let _ = std::fs::remove_file(&working);
                }
                Err(error.into())
            }
        }
    }

    /// Rename a note's title and logical path in one committed revision.
    pub fn rename_note(
        &self,
        document: mneme_core::RecordId,
        title: &str,
        path: &str,
    ) -> Result<NoteChange, crate::model::UiError> {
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
    ) -> Result<NoteChange, crate::model::UiError> {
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
    ) -> Result<NoteChange, crate::model::UiError> {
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

    fn scoped_document(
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
    ) -> Result<NoteChange, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let (current_path, current_title, source) =
            self.current_note_state(&mut workspace, document)?;
        let is_title_changed = title.as_deref().is_some_and(|title| title != current_title);
        if path == current_path && !is_title_changed {
            return Err(crate::model::UiError::State(
                "title and path are unchanged".to_owned(),
            ));
        }
        let working_root = mneme_store::payload::working_directory(&self.root)?;
        let destination = working_root.join(path);
        if destination.exists() {
            let existing = std::fs::read(&destination)
                .map_err(|error| crate::model::UiError::Io(error.to_string()))?;
            if existing != source {
                return Err(crate::model::UiError::Conflict(format!(
                    "a working file already exists at {path}"
                )));
            }
        }
        // The command identity names the move this view intended, so archiving,
        // restoring and archiving again are three distinct commands instead of
        // a replay of the first one.
        let base = workspace.current_revision()?;
        let digest = mneme_core::ContentDigest::of_source_bytes(
            format!(
                "{current_path}\u{0}{}\u{0}{path}",
                title.clone().unwrap_or_default()
            )
            .as_bytes(),
        );
        let request = mneme_doc::MoveRequest {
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
            title: title.clone(),
        };
        let target = title.clone().unwrap_or_else(|| current_title.clone());
        let updates = self.link_updates(document, &target)?;
        let relinked = updates.documents.len();
        let revision =
            mneme_doc::Documents::new(&mut workspace).move_with_updates(request, updates)?;
        if revision.path != path {
            return Err(crate::model::UiError::Conflict(
                "the committed move did not reach the requested path".to_owned(),
            ));
        }
        self.publish_moved_working_file(&working_root, path, &current_path, &source)?;
        let mut change = note_change(document, path, title, current_title, revision)?;
        change.relinked = relinked;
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

    /// Delete a note for good: its source is forgotten, so its content, its
    /// working file and what was derived from it leave the vault and the same
    /// bytes cannot be imported again.
    pub fn delete_note(&self, document: mneme_core::RecordId) -> Result<(), crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let view = mneme_doc::Documents::new(&mut workspace).document(document)?;
        if view.record.scope != self.scope {
            return Err(crate::model::UiError::Denied);
        }
        let base = workspace.current_revision()?;
        mneme_retention::Engine::new(&mut workspace)
            .execute(mneme_retention::Request {
                actor: self.actor.clone(),
                scope: self.scope.clone(),
                base_revision: base,
                idempotency_key: format!("ui-delete-{}-{}", document.to_hex(), base.to_hex()),
                operation: mneme_retention::OperationKind::Forget,
                selector: mneme_retention::Selector::Source(view.source.source),
                effective: None,
                policy: mneme_retention::Policy {
                    version: mneme_retention::POLICY_VERSION.to_owned(),
                    retain_assertion_after_prune: true,
                    block_content_replay: true,
                    retain_withdrawn_evidence_metadata: true,
                },
            })
            .map_err(|error| crate::model::UiError::State(error.to_string()))?;
        Ok(())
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
    ) -> Result<NoteSearch, crate::model::UiError> {
        let query = mneme_notes::search::validated_query(query)
            .map_err(|refusal| crate::model::UiError::State(refusal.reason()))?;
        let index = self.index()?;
        let report = mneme_notes::search::run(&index, &query, limit)
            .map_err(|refusal| crate::model::UiError::State(refusal.reason()))?;
        Ok(NoteSearch::from_report(&index, report))
    }

    /// Derive outgoing links and backlinks for one committed note.
    pub fn links_for(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<NoteLinks, crate::model::UiError> {
        let index = self.index()?;
        let report = index.links(document).ok_or(crate::model::UiError::Denied)?;
        let mut links = NoteLinks::from_report(&index, document, report);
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

/// The [`mneme_notes::ports::CatalogSource`] adapter over one vault.
struct VaultCatalog<'a> {
    vault: &'a Vault,
}

impl mneme_notes::ports::CatalogSource for VaultCatalog<'_> {
    type Error = crate::model::UiError;

    fn read_catalog(&self) -> Result<mneme_notes::ports::Catalog, Self::Error> {
        self.vault.catalog()
    }
}

/// The document policy notes are imported under.
fn import_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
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
fn catalog_metadata(key: &mneme_notes::ports::CatalogKey) -> crate::model::ViewMetadata {
    crate::model::ViewMetadata {
        revision: key.revision,
        generation: key.generation,
        scope: key.scope.clone(),
        schema_version: mneme_core::wire::PRODUCTION_SCHEMA_VERSION,
        rule_version: crate::model::VIEW_RULE_VERSION.to_owned(),
        index_version: crate::model::VIEW_INDEX_VERSION.to_owned(),
    }
}

/// One authorized document as a catalog note, its source decoded as text.
fn catalog_note(
    drafts: &crate::model::DraftStore,
    source: mneme_doc::DocumentSource,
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

fn ensure_available(
    path: &str,
    workspace: &mut mneme_store::Workspace,
) -> Result<(), crate::model::UiError> {
    if mneme_doc::Documents::new(workspace)
        .document_by_path(path)?
        .is_some()
    {
        return Err(crate::model::UiError::Conflict(format!(
            "a note already exists at {path}"
        )));
    }
    Ok(())
}

fn note_change(
    document: mneme_core::RecordId,
    path: &str,
    title: Option<String>,
    current_title: String,
    revision: mneme_doc::DocumentRevision,
) -> Result<NoteChange, crate::model::UiError> {
    Ok(NoteChange {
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

fn validate_title(title: &str) -> Result<String, crate::model::UiError> {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(crate::model::UiError::State(
            "note title is required".to_owned(),
        ));
    }
    if title.chars().count() > NOTE_TITLE_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "note title exceeds {NOTE_TITLE_LIMIT} characters"
        )));
    }
    if title.chars().any(char::is_control) {
        return Err(crate::model::UiError::State(
            "note title cannot contain control characters".to_owned(),
        ));
    }
    Ok(title)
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
        assert!(validate_title(&"x".repeat(NOTE_TITLE_LIMIT + 1)).is_err());
        assert!(validate_title("bad\u{7}title").is_err());
        assert_eq!(
            validate_title("  Good\tTitle ").expect("title"),
            "Good Title"
        );
    }

    #[test]
    fn workspace_path_resolution_prefers_explicit_then_xdg_then_home() {
        assert_eq!(
            workspace_path_for(
                Some(std::path::PathBuf::from("/explicit")),
                Some(std::path::PathBuf::from("/xdg")),
                Some(std::path::PathBuf::from("/home/user")),
            ),
            std::path::PathBuf::from("/explicit")
        );
        assert_eq!(
            workspace_path_for(
                None,
                Some(std::path::PathBuf::from("/xdg")),
                Some(std::path::PathBuf::from("/home/user")),
            ),
            std::path::PathBuf::from("/xdg/mneme")
        );
        assert_eq!(
            workspace_path_for(None, None, Some(std::path::PathBuf::from("/home/user"))),
            std::path::PathBuf::from("/home/user/.local/share/mneme")
        );
        assert_eq!(
            workspace_path_for(None, None, None),
            std::path::PathBuf::from("./mneme")
        );
    }

    #[test]
    fn workspace_path_resolution_ignores_empty_and_relative_values() {
        assert_eq!(
            workspace_path_for(
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("relative/data")),
                Some(std::path::PathBuf::from("/home/user")),
            ),
            std::path::PathBuf::from("/home/user/.local/share/mneme")
        );
        assert_eq!(
            workspace_path_for(
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("")),
                Some(std::path::PathBuf::from("")),
            ),
            std::path::PathBuf::from("./mneme")
        );
        assert_eq!(
            workspace_path_for(None, Some(std::path::PathBuf::from("/xdg")), None),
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
}
