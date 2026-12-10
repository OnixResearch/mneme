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

pub mod catalog;
pub(crate) mod cluster;
pub mod creation;
pub mod daily;
pub mod exchange;
pub mod folder;
pub(crate) mod graph;
mod helpers;
pub mod intake;
pub mod p2p;
pub mod pins;
pub mod prefs;
pub mod query;
pub mod replace;
pub mod revisions;
pub mod workers;
pub(crate) use helpers::*;

/// Note files one import commit carries at most.
const FOLDER_IMPORT_BATCH: usize = 500;
/// Aggregate source bytes accepted by one document batch.
const DOCUMENT_SOURCE_BYTE_LIMIT: usize = 4 * 1024 * 1024;
/// Aggregate source bytes one replace review holds before and after.
const REPLACEMENT_SOURCE_BYTE_LIMIT: usize = 2 * DOCUMENT_SOURCE_BYTE_LIMIT;
/// Changed source lines one replace review displays at most.
const REPLACEMENT_LINE_LIMIT: usize = 10_000;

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
    /// served base while another refresh runs.
    index_cache: std::sync::Arc<std::sync::Mutex<catalog::IndexSlot>>,
    /// The lock the draft samples of this vault and its clones are taken
    /// under, one at a time and numbered in order, so of two reads of one
    /// revision the one that observed the draft store later wins.
    draft_samples: std::sync::Arc<catalog::DraftSampler>,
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
            draft_samples: std::sync::Arc::default(),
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
            draft_samples: std::sync::Arc::default(),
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
        let folder::FolderReview {
            conflicts,
            missing,
            merged,
        } = self.review_folder_changes(plan)?;
        if !merged.is_empty() {
            scan = folder::walk(&self.root, &scan)?;
        }
        Ok(folder::Report {
            added: added.len(),
            changed: changed.len(),
            missing,
            failed,
            refused,
            conflicts,
            merged,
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

    /// Deterministic non-secret vault identifier for P2P pairing tickets.
    #[must_use]
    pub fn p2p_vault_id(&self) -> String {
        p2p::derive_vault_id(&self.root, &self.scope)
    }

    /// Deterministic non-secret 64-hex local endpoint identifier for this workspace.
    #[must_use]
    pub fn p2p_local_endpoint_id(&self) -> String {
        p2p::derive_local_endpoint_id(&self.root)
    }

    /// Load this workspace's persisted P2P sync settings and peer trust table.
    pub fn load_p2p_state(&self) -> Result<p2p::P2pSyncState, p2p::P2pError> {
        p2p::P2pSyncStore::load(
            &self.root,
            self.p2p_local_endpoint_id(),
            self.p2p_vault_id(),
        )
    }

    /// Persist this workspace's P2P sync settings and peer trust table atomically.
    pub fn save_p2p_state(&self, state: &p2p::P2pSyncState) -> Result<(), p2p::P2pError> {
        p2p::P2pSyncStore::save(&self.root, state)
    }

    /// Read the workspace's current erasure/eligibility barrier generation.
    pub fn p2p_erasure_generation(&self) -> Result<u64, crate::model::UiError> {
        let workspace = self.open_workspace_handle()?;
        workspace
            .eligibility_generation()
            .map_err(crate::model::UiError::from)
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
        let workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let (_, view) =
            crate::model::points::load_scoped_document_view(&workspace, document, &self.scope)?;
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
        let (head, view) =
            crate::model::points::load_scoped_document_view(&workspace, document, &self.scope)?;
        self.forget_note_version(&mut workspace, document, view.source, head.revision)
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
        let (_, view, source) =
            crate::model::points::load_scoped_document_bytes(workspace, document, &self.scope)?;
        let path = view
            .path
            .ok_or_else(|| crate::model::UiError::State("note has no logical path".to_owned()))?;
        Ok((path, view.title, source))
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

#[cfg(test)]
mod tests;
