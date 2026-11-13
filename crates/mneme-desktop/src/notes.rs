//! Scoped vault navigation and derived note links.
//!
//! The vault lists committed documents, creates notes through the document
//! coordinator, and derives wiki links and backlinks from committed sources.
//! Nothing here is a second source of truth: link results are presentation
//! state bound to one workspace revision and eligibility generation.
#![forbid(unsafe_code)]

/// Maximum number of notes listed in the sidebar.
pub const VAULT_NOTE_LIMIT: usize = 500;
/// Maximum number of notes scanned when deriving backlinks.
pub const LINK_SCAN_LIMIT: usize = 500;
/// Maximum retained source bytes read for one note during a link scan.
pub const LINK_SOURCE_LIMIT: usize = 512 * 1024;
/// Maximum title length accepted by note creation.
pub const NOTE_TITLE_LIMIT: usize = 200;

/// One note shown in the vault sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSummary {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
    pub pending_draft: bool,
}

/// A bounded vault inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteListing {
    pub notes: Vec<NoteSummary>,
    pub total: usize,
    pub truncated: bool,
}

/// Prefix used for archived note paths.
pub const ARCHIVE_PREFIX: &str = "archive/";
/// Maximum submitted search query length.
pub const SEARCH_QUERY_LIMIT: usize = 200;
/// Maximum notes scanned for one search.
pub const SEARCH_SCAN_LIMIT: usize = 500;
/// Maximum search hits returned.
pub const SEARCH_RESULT_LIMIT: usize = 20;
/// Maximum characters in one search snippet.
pub const SEARCH_SNIPPET_CHARS: usize = 160;

/// A committed note after a rename, archive, or restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteChange {
    pub document: mneme_core::RecordId,
    pub title: String,
    pub path: String,
    pub revision: mneme_core::WorkspaceRevisionId,
}

/// Which field produced a search match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchKind {
    Title,
    Path,
    Source,
}

impl MatchKind {
    /// Stable label used by the shell.
    pub fn label(self) -> &'static str {
        match self {
            MatchKind::Title => "title",
            MatchKind::Path => "path",
            MatchKind::Source => "content",
        }
    }
}

/// One bounded search hit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSearchHit {
    pub note: NoteSummary,
    pub kind: MatchKind,
    pub matches: usize,
    pub snippet: Option<String>,
}

/// One bounded committed-source search result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteSearch {
    pub metadata: crate::model::ViewMetadata,
    pub query: String,
    pub hits: Vec<NoteSearchHit>,
    /// In-scope notes examined, whether the match was decided by title, path or
    /// source bytes.
    pub scanned: usize,
    /// In-scope notes whose source could not be read or exceeded the byte bound.
    pub skipped: Vec<String>,
    /// Set when the scan bound or the result limit ended the scan early.
    pub truncated: bool,
    /// Set when every in-scope note was examined and no source was skipped.
    pub exhaustive: bool,
}

/// One wiki link observed in a committed note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkProblem {
    Unresolved,
    Ambiguous,
}

/// One outgoing wiki link with its derived resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLink {
    pub label: String,
    pub target: String,
    pub resolved: Option<mneme_core::RecordId>,
    pub problem: Option<LinkProblem>,
}

/// Derived link state for one note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteLinks {
    pub metadata: crate::model::ViewMetadata,
    pub outgoing: Vec<NoteLink>,
    pub backlinks: Vec<NoteSummary>,
    /// Why this note's own source produced no outgoing links, when it has none.
    ///
    /// An unavailable or non-UTF-8 source is a failure to read, never evidence
    /// that the note contains no links.
    pub outgoing_unavailable: Option<String>,
    /// Number of in-scope notes whose source was scanned.
    pub scanned: usize,
    /// Number of notes in the authorized scope at the scanned revision.
    pub total_in_scope: usize,
    /// Notes that could not be read or exceeded the byte bound.
    pub skipped: Vec<String>,
    /// Set when the scan-limit bound excluded notes.
    pub truncated: bool,
    /// Set when the scan covered every in-scope note that could be read.
    pub exhaustive: bool,
}

/// A workspace-level notes controller.
#[derive(Clone)]
pub struct Vault {
    root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    /// Startup recovery failure, when `ensure` could not recover the workspace.
    recovery: Option<String>,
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
        let recovery = crate::model::recover_workspace(&mut workspace);
        Ok(Vault {
            root: root.to_path_buf(),
            actor: actor.into(),
            scope,
            recovery,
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
            cache,
        }
    }

    /// The workspace root.
    pub fn root(&self) -> &std::path::Path {
        &self.root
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

    /// List committed notes in the authorized scope.
    ///
    /// A note whose retained source is forgotten is absent from the committed
    /// snapshot and is never listed, so an erased note leaves the vault.
    pub fn notes(&self) -> Result<NoteListing, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let summaries = mneme_doc::Documents::new(&mut workspace).list_documents()?;
        let suppressions = workspace.active_suppressions()?;
        Ok(self.listing(summaries, &suppressions))
    }

    fn listing(
        &self,
        summaries: Vec<mneme_doc::DocumentSummary>,
        suppressions: &[mneme_store::RetentionSuppression],
    ) -> NoteListing {
        let drafts = crate::model::DraftStore::new(&self.root);
        let mut total = 0;
        let mut notes = Vec::new();
        for summary in summaries {
            if summary.scope != self.scope {
                continue;
            }
            if is_forgotten(suppressions, summary.document_id) {
                continue;
            }
            total += 1;
            if notes.len() >= VAULT_NOTE_LIMIT {
                continue;
            }
            let is_pending_draft = drafts
                .load(summary.document_id)
                .map(|draft| draft.is_some())
                .unwrap_or(true);
            notes.push(NoteSummary {
                document: summary.document_id,
                title: summary.title,
                path: summary
                    .path
                    .unwrap_or_else(|| format!("<{}>", summary.document_id)),
                pending_draft: is_pending_draft,
            });
        }
        NoteListing {
            truncated: total > notes.len(),
            total,
            notes,
        }
    }

    /// Open one committed note with the shared document controller.
    pub fn open_note(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<crate::model::WorkspaceController, crate::model::UiError> {
        crate::model::WorkspaceController::open_shared(
            &self.root,
            &self.actor,
            self.scope.clone(),
            document,
            self.cache.clone(),
        )
    }

    /// Create a new note and return its canonical document identity.
    ///
    /// The working file is the source of truth for the import. A pre-existing
    /// working file is reused only when it is byte-identical to the initial
    /// source, so an interrupted creation can be retried without overwriting
    /// someone else's file. The command identity covers the path, the revision
    /// the attempt was based on and the initial bytes, so creating a title that
    /// an earlier, since-moved note used is a new command; a working file this
    /// attempt created is removed when the import fails.
    pub fn create_note(&self, title: &str) -> Result<mneme_core::RecordId, crate::model::UiError> {
        let title = validate_title(title)?;
        let path = format!("{}.adoc", slug(&title));
        let initial = format!("= {title}\n\n");
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        ensure_available(&path, &mut workspace)?;
        let base = workspace.current_revision()?;
        let digest = mneme_core::ContentDigest::of_source_bytes(initial.as_bytes());
        let idempotency_key = format!("ui-create-{}-{}-{}", path, base.to_hex(), digest.to_hex());
        let working = self.root.join("working").join(&path);
        let mut needs_working_file_cleanup = false;
        match std::fs::read(&working) {
            Ok(bytes) if bytes == initial.as_bytes() => {}
            Ok(_) => {
                return Err(crate::model::UiError::Conflict(format!(
                    "a working file already exists at {path}"
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                mneme_store::payload::publish_working_file(&self.root, &path, initial.as_bytes())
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
            path: path.clone(),
            title: Some(title),
            policy: mneme_doc::DocumentPolicy {
                allowed_roots: vec![String::new()],
                max_depth: 8,
                max_inputs: 64,
                max_total_source_bytes: 4 * 1024 * 1024,
                max_expanded_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
            render_config: mneme_doc::RenderConfig {
                version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                include_entity_metadata: true,
                max_output_bytes: 8 * 1024 * 1024,
                max_time_ms: 1_000,
            },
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
        if is_archived_path(&path) {
            return Err(crate::model::UiError::State(
                "note is already archived".to_owned(),
            ));
        }
        let destination = format!("{ARCHIVE_PREFIX}{path}");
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
            .strip_prefix(ARCHIVE_PREFIX)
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
        let working_root = self.root.join("working");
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
        let revision = mneme_doc::Documents::new(&mut workspace).move_document(request)?;
        if revision.path != path {
            return Err(crate::model::UiError::Conflict(
                "the committed move did not reach the requested path".to_owned(),
            ));
        }
        self.publish_moved_working_file(&working_root, path, &current_path, &source)?;
        note_change(document, path, title, current_title, revision)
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

    /// Search titles, paths, and committed sources under explicit bounds.
    ///
    /// Results are one hit per note with the strongest matching field. The
    /// result reports skipped notes and whether the scan or result set was
    /// bounded; it never claims factual absence.
    #[allow(unknown_lints, usize_in_public_api)] // result limits mirror collection lengths
    pub fn search_notes(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<NoteSearch, crate::model::UiError> {
        let query = validated_search_query(query)?;
        let limit = limit.clamp(1, SEARCH_RESULT_LIMIT);
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        // The scope filter runs before any source byte is read, and the labels
        // come from the same pinned window as the results they describe.
        let (summaries, metadata) = pinned_in_scope_summaries(&mut workspace, &self.scope)?;
        let documents = mneme_doc::Documents::new(&mut workspace);
        let needle = query.to_lowercase();
        let scan = scan_note_sources(&documents, &summaries, &needle, &query, limit);
        Ok(NoteSearch {
            metadata,
            query,
            hits: scan.hits,
            scanned: scan.scanned,
            skipped: scan.skipped,
            truncated: scan.truncated,
            exhaustive: scan.exhaustive,
        })
    }

    /// Derive outgoing links and backlinks for one committed note.
    pub fn links_for(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<NoteLinks, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let (summaries, metadata) = pinned_in_scope_summaries(&mut workspace, &self.scope)?;
        let index = summary_resolution_index(&summaries);
        let current = summaries
            .iter()
            .find(|summary| summary.document_id == document)
            .ok_or(crate::model::UiError::Denied)?;
        let documents = mneme_doc::Documents::new(&mut workspace);
        let (outgoing, outgoing_unavailable) = match read_source_text(&documents, current) {
            Ok(text) => (outgoing_links(&text, &index), None),
            Err(reason) => (Vec::new(), Some(reason)),
        };
        let backlinks = collect_note_backlinks(&documents, &summaries, document, &index);
        let total_in_scope = summaries.len();
        let is_exhaustive = !backlinks.truncated && backlinks.skipped.is_empty();
        Ok(NoteLinks {
            metadata,
            outgoing,
            backlinks: backlinks.notes,
            outgoing_unavailable,
            scanned: backlinks.scanned,
            total_in_scope,
            skipped: backlinks.skipped,
            truncated: backlinks.truncated,
            exhaustive: is_exhaustive,
        })
    }

    /// Resolve a link target from unsaved draft text against the whole vault.
    ///
    /// The sidebar listing is capped, so resolving against it would report a
    /// duplicate title beyond the cap as unique and a target beyond the cap as
    /// unresolved. This reads the full committed inventory of the authorized
    /// scope instead.
    pub fn resolve_draft_link(
        &self,
        target: &str,
    ) -> Result<LinkResolution, crate::model::UiError> {
        let mut workspace = crate::model::open_workspace(&self.root, &self.cache)?;
        let (summaries, _metadata) = pinned_in_scope_summaries(&mut workspace, &self.scope)?;
        let index = summary_resolution_index(&summaries);
        Ok(match resolve(&index, target) {
            Resolution::Resolved(id) => LinkResolution::Resolved(id),
            Resolution::Unresolved => LinkResolution::Unresolved,
            Resolution::Ambiguous => LinkResolution::Ambiguous,
        })
    }
}

struct NoteBacklinks {
    notes: Vec<NoteSummary>,
    scanned: usize,
    skipped: Vec<String>,
    truncated: bool,
}

/// The outcome of resolving a link target against the committed vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkResolution {
    /// Exactly one authorized note matches the target.
    Resolved(mneme_core::RecordId),
    /// No authorized note matches the target.
    Unresolved,
    /// More than one authorized note matches the target.
    Ambiguous,
}

fn outgoing_links(text: &str, index: &ResolutionIndex) -> Vec<NoteLink> {
    wiki_links(text)
        .into_iter()
        .map(|link| {
            let resolution = resolve(index, &link.target);
            NoteLink {
                label: link.label,
                target: link.target,
                resolved: match resolution {
                    Resolution::Resolved(id) => Some(id),
                    Resolution::Unresolved | Resolution::Ambiguous => None,
                },
                problem: match resolution {
                    Resolution::Resolved(_) => None,
                    Resolution::Unresolved => Some(LinkProblem::Unresolved),
                    Resolution::Ambiguous => Some(LinkProblem::Ambiguous),
                },
            }
        })
        .collect()
}

fn collect_note_backlinks(
    documents: &mneme_doc::Documents<'_>,
    summaries: &[mneme_doc::DocumentSummary],
    document: mneme_core::RecordId,
    index: &ResolutionIndex,
) -> NoteBacklinks {
    let mut notes = Vec::with_capacity(summaries.len());
    let mut skipped = Vec::with_capacity(summaries.len());
    let mut scanned = 0;
    let mut is_truncated = false;
    for summary in summaries {
        if summary.document_id == document {
            continue;
        }
        if scanned >= LINK_SCAN_LIMIT {
            is_truncated = true;
            break;
        }
        let text = match read_source_text(documents, summary) {
            Ok(text) => text,
            Err(reason) => {
                skipped.push(reason);
                continue;
            }
        };
        if text.len() > LINK_SOURCE_LIMIT {
            skipped.push(format!("{}: exceeds link scan bound", summary.title));
            continue;
        }
        scanned += 1;
        if wiki_links(&text).iter().any(|link| {
            matches!(resolve(index, &link.target), Resolution::Resolved(id) if id == document)
        }) {
            notes.push(NoteSummary {
                document: summary.document_id,
                title: summary.title.clone(),
                path: summary
                    .path
                    .clone()
                    .unwrap_or_else(|| format!("<{}>", summary.document_id)),
                pending_draft: false,
            });
        }
    }
    notes.sort_by(|left, right| {
        normalize(&left.title)
            .cmp(&normalize(&right.title))
            .then_with(|| left.document.to_hex().cmp(&right.document.to_hex()))
    });
    NoteBacklinks {
        notes,
        scanned,
        skipped,
        truncated: is_truncated,
    }
}

/// The in-scope document inventory and the labels of the revision it came from.
///
/// A workspace revision only moves forward, so equal labels before and after
/// the read prove that every document in the result was read at that one
/// revision; a read that straddles a commit is refused instead of being
/// reported under either label.
fn pinned_in_scope_summaries(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<(Vec<mneme_doc::DocumentSummary>, crate::model::ViewMetadata), crate::model::UiError> {
    let before = crate::model::ViewMetadata::capture(workspace, scope)?;
    let summaries = mneme_doc::Documents::new(workspace).list_documents()?;
    let after = crate::model::ViewMetadata::capture(workspace, scope)?;
    if before != after {
        return Err(crate::model::UiError::Conflict(
            "the workspace changed while the notes were read; retry the query".to_owned(),
        ));
    }
    let in_scope = summaries
        .into_iter()
        .filter(|summary| summary.scope == *scope)
        .collect();
    Ok((in_scope, before))
}

/// Read one note's committed source as text, or the reason it is unavailable.
fn read_source_text(
    documents: &mneme_doc::Documents<'_>,
    summary: &mneme_doc::DocumentSummary,
) -> Result<String, String> {
    match documents.source_bytes(summary.document_id) {
        Ok(bytes) => {
            String::from_utf8(bytes).map_err(|_| format!("{}: source is not UTF-8", summary.title))
        }
        Err(_) => Err(format!("{}: source unavailable", summary.title)),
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
    })
}

/// One parsed wiki link before resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WikiLink {
    pub label: String,
    pub target: String,
}

/// Extract `[[target]]`, `[[target|alias]]`, and `[[target#heading]]` links.
///
/// AsciiDoc inline anchors use `[[id,text]]`; a comma without an alias pipe is
/// treated as an anchor and skipped. Fenced listing blocks, comment blocks, and
/// inline monospace spans are not link sources.
pub fn wiki_links(source: &str) -> Vec<WikiLink> {
    let mut links = Vec::with_capacity(source.lines().count());
    let mut seen = std::collections::BTreeSet::new();
    let mut is_in_code = false;
    let mut is_in_comment = false;
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("////") {
            is_in_comment = !is_in_comment;
            continue;
        }
        if is_in_comment {
            continue;
        }
        // A listing (`----`) or literal (`....`) block renders as code, so its
        // delimiters open and close verbatim regions exactly as the preview
        // reads them; a `[[...]]` inside is text, never a link.
        if is_block_delimiter(trimmed, '-') || is_block_delimiter(trimmed, '.') {
            is_in_code = !is_in_code;
            continue;
        }
        if is_in_code {
            continue;
        }
        let stripped = strip_monospace(trimmed);
        let characters: Vec<char> = stripped.chars().collect();
        let mut index = 0;
        while index + 1 < characters.len() {
            if characters[index] == '[' && characters[index + 1] == '[' {
                let end = characters
                    .get(index + 2..)
                    .and_then(|rest| {
                        rest.windows(2)
                            .position(|pair| pair[0] == ']' && pair[1] == ']')
                    })
                    .map(|offset| index + 2 + offset);
                let Some(end) = end else {
                    break;
                };
                let raw: String = characters[index + 2..end].iter().collect();
                if let Some(link) = parse_wiki_target(&raw) {
                    let key = format!("{}\u{0}{}", normalize(&link.target), link.label);
                    if seen.insert(key) {
                        links.push(link);
                    }
                }
                index = end + 2;
                continue;
            }
            index += 1;
        }
    }
    links
}

/// Whether one line is a block delimiter of at least four identical characters.
fn is_block_delimiter(line: &str, character: char) -> bool {
    line.len() >= 4 && line.chars().all(|candidate| candidate == character)
}

fn strip_monospace(line: &str) -> String {
    let mut output = String::with_capacity(line.len());
    let mut is_in_code = false;
    for character in line.chars() {
        if character == '`' {
            is_in_code = !is_in_code;
            continue;
        }
        if !is_in_code {
            output.push(character);
        }
    }
    output
}

fn parse_wiki_target(raw: &str) -> Option<WikiLink> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\n') {
        return None;
    }
    if raw.contains(',') && !raw.contains('|') {
        return None;
    }
    let (target, label) = match raw.split_once('|') {
        Some((target, label)) => (target.trim(), label.trim()),
        None => (raw, raw),
    };
    let target = target.split('#').next().unwrap_or(target).trim();
    if target.is_empty() {
        return None;
    }
    let label = if raw.contains('|') && !label.is_empty() {
        label
    } else {
        target
    };
    Some(WikiLink {
        label: label.to_owned(),
        target: target.to_owned(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resolution {
    Resolved(mneme_core::RecordId),
    Unresolved,
    Ambiguous,
}

struct NoteSearchScan {
    hits: Vec<NoteSearchHit>,
    skipped: Vec<String>,
    scanned: usize,
    truncated: bool,
    exhaustive: bool,
}

fn validated_search_query(query: &str) -> Result<String, crate::model::UiError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(crate::model::UiError::State(
            "search query is required".to_owned(),
        ));
    }
    if query.chars().count() > SEARCH_QUERY_LIMIT {
        return Err(crate::model::UiError::State(format!(
            "search query exceeds {SEARCH_QUERY_LIMIT} characters"
        )));
    }
    Ok(query.to_owned())
}

fn scan_note_sources(
    documents: &mneme_doc::Documents<'_>,
    summaries: &[mneme_doc::DocumentSummary],
    needle: &str,
    query: &str,
    limit: usize,
) -> NoteSearchScan {
    let mut hits = Vec::with_capacity(summaries.len());
    let mut skipped = Vec::with_capacity(summaries.len());
    let mut scanned = 0;
    let mut is_truncated = false;
    let mut is_exhaustive = true;
    for summary in summaries {
        if scanned >= SEARCH_SCAN_LIMIT {
            is_truncated = true;
            is_exhaustive = false;
            break;
        }
        let (hit, skip) = scan_note_source(documents, summary, needle, query);
        scanned += 1;
        if let Some(skip) = skip {
            skipped.push(skip);
            is_exhaustive = false;
        }
        if let Some(hit) = hit {
            hits.push(hit);
            if hits.len() > limit {
                is_truncated = true;
                is_exhaustive = false;
                break;
            }
        }
    }
    sort_note_hits(&mut hits);
    hits.truncate(limit);
    NoteSearchScan {
        hits,
        skipped,
        scanned,
        truncated: is_truncated,
        exhaustive: is_exhaustive,
    }
}

fn scan_note_source(
    documents: &mneme_doc::Documents<'_>,
    summary: &mneme_doc::DocumentSummary,
    needle: &str,
    query: &str,
) -> (Option<NoteSearchHit>, Option<String>) {
    let path = summary
        .path
        .clone()
        .unwrap_or_else(|| format!("<{}>", summary.document_id));
    let title_matches = summary.title.to_lowercase().match_indices(needle).count();
    let path_matches = path.to_lowercase().match_indices(needle).count();
    if title_matches > 0 || path_matches > 0 {
        let (kind, matches) = if title_matches > 0 {
            (MatchKind::Title, title_matches)
        } else {
            (MatchKind::Path, path_matches)
        };
        return (
            Some(NoteSearchHit {
                note: NoteSummary {
                    document: summary.document_id,
                    title: summary.title.clone(),
                    path,
                    pending_draft: false,
                },
                kind,
                matches,
                snippet: None,
            }),
            None,
        );
    }
    let text = match read_source_text(documents, summary) {
        Ok(text) => text,
        Err(reason) => return (None, Some(reason)),
    };
    if text.len() > LINK_SOURCE_LIMIT {
        return (
            None,
            Some(format!("{}: exceeds search byte bound", summary.title)),
        );
    }
    let source_matches = text.to_lowercase().match_indices(needle).count();
    if source_matches == 0 {
        return (None, None);
    }
    (
        Some(NoteSearchHit {
            note: NoteSummary {
                document: summary.document_id,
                title: summary.title.clone(),
                path,
                pending_draft: false,
            },
            kind: MatchKind::Source,
            matches: source_matches,
            snippet: snippet_for(&text, needle, query),
        }),
        None,
    )
}

fn sort_note_hits(hits: &mut [NoteSearchHit]) {
    hits.sort_by(|left, right| {
        match_kind_rank(left.kind)
            .cmp(&match_kind_rank(right.kind))
            .then_with(|| normalize(&left.note.title).cmp(&normalize(&right.note.title)))
            .then_with(|| left.note.path.cmp(&right.note.path))
            .then_with(|| {
                left.note
                    .document
                    .to_hex()
                    .cmp(&right.note.document.to_hex())
            })
    });
}

/// Link targets resolved to the document identities that match them.
type ResolutionIndex =
    std::collections::BTreeMap<String, std::collections::BTreeSet<mneme_core::RecordId>>;

fn summary_resolution_index(summaries: &[mneme_doc::DocumentSummary]) -> ResolutionIndex {
    let mut index = ResolutionIndex::new();
    for summary in summaries {
        let mut keys = vec![normalize(&summary.title)];
        if let Some(path) = &summary.path {
            keys.push(normalize(path));
            if let Some((stem, _)) = path.rsplit_once('.') {
                keys.push(normalize(stem));
            }
        }
        for key in keys {
            if key.is_empty() {
                continue;
            }
            index.entry(key).or_default().insert(summary.document_id);
        }
    }
    index
}

fn resolve(index: &ResolutionIndex, target: &str) -> Resolution {
    match index.get(&normalize(target)) {
        Some(ids) if ids.len() == 1 => match ids.iter().next() {
            Some(id) => Resolution::Resolved(*id),
            None => Resolution::Unresolved,
        },
        Some(_) => Resolution::Ambiguous,
        None => Resolution::Unresolved,
    }
}

fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Normalize a link target or note title for comparison.
pub fn normalize_link_target(text: &str) -> String {
    normalize(text)
}

/// Resolve a link target against a supplied note listing by title, full path, or
/// path stem.
///
/// The listing may be the bounded sidebar inventory, so a duplicate title beyond
/// its cap is invisible here and a target beyond it looks unresolved. Use
/// [`Vault::resolve_draft_link`] to navigate unsaved draft text, because it
/// resolves against every committed note in the authorized scope.
pub fn resolve_note(
    notes: &[NoteSummary],
    target: &str,
) -> Result<mneme_core::RecordId, LinkProblem> {
    let normalized = normalize(target);
    let matches: std::collections::BTreeSet<mneme_core::RecordId> = notes
        .iter()
        .filter(|note| {
            normalize(&note.title) == normalized
                || normalize(&note.path) == normalized
                || note
                    .path
                    .rsplit_once('.')
                    .is_some_and(|(stem, _)| normalize(stem) == normalized)
        })
        .map(|note| note.document)
        .collect();
    match matches.len() {
        1 => matches.into_iter().next().ok_or(LinkProblem::Unresolved),
        0 => Err(LinkProblem::Unresolved),
        _ => Err(LinkProblem::Ambiguous),
    }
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

/// Whether one logical path is under the archive prefix.
pub fn is_archived_path(path: &str) -> bool {
    path.strip_prefix(ARCHIVE_PREFIX)
        .is_some_and(|rest| !rest.is_empty())
}

fn match_kind_rank(kind: MatchKind) -> u8 {
    match kind {
        MatchKind::Title => 0,
        MatchKind::Path => 1,
        MatchKind::Source => 2,
    }
}

fn lowercase_with_map(text: &str) -> (String, Vec<usize>) {
    let mut lower = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len());
    for (index, character) in text.chars().enumerate() {
        for lower_character in character.to_lowercase() {
            lower.push(lower_character);
            map.push(index);
        }
    }
    (lower, map)
}

fn snippet_for(text: &str, needle: &str, query: &str) -> Option<String> {
    let (lower, map) = lowercase_with_map(text);
    let byte = lower.find(needle)?;
    let lowered_char = lower.get(..byte)?.chars().count();
    let original = *map.get(lowered_char)?;
    let characters: Vec<char> = text.chars().collect();
    let context = SEARCH_SNIPPET_CHARS / 2;
    let start = original.saturating_sub(context);
    let end = (original + query.chars().count() + context).min(characters.len());
    let snippet: String = characters[start..end].iter().collect();
    let mut snippet = snippet.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        snippet = format!("… {snippet}");
    }
    if end < characters.len() {
        snippet.push_str(" …");
    }
    Some(snippet)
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

/// Derive a stable, readable file slug from a title.
pub fn slug(title: &str) -> String {
    let mut slug = String::new();
    let mut is_dash = false;
    for character in title.chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() {
            slug.push(character);
            is_dash = false;
        } else if !is_dash && !slug.is_empty() {
            slug.push('-');
            is_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "note".to_owned()
    } else {
        slug
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    fn scope() -> mneme_core::ScopeId {
        mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope")
    }

    #[test]
    fn wiki_links_skip_anchors_code_and_comments() {
        let source = "\
[[Target Note]]
[[target note|alias]]
[[Other#Heading]]
[[anchor,Anchor label]]
`[[Inline]]`
----
[[InListing]]
----
////
[[InComment]]
////
[[Same]] and [[Same]]
";
        let links = wiki_links(source);
        assert_eq!(
            links,
            vec![
                WikiLink {
                    label: "Target Note".to_owned(),
                    target: "Target Note".to_owned()
                },
                WikiLink {
                    label: "alias".to_owned(),
                    target: "target note".to_owned()
                },
                WikiLink {
                    label: "Other".to_owned(),
                    target: "Other".to_owned()
                },
                WikiLink {
                    label: "Same".to_owned(),
                    target: "Same".to_owned()
                }
            ]
        );
    }

    #[test]
    fn slugs_are_readable_and_stable() {
        assert_eq!(slug("Mneme Kickoff"), "mneme-kickoff");
        assert_eq!(slug("  A  B  "), "a-b");
        assert_eq!(slug("???"), "note");
        assert_eq!(slug("Über Café"), "über-café");
    }

    #[test]
    fn wiki_links_skip_literal_and_listing_blocks() {
        let source = "\
[[Visible]]
....
[[InLiteral]]
....
----
[[InListing]]
----
A quoted line still links [[InParagraph]]
";
        assert_eq!(
            wiki_links(source),
            vec![
                WikiLink {
                    label: "Visible".to_owned(),
                    target: "Visible".to_owned()
                },
                WikiLink {
                    label: "InParagraph".to_owned(),
                    target: "InParagraph".to_owned()
                }
            ]
        );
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
    fn link_resolution_is_not_bounded_by_the_listing_cap() {
        fn summary(index: usize, title: &str) -> mneme_doc::DocumentSummary {
            let mut bytes = [0_u8; 16];
            bytes[0] = u8::try_from(index % 256).unwrap_or(0);
            bytes[1] = u8::try_from(index / 256).unwrap_or(0);
            mneme_doc::DocumentSummary {
                document_id: mneme_core::RecordId::from_bytes(bytes),
                revision: mneme_core::RevisionId::from_bytes([1; 16]),
                scope: scope(),
                title: title.to_owned(),
                path: Some(format!("note-{index}.adoc")),
                entity: None,
            }
        }
        let mut summaries = (0..=VAULT_NOTE_LIMIT)
            .map(|index| summary(index, &format!("Note {index}")))
            .collect::<Vec<_>>();
        summaries.push(summary(10_000, "Duplicate"));
        summaries.push(summary(10_001, "Duplicate"));
        let index = summary_resolution_index(&summaries);
        assert_eq!(resolve(&index, "Duplicate"), Resolution::Ambiguous);
        assert!(matches!(
            resolve(&index, "Note 500"),
            Resolution::Resolved(_)
        ));
    }

    #[test]
    fn ensure_creates_a_missing_workspace_and_refuses_a_non_empty_directory() {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().join("vault");
        let vault = Vault::ensure(&root, "ui-test", scope()).expect("create missing");
        vault.create_note("First").expect("first note");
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

    #[test]
    fn draft_resolution_matches_title_path_and_stem() {
        let alpha = mneme_core::RecordId::from_bytes([1; 16]);
        let beta = mneme_core::RecordId::from_bytes([2; 16]);
        let notes = vec![
            NoteSummary {
                document: alpha,
                title: "Alpha Note".to_owned(),
                path: "alpha-note.adoc".to_owned(),
                pending_draft: false,
            },
            NoteSummary {
                document: beta,
                title: "Beta".to_owned(),
                path: "notes/beta.adoc".to_owned(),
                pending_draft: false,
            },
        ];
        assert_eq!(resolve_note(&notes, " alpha   note "), Ok(alpha));
        assert_eq!(resolve_note(&notes, "ALPHA-NOTE"), Ok(alpha));
        assert_eq!(resolve_note(&notes, "notes/beta"), Ok(beta));
        assert_eq!(
            resolve_note(&notes, "Missing"),
            Err(LinkProblem::Unresolved)
        );
        let duplicate = NoteSummary {
            document: mneme_core::RecordId::from_bytes([3; 16]),
            title: "Alpha Note".to_owned(),
            path: "elsewhere.adoc".to_owned(),
            pending_draft: false,
        };
        let mut ambiguous = notes;
        ambiguous.push(duplicate);
        assert_eq!(
            resolve_note(&ambiguous, "Alpha Note"),
            Err(LinkProblem::Ambiguous)
        );
    }
}
