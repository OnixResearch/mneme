//! UI-owned draft persistence below the workspace `.mneme-ui` directory.

pub use super::super::drafts::{Draft, DraftArtifact, DraftCandidate, DraftInventory};

#[derive(Debug, Default)]
struct DraftSession {
    owner: std::sync::Mutex<Option<DraftSessionOwner>>,
    // Cloned controllers share the latest durable identity, not a copy of its text.
    // Lock order is workspace generation guard, latest identity, then owner.
    latest: std::sync::Mutex<Option<super::super::drafts::DraftIdentity>>,
    next_version: std::sync::atomic::AtomicU64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DraftWriteIntent {
    Edit,
    Recover,
}

#[derive(Debug)]
struct DraftSessionOwner {
    document: mneme_core::RecordId,
    id: String,
    directory: std::path::PathBuf,
    lock_path: std::path::PathBuf,
    _lock: std::fs::File,
}

impl Drop for DraftSession {
    fn drop(&mut self) {
        let Ok(owner) = self.owner.get_mut() else {
            return;
        };
        let Some(owner) = owner.as_ref() else {
            return;
        };
        let is_empty_except_lock =
            std::fs::read_dir(&owner.directory)
                .ok()
                .is_some_and(|mut entries| {
                    entries.all(|entry| {
                        entry.is_ok_and(|entry| {
                            entry.file_name() == super::super::drafts::DRAFT_OWNER_LOCK_FILE
                        })
                    })
                });
        if !is_empty_except_lock {
            return;
        }
        if std::fs::remove_file(&owner.lock_path).is_ok()
            && std::fs::remove_dir(&owner.directory).is_ok()
            && let Some(parent) = owner.directory.parent()
        {
            #[allow(unknown_lints, ignored_result)]
            let _ = super::super::drafts::flush_directory(parent);
        }
    }
}

/// UI-owned draft persistence below the workspace's `.mneme-ui` directory.
///
/// Final and temporary artifacts are unique to one editing session and
/// version. The workspace retention participant inventories the complete
/// directory, including legacy document-only files and quarantines.
#[derive(Clone, Debug)]
pub struct DraftStore {
    workspace_root: std::path::PathBuf,
    root: std::path::PathBuf,
    session: std::sync::Arc<DraftSession>,
}

struct DraftDiscovery<'a> {
    root: &'a std::path::Path,
    document: mneme_core::RecordId,
    visited: usize,
    inventory: &'a mut DraftInventory,
}

impl DraftStore {
    /// Bind a draft store to one workspace root.
    pub fn new(workspace_root: impl AsRef<std::path::Path>) -> Self {
        let workspace_root = workspace_root
            .as_ref()
            .canonicalize()
            .unwrap_or_else(|_| workspace_root.as_ref().to_path_buf());
        DraftStore {
            root: workspace_root.join(".mneme-ui").join("drafts"),
            workspace_root,
            session: std::sync::Arc::new(DraftSession::default()),
        }
    }

    /// The retained directory, relative to the workspace root.
    pub const INVENTORY_LOCATOR: &'static str = ".mneme-ui/drafts";

    /// The concrete root registered with the retention participant.
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }

    fn legacy_path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(format!("{}.json", document.to_hex()))
    }

    fn legacy_temporary_path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(format!("{}.json.tmp", document.to_hex()))
    }

    fn legacy_quarantined_path(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root
            .join(format!("{}.json.corrupt", document.to_hex()))
    }

    fn document_directory(&self, document: mneme_core::RecordId) -> std::path::PathBuf {
        self.root.join(document.to_hex())
    }

    fn session_directory(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
    ) -> std::path::PathBuf {
        self.document_directory(document).join(session_id)
    }

    fn session_artifact_path(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
        version: u64,
        artifact: DraftArtifact,
    ) -> std::path::PathBuf {
        let extension = match artifact {
            DraftArtifact::Final => "json",
            DraftArtifact::Temporary => "tmp",
            DraftArtifact::Quarantined => "corrupt",
        };
        self.session_directory(document, session_id)
            .join(format!("{version:020}.{extension}"))
    }

    /// Persist one new version owned by this editing session.
    ///
    /// The shared workspace lock is acquired and the eligibility generation is
    /// checked before creating any artifact. A unique temporary path is
    /// flushed before rename; a reader never removes it.
    pub fn save(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        draft: &Draft,
    ) -> Result<DraftCandidate, super::super::UiError> {
        self.persist(workspace, pinned_generation, draft, DraftWriteIntent::Edit)
    }

    pub(crate) fn persist(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        draft: &Draft,
        intent: DraftWriteIntent,
    ) -> Result<DraftCandidate, super::super::UiError> {
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut latest = self.session.latest.lock().map_err(|_| {
            super::super::UiError::State("draft version lock is poisoned".to_owned())
        })?;
        if intent == DraftWriteIntent::Recover && latest.is_some() {
            return Err(super::super::UiError::Conflict(
                "newer draft text exists; recovery was not applied".to_owned(),
            ));
        }
        let session_id = self.ensure_session(draft.document)?;
        let version = self.next_version()?;
        let directory = self
            .safe_directory(&self.session_directory(draft.document, &session_id), true)?
            .ok_or_else(|| {
                super::super::UiError::State("draft session directory is unavailable".to_owned())
            })?;
        if self.session_entry_count(&directory)? >= super::super::drafts::MAX_DRAFT_SESSION_ENTRIES
        {
            return Err(super::super::UiError::State(
                "draft session contains too many interrupted versions".to_owned(),
            ));
        }
        let stored = super::super::drafts::StoredDraft {
            schema_version: Some(super::super::drafts::DRAFT_SCHEMA_VERSION),
            session_id: Some(session_id.clone()),
            version: Some(version),
            document: draft.document.to_hex(),
            path: draft.path.clone(),
            title: draft.title.clone(),
            base_revision: draft.base_revision.to_hex(),
            source: draft.source.clone(),
            idempotency_key: draft.idempotency_key.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&stored)?;
        if bytes.len() > super::super::drafts::MAX_DRAFT_FILE_BYTES {
            return Err(super::super::UiError::State(
                "draft artifact exceeds its size bound".to_owned(),
            ));
        }
        let temp = directory.join(format!("{version:020}.tmp"));
        let path = directory.join(format!("{version:020}.json"));
        write_flushed(&temp, &bytes)?;
        if let Err(error) = std::fs::rename(&temp, &path) {
            // This exact temporary file belongs to this failed save; no reader
            // or other session may remove it.
            #[allow(unknown_lints, ignored_result)]
            let _ = std::fs::remove_file(&temp);
            return Err(super::super::io_error(error));
        }
        super::super::drafts::flush_directory(&directory)?;
        let candidate = DraftCandidate {
            draft: draft.clone(),
            session_id: Some(session_id),
            version,
            artifact: DraftArtifact::Final,
            identity: super::super::drafts::DraftIdentity {
                path,
                digest: mneme_core::ContentDigest::of_source_bytes(&bytes),
            },
        };
        if let Some(previous) = latest.as_ref() {
            self.remove_identity(previous)?;
        }
        *latest = Some(candidate.identity.clone());
        Ok(candidate)
    }

    /// Discover every readable version without mutating or unlinking artifacts.
    pub fn discover(&self, document: mneme_core::RecordId) -> DraftInventory {
        let mut inventory = DraftInventory::default();
        let Some(root) = self.inventory_root(&mut inventory) else {
            return inventory;
        };
        self.discover_legacy_artifacts(&root, document, &mut inventory);
        let directory = self.document_directory(document);
        let Some(directory) = self.inventory_directory(&root, &directory, &mut inventory) else {
            return inventory;
        };
        let mut discovery = DraftDiscovery {
            root: &root,
            document,
            visited: 0,
            inventory: &mut inventory,
        };
        self.discover_sessions(&directory, &mut discovery);
        inventory.candidates.sort_by(|left, right| {
            left.session_id
                .cmp(&right.session_id)
                .then(left.version.cmp(&right.version))
                .then(left.artifact.cmp(&right.artifact))
        });
        inventory
    }

    fn discover_legacy_artifacts(
        &self,
        root: &std::path::Path,
        document: mneme_core::RecordId,
        inventory: &mut DraftInventory,
    ) {
        for artifact in [
            DraftArtifact::Final,
            DraftArtifact::Temporary,
            DraftArtifact::Quarantined,
        ] {
            let path = match artifact {
                DraftArtifact::Final => self.legacy_path(document),
                DraftArtifact::Temporary => self.legacy_temporary_path(document),
                DraftArtifact::Quarantined => self.legacy_quarantined_path(document),
            };
            self.discover_file(
                root,
                super::super::drafts::DraftLocation {
                    document,
                    session_id: None,
                    version: 0,
                    artifact,
                    path: &path,
                },
                inventory,
            );
        }
    }

    fn discover_sessions(&self, directory: &std::path::Path, discovery: &mut DraftDiscovery<'_>) {
        let entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "draft session inventory could not read {}: {error}",
                    directory.display(),
                ));
                return;
            }
        };
        for entry in entries {
            discovery.visited += 1;
            if discovery.visited > super::super::drafts::MAX_DRAFT_INVENTORY_ENTRIES {
                discovery.inventory.complete = false;
                discovery
                    .inventory
                    .diagnostics
                    .push("draft session inventory exceeds its entry bound".to_owned());
                break;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    discovery.inventory.complete = false;
                    discovery
                        .inventory
                        .diagnostics
                        .push(format!("draft session entry is inaccessible: {error}"));
                    continue;
                }
            };
            let session_id = entry.file_name().to_string_lossy().into_owned();
            if !super::super::drafts::is_session_id(&session_id) {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "unknown draft session entry {}",
                    entry.path().display()
                ));
                continue;
            }
            let session_directory = entry.path();
            let Some(session_directory) =
                self.inventory_directory(discovery.root, &session_directory, discovery.inventory)
            else {
                continue;
            };
            self.discover_session_artifacts(&session_directory, &session_id, discovery);
        }
    }

    fn discover_session_artifacts(
        &self,
        directory: &std::path::Path,
        session_id: &str,
        discovery: &mut DraftDiscovery<'_>,
    ) {
        let session_entries = match std::fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) => {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "draft session {} is inaccessible: {error}",
                    directory.display()
                ));
                return;
            }
        };
        for session_entry in session_entries {
            discovery.visited += 1;
            if discovery.visited > super::super::drafts::MAX_DRAFT_INVENTORY_ENTRIES {
                discovery.inventory.complete = false;
                discovery
                    .inventory
                    .diagnostics
                    .push("draft inventory exceeds its entry bound".to_owned());
                break;
            }
            let session_entry = match session_entry {
                Ok(entry) => entry,
                Err(error) => {
                    discovery.inventory.complete = false;
                    discovery
                        .inventory
                        .diagnostics
                        .push(format!("draft artifact is inaccessible: {error}"));
                    continue;
                }
            };
            let name = session_entry.file_name().to_string_lossy().into_owned();
            if name == super::super::drafts::DRAFT_OWNER_LOCK_FILE {
                match std::fs::symlink_metadata(session_entry.path()) {
                    Ok(metadata)
                        if metadata.is_file()
                            && !metadata.file_type().is_symlink()
                            && metadata.len() == 0 => {}
                    _ => {
                        discovery.inventory.complete = false;
                        discovery.inventory.diagnostics.push(format!(
                            "draft session owner lock is inaccessible or malformed: {}",
                            session_entry.path().display()
                        ));
                    }
                }
                continue;
            }
            let Some((version, artifact)) = super::super::drafts::parse_session_artifact(&name)
            else {
                discovery.inventory.complete = false;
                discovery.inventory.diagnostics.push(format!(
                    "unknown draft artifact {}",
                    session_entry.path().display()
                ));
                continue;
            };
            self.discover_file(
                discovery.root,
                super::super::drafts::DraftLocation {
                    document: discovery.document,
                    session_id: Some(session_id),
                    version,
                    artifact,
                    path: &session_entry.path(),
                },
                discovery.inventory,
            );
        }
    }

    /// Load one unambiguous draft. Multiple sessions require explicit recovery.
    pub fn load(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<Option<Draft>, super::super::UiError> {
        self.load_reporting(document)
            .map(|(draft, _diagnostic)| draft)
    }

    /// Inspect draft artifacts without mutating or unlinking any candidate.
    pub fn load_reporting(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<(Option<Draft>, Option<String>), super::super::UiError> {
        let inventory = self.discover(document);
        let diagnostic = inventory.diagnostics.first().cloned();
        if !inventory.complete {
            return Ok((
                None,
                diagnostic.or_else(|| {
                    Some("draft inventory is incomplete; no draft was recovered".to_owned())
                }),
            ));
        }
        if inventory.candidates.len() == 1 {
            return Ok((
                inventory
                    .candidates
                    .first()
                    .map(|candidate| candidate.draft.clone()),
                diagnostic,
            ));
        }
        if inventory.candidates.len() > 1 {
            return Ok((
                None,
                Some("multiple independent drafts are available for explicit recovery".to_owned()),
            ));
        }
        Ok((None, diagnostic))
    }

    /// Re-read and authenticate a candidate before making a recovery copy.
    pub fn read_candidate(
        &self,
        candidate: &DraftCandidate,
    ) -> Result<Draft, super::super::UiError> {
        let bytes = self.read_candidate_bytes(candidate)?;
        if mneme_core::ContentDigest::of_source_bytes(&bytes) != candidate.identity.digest {
            return Err(super::super::UiError::Conflict(
                "draft changed after it was discovered; recover the current version".to_owned(),
            ));
        }
        super::super::drafts::decode_stored_draft(
            &bytes,
            candidate.draft.document,
            candidate.session_id.as_deref(),
            candidate.version,
        )
        .map_err(super::super::UiError::State)
    }

    /// Remove only the exact bytes and version represented by `candidate`.
    pub fn remove(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        candidate: &DraftCandidate,
    ) -> Result<bool, super::super::UiError> {
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut latest = self.session.latest.lock().map_err(|_| {
            super::super::UiError::State("draft version lock is poisoned".to_owned())
        })?;
        let is_removed = self.remove_identity(&candidate.identity)?;
        if latest.as_ref() == Some(&candidate.identity) && is_removed {
            *latest = None;
        }
        Ok(is_removed)
    }

    fn remove_identity(
        &self,
        identity: &super::super::drafts::DraftIdentity,
    ) -> Result<bool, super::super::UiError> {
        let Some(root) = self.safe_directory(&self.root, false)? else {
            return Ok(false);
        };
        let Some(bytes) = self.read_optional_bytes(&root, &identity.path)? else {
            return Ok(false);
        };
        if mneme_core::ContentDigest::of_source_bytes(&bytes) != identity.digest {
            return Ok(false);
        }
        let metadata = std::fs::symlink_metadata(&identity.path).map_err(super::super::io_error)?;
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Ok(false);
        }
        std::fs::remove_file(&identity.path).map_err(super::super::io_error)?;
        if let Some(parent) = identity.path.parent() {
            super::super::drafts::flush_directory(parent)?;
        }
        Ok(true)
    }

    pub(crate) fn recover_for_open(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        document: mneme_core::RecordId,
    ) -> Result<RecoveredDrafts, super::super::UiError> {
        let mut diagnostics = self.prepare_legacy(workspace, generation, document)?;
        let inventory = {
            let _guard = workspace.eligibility_guard(generation)?;
            self.discover(document)
        };
        diagnostics.extend(inventory.diagnostics.clone());
        let (draft, identity) = if inventory.complete
            && inventory.candidates.len() == 1
            && inventory.candidates[0].artifact == DraftArtifact::Final
        {
            let candidate = &inventory.candidates[0];
            let draft = candidate.draft.clone();
            let identity = if self.adopt_candidate(workspace, generation, candidate)? {
                candidate.clone()
            } else {
                self.save(workspace, generation, &draft)?
            };
            (Some(draft), Some(identity))
        } else {
            (None, None)
        };
        if inventory.candidates.len() > 1 {
            diagnostics
                .push("multiple independent drafts are available for explicit recovery".to_owned());
        } else if inventory.candidates.len() == 1
            && inventory.candidates[0].artifact != DraftArtifact::Final
        {
            diagnostics.push(
                "an interrupted or quarantined draft is available for explicit recovery".to_owned(),
            );
        }
        if !inventory.complete {
            diagnostics.push("draft inventory is incomplete; no draft was recovered".to_owned());
        }
        Ok(RecoveredDrafts {
            draft,
            identity,
            inventory_complete: inventory.complete,
            candidate_count: inventory.candidates.len(),
            diagnostics,
        })
    }

    /// Migrate legacy final files byte-for-byte and quarantine malformed finals.
    /// The caller's generation guard is held before any rename occurs.
    fn prepare_legacy(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        document: mneme_core::RecordId,
    ) -> Result<Vec<String>, super::super::UiError> {
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut diagnostics = Vec::new();
        let root = match self.safe_directory(&self.root, false) {
            Ok(Some(root)) => root,
            Ok(None) => return Ok(diagnostics),
            Err(error) => {
                diagnostics.push(format!("legacy draft inventory is unavailable: {error}"));
                return Ok(diagnostics);
            }
        };
        let legacy = self.legacy_path(document);
        let legacy_bytes = match self.read_optional_bytes(&root, &legacy) {
            Ok(bytes) => bytes,
            Err(error) => {
                diagnostics.push(format!("legacy draft could not be inspected: {error}"));
                return Ok(diagnostics);
            }
        };
        if let Some(bytes) = legacy_bytes {
            if super::super::drafts::decode_stored_draft(&bytes, document, None, 0).is_ok() {
                let session_id = self.ensure_session(document)?;
                let version = self.next_version()?;
                let directory = self
                    .safe_directory(&self.session_directory(document, &session_id), true)?
                    .ok_or_else(|| {
                        super::super::UiError::State(
                            "draft session directory is unavailable".to_owned(),
                        )
                    })?;
                let destination = self.session_artifact_path(
                    document,
                    &session_id,
                    version,
                    DraftArtifact::Final,
                );
                match std::fs::rename(&legacy, &destination) {
                    Ok(()) => {
                        super::super::drafts::flush_directory(&directory)?;
                        super::super::drafts::flush_directory(&root)?;
                    }
                    Err(error) => diagnostics
                        .push(format!("legacy draft migration was not completed: {error}")),
                }
            } else if let Some(diagnostic) =
                self.quarantine_legacy_final(&root, &legacy, document)?
            {
                diagnostics.push(diagnostic);
            }
        }
        diagnostics.extend(self.quarantine_corrupt_session_finals(document, &root));
        Ok(diagnostics)
    }

    fn quarantine_legacy_final(
        &self,
        root: &std::path::Path,
        legacy: &std::path::Path,
        document: mneme_core::RecordId,
    ) -> Result<Option<String>, super::super::UiError> {
        let quarantined = self.legacy_quarantined_path(document);
        let diagnostic = match std::fs::symlink_metadata(&quarantined) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = std::fs::rename(legacy, &quarantined) {
                    format!("malformed legacy draft could not be quarantined: {error}")
                } else {
                    super::super::drafts::flush_directory(root)?;
                    "a saved draft was unreadable and has been quarantined; the committed source is unchanged"
                        .to_owned()
                }
            }
            Ok(_) => {
                "malformed legacy draft remains because its quarantine path is occupied".to_owned()
            }
            Err(error) => {
                format!("malformed legacy draft quarantine path is inaccessible: {error}")
            }
        };
        Ok(Some(diagnostic))
    }

    fn quarantine_corrupt_session_finals(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
    ) -> Vec<String> {
        let mut diagnostics = Vec::with_capacity(super::super::drafts::MAX_DRAFT_SESSION_ENTRIES);
        let Some(document_directory) = self.inventory_directory(
            root,
            &self.document_directory(document),
            &mut DraftInventory::default(),
        ) else {
            return diagnostics;
        };
        let sessions = match std::fs::read_dir(&document_directory) {
            Ok(sessions) => sessions,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return diagnostics,
            Err(error) => {
                diagnostics.push(format!("draft sessions could not be inspected: {error}"));
                return diagnostics;
            }
        };
        for session in sessions {
            let session = match session {
                Ok(session) => session,
                Err(error) => {
                    diagnostics.push(format!("draft session entry is inaccessible: {error}"));
                    continue;
                }
            };
            let session_id = session.file_name().to_string_lossy().into_owned();
            if !super::super::drafts::is_session_id(&session_id) {
                continue;
            }
            let Some(session_directory) =
                self.inventory_directory(root, &session.path(), &mut DraftInventory::default())
            else {
                continue;
            };
            self.quarantine_session_finals(
                document,
                root,
                &session_directory,
                &session_id,
                &mut diagnostics,
            );
        }
        diagnostics
    }

    fn quarantine_session_finals(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
        session_directory: &std::path::Path,
        session_id: &str,
        diagnostics: &mut Vec<String>,
    ) {
        diagnostics.reserve(super::super::drafts::MAX_DRAFT_SESSION_ENTRIES);
        let files = match std::fs::read_dir(session_directory) {
            Ok(files) => files,
            Err(error) => {
                diagnostics.push(format!("draft session is inaccessible: {error}"));
                return;
            }
        };
        for file in files {
            let file = match file {
                Ok(file) => file,
                Err(error) => {
                    diagnostics.push(format!("draft artifact is inaccessible: {error}"));
                    continue;
                }
            };
            let name = file.file_name().to_string_lossy().into_owned();
            let Some((version, DraftArtifact::Final)) =
                super::super::drafts::parse_session_artifact(&name)
            else {
                continue;
            };
            let path = file.path();
            self.quarantine_session_final(
                root,
                session_directory,
                super::super::drafts::DraftLocation {
                    document,
                    session_id: Some(session_id),
                    version,
                    artifact: DraftArtifact::Final,
                    path: &path,
                },
                diagnostics,
            );
        }
    }

    fn quarantine_session_final(
        &self,
        root: &std::path::Path,
        session_directory: &std::path::Path,
        location: super::super::drafts::DraftLocation<'_>,
        diagnostics: &mut Vec<String>,
    ) {
        let bytes = match self.read_optional_bytes(root, location.path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return,
            Err(error) => {
                diagnostics.push(format!("draft final could not be inspected: {error}"));
                return;
            }
        };
        if super::super::drafts::decode_stored_draft(
            &bytes,
            location.document,
            location.session_id,
            location.version,
        )
        .is_ok()
        {
            return;
        }
        let Some(session_id) = location.session_id else {
            return;
        };
        let quarantine = self.session_artifact_path(
            location.document,
            session_id,
            location.version,
            DraftArtifact::Quarantined,
        );
        match std::fs::symlink_metadata(&quarantine) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if let Err(error) = std::fs::rename(location.path, &quarantine) {
                    diagnostics.push(format!(
                        "malformed session draft could not be quarantined: {error}"
                    ));
                } else {
                    if let Err(error) = super::super::drafts::flush_directory(session_directory) {
                        diagnostics.push(format!(
                            "session quarantine directory flush failed: {error}"
                        ));
                    }
                    diagnostics.push(
                        "a saved session draft was unreadable and has been quarantined".to_owned(),
                    );
                }
            }
            Ok(_) => diagnostics.push(
                "malformed session draft remains because its quarantine path is occupied"
                    .to_owned(),
            ),
            Err(error) => {
                diagnostics.push(format!("session quarantine path is inaccessible: {error}"))
            }
        }
    }

    fn inventory_root(&self, inventory: &mut DraftInventory) -> Option<std::path::PathBuf> {
        match self.safe_directory(&self.root, false) {
            Ok(root) => root,
            Err(error) => {
                inventory.complete = false;
                inventory
                    .diagnostics
                    .push(format!("draft inventory is unavailable: {error}"));
                None
            }
        }
    }

    fn inventory_directory(
        &self,
        root: &std::path::Path,
        path: &std::path::Path,
        inventory: &mut DraftInventory,
    ) -> Option<std::path::PathBuf> {
        if !path.starts_with(&self.root) {
            inventory.complete = false;
            inventory
                .diagnostics
                .push("draft path escapes its registered participant".to_owned());
            return None;
        }
        match self.safe_directory(path, false) {
            Ok(directory) => directory,
            Err(error) => {
                inventory.complete = false;
                inventory.diagnostics.push(format!(
                    "draft inventory cannot inspect {}: {error}",
                    path.display()
                ));
                None
            }
        }
        .filter(|directory| directory.starts_with(root))
    }

    fn discover_file(
        &self,
        root: &std::path::Path,
        location: super::super::drafts::DraftLocation<'_>,
        inventory: &mut DraftInventory,
    ) {
        let super::super::drafts::DraftLocation {
            document,
            session_id,
            version,
            artifact,
            path,
        } = location;
        if !path.starts_with(root) {
            inventory.complete = false;
            inventory
                .diagnostics
                .push("draft artifact escapes its registered participant".to_owned());
            return;
        }
        let bytes = match self.read_optional_bytes(root, path) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => return,
            Err(error) => {
                inventory.complete = false;
                inventory.diagnostics.push(format!(
                    "draft artifact {} is inaccessible: {error}",
                    path.display()
                ));
                return;
            }
        };
        match super::super::drafts::decode_stored_draft(&bytes, document, session_id, version) {
            Ok(draft) => inventory.candidates.push(DraftCandidate {
                draft,
                session_id: session_id.map(str::to_owned),
                version,
                artifact,
                identity: super::super::drafts::DraftIdentity {
                    path: path.to_path_buf(),
                    digest: mneme_core::ContentDigest::of_source_bytes(&bytes),
                },
            }),
            Err(error) => inventory.diagnostics.push(format!(
                "draft artifact {} is not recoverable: {error}",
                path.display()
            )),
        }
    }

    fn read_candidate_bytes(
        &self,
        candidate: &DraftCandidate,
    ) -> Result<Vec<u8>, super::super::UiError> {
        let root = self
            .safe_directory(&self.root, false)?
            .ok_or_else(|| super::super::UiError::Io("draft directory is absent".to_owned()))?;
        if !candidate.identity.path.starts_with(&root) {
            return Err(super::super::UiError::State(
                "draft candidate escapes its registered participant".to_owned(),
            ));
        }
        self.read_optional_bytes(&root, &candidate.identity.path)?
            .ok_or_else(|| super::super::UiError::Io("draft candidate is absent".to_owned()))
    }

    fn read_optional_bytes(
        &self,
        root: &std::path::Path,
        path: &std::path::Path,
    ) -> Result<Option<Vec<u8>>, super::super::UiError> {
        let metadata = match std::fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(super::super::io_error(error)),
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(super::super::UiError::State(
                "draft artifact is not a regular file".to_owned(),
            ));
        }
        let canonical = path.canonicalize().map_err(super::super::io_error)?;
        if !canonical.starts_with(root) {
            return Err(super::super::UiError::State(
                "draft artifact escapes its participant".to_owned(),
            ));
        }
        use std::io::Read as _;
        let file = std::fs::File::open(path).map_err(super::super::io_error)?;
        let mut bytes = Vec::new();
        file.take((super::super::drafts::MAX_DRAFT_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)
            .map_err(super::super::io_error)?;
        if bytes.len() > super::super::drafts::MAX_DRAFT_FILE_BYTES {
            return Err(super::super::UiError::State(
                "draft artifact exceeds its size bound".to_owned(),
            ));
        }
        Ok(Some(bytes))
    }

    pub(crate) fn safe_directory(
        &self,
        path: &std::path::Path,
        create: bool,
    ) -> Result<Option<std::path::PathBuf>, super::super::UiError> {
        let workspace = self
            .workspace_root
            .canonicalize()
            .map_err(super::super::io_error)?;
        let relative = path.strip_prefix(&self.workspace_root).map_err(|_| {
            super::super::UiError::State("draft path escapes the workspace".to_owned())
        })?;
        let mut current = workspace.clone();
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return Err(super::super::UiError::State(
                    "draft path is not canonical".to_owned(),
                ));
            };
            current.push(name);
            match std::fs::symlink_metadata(&current) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(super::super::UiError::State(
                            "draft directory path is unsafe".to_owned(),
                        ));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                    match std::fs::create_dir(&current) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                        Err(error) => return Err(super::super::io_error(error)),
                    }
                    let metadata =
                        std::fs::symlink_metadata(&current).map_err(super::super::io_error)?;
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(super::super::UiError::State(
                            "draft directory path is unsafe".to_owned(),
                        ));
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(super::super::io_error(error)),
            }
        }
        let canonical = current.canonicalize().map_err(super::super::io_error)?;
        if !canonical.starts_with(&workspace) {
            return Err(super::super::UiError::State(
                "draft directory escapes the workspace".to_owned(),
            ));
        }
        Ok(Some(canonical))
    }

    fn ensure_session(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<String, super::super::UiError> {
        let mut owner = self.session.owner.lock().map_err(|_| {
            super::super::UiError::State("draft session lock is poisoned".to_owned())
        })?;
        if let Some(owner) = owner.as_ref() {
            if owner.document != document {
                return Err(super::super::UiError::State(
                    "draft store session belongs to another document".to_owned(),
                ));
            }
            self.safe_directory(&owner.directory, true)?;
            return Ok(owner.id.clone());
        }
        self.safe_directory(&self.document_directory(document), true)?
            .ok_or_else(|| {
                super::super::UiError::State("draft document directory is unavailable".to_owned())
            })?;
        for _ in 0..16 {
            let session_id = mneme_store::payload::random_hex(16)
                .map_err(|error| super::super::UiError::Io(error.to_string()))?;
            let directory = self.session_directory(document, &session_id);
            match std::fs::create_dir(&directory) {
                Ok(()) => {
                    let directory = self.safe_directory(&directory, false)?.ok_or_else(|| {
                        super::super::UiError::State(
                            "draft session directory is unavailable".to_owned(),
                        )
                    })?;
                    let lock_path = directory.join(super::super::drafts::DRAFT_OWNER_LOCK_FILE);
                    let lock = std::fs::OpenOptions::new()
                        .read(true)
                        .write(true)
                        .create_new(true)
                        .open(&lock_path)
                        .map_err(super::super::io_error)?;
                    lock.lock().map_err(super::super::io_error)?;
                    super::super::drafts::flush_directory(&directory)?;
                    super::super::drafts::flush_directory(directory.parent().ok_or_else(
                        || {
                            super::super::UiError::State(
                                "draft document directory has no parent".to_owned(),
                            )
                        },
                    )?)?;
                    *owner = Some(DraftSessionOwner {
                        document,
                        id: session_id.clone(),
                        directory,
                        lock_path,
                        _lock: lock,
                    });
                    return Ok(session_id);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(super::super::io_error(error)),
            }
        }
        Err(super::super::UiError::State(
            "could not allocate a unique draft session".to_owned(),
        ))
    }

    fn next_version(&self) -> Result<u64, super::super::UiError> {
        self.session
            .next_version
            .try_update(
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
                |version| version.checked_add(1),
            )
            .map(|version| version + 1)
            .map_err(|_| {
                super::super::UiError::State("draft version space is exhausted".to_owned())
            })
    }

    pub(crate) fn adopt_candidate(
        &self,
        workspace: &mneme_store::Workspace,
        pinned_generation: u64,
        candidate: &DraftCandidate,
    ) -> Result<bool, super::super::UiError> {
        let Some(session_id) = candidate.session_id.as_deref() else {
            return Ok(false);
        };
        if !super::super::drafts::is_session_id(session_id) {
            return Err(super::super::UiError::State(
                "draft session identity is malformed".to_owned(),
            ));
        }
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut current = self.session.latest.lock().map_err(|_| {
            super::super::UiError::State("draft version lock is poisoned".to_owned())
        })?;
        let mut owner = self.session.owner.lock().map_err(|_| {
            super::super::UiError::State("draft session lock is poisoned".to_owned())
        })?;
        if let Some(owner) = owner.as_ref() {
            if owner.document != candidate.draft.document || owner.id != session_id {
                return Ok(false);
            }
            if current
                .as_ref()
                .is_some_and(|identity| identity != &candidate.identity)
            {
                return Err(super::super::UiError::Conflict(
                    "newer draft text exists; recovery was not applied".to_owned(),
                ));
            }
            *current = Some(candidate.identity.clone());
            return Ok(true);
        }
        let directory = self
            .safe_directory(
                &self.session_directory(candidate.draft.document, session_id),
                false,
            )?
            .ok_or_else(|| {
                super::super::UiError::Io("draft session directory is absent".to_owned())
            })?;
        let lock_path = directory.join(super::super::drafts::DRAFT_OWNER_LOCK_FILE);
        let lock = open_owner_lock(&lock_path)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => return Ok(false),
            Err(std::fs::TryLockError::Error(error)) => return Err(super::super::io_error(error)),
        }
        super::super::drafts::flush_directory(&directory)?;
        let mut latest = candidate.version;
        for entry in std::fs::read_dir(&directory).map_err(super::super::io_error)? {
            let entry = entry.map_err(super::super::io_error)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some((version, _)) = super::super::drafts::parse_session_artifact(&name) {
                latest = latest.max(version);
            }
        }
        self.session
            .next_version
            .store(latest, std::sync::atomic::Ordering::Relaxed);
        *owner = Some(DraftSessionOwner {
            document: candidate.draft.document,
            id: session_id.to_owned(),
            directory,
            lock_path,
            _lock: lock,
        });
        *current = Some(candidate.identity.clone());
        Ok(true)
    }

    fn session_entry_count(
        &self,
        directory: &std::path::Path,
    ) -> Result<usize, super::super::UiError> {
        let mut count = 0_usize;
        for entry in std::fs::read_dir(directory).map_err(super::super::io_error)? {
            let _entry = entry.map_err(super::super::io_error)?;
            count += 1;
            if count >= super::super::drafts::MAX_DRAFT_SESSION_ENTRIES {
                break;
            }
        }
        Ok(count)
    }

    pub(crate) fn owns(&self, candidate: &DraftCandidate) -> bool {
        let Ok(owner) = self.session.owner.lock() else {
            return false;
        };
        owner.as_ref().is_some_and(|owner| {
            candidate.draft.document == owner.document
                && candidate.session_id.as_deref() == Some(owner.id.as_str())
        })
    }
}

pub(crate) fn open_owner_lock(
    path: &std::path::Path,
) -> Result<std::fs::File, super::super::UiError> {
    let parent = path.parent().ok_or_else(|| {
        super::super::UiError::State("draft session lock has no parent".to_owned())
    })?;
    for _ in 0..2 {
        match std::fs::symlink_metadata(path) {
            Ok(metadata)
                if metadata.file_type().is_symlink()
                    || !metadata.is_file()
                    || metadata.len() != 0 =>
            {
                return Err(super::super::UiError::State(
                    "draft session lock is unsafe".to_owned(),
                ));
            }
            Ok(_) => {
                let file = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(path)
                    .map_err(super::super::io_error)?;
                let metadata = file.metadata().map_err(super::super::io_error)?;
                let canonical_parent = parent.canonicalize().map_err(super::super::io_error)?;
                let canonical_path = path.canonicalize().map_err(super::super::io_error)?;
                if !metadata.is_file()
                    || metadata.len() != 0
                    || canonical_path.parent() != Some(canonical_parent.as_path())
                {
                    return Err(super::super::UiError::State(
                        "draft session lock escapes its directory".to_owned(),
                    ));
                }
                return Ok(file);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .create_new(true)
                    .open(path)
                {
                    Ok(file) => return Ok(file),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => return Err(super::super::io_error(error)),
                }
            }
            Err(error) => return Err(super::super::io_error(error)),
        }
    }
    Err(super::super::UiError::State(
        "draft session lock changed during inspection".to_owned(),
    ))
}

fn write_flushed(path: &std::path::Path, bytes: &[u8]) -> Result<(), super::super::UiError> {
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(super::super::io_error)?;
    file.write_all(bytes).map_err(super::super::io_error)?;
    file.sync_all().map_err(super::super::io_error)
}

/// The registered name of the UI draft store.
pub const DRAFT_PARTICIPANT_NAME: &str = "mneme-desktop-drafts";
/// The registered name of the session/version draft inventory.
pub const DRAFT_SESSION_PARTICIPANT_NAME: &str = "mneme-desktop-draft-sessions";

/// Draft state recovered before constructing its document controller.
pub(crate) struct RecoveredDrafts {
    pub(crate) draft: Option<Draft>,
    pub(crate) identity: Option<DraftCandidate>,
    pub(crate) inventory_complete: bool,
    pub(crate) candidate_count: usize,
    pub(crate) diagnostics: Vec<String>,
}

impl RecoveredDrafts {
    pub(crate) fn status(&self) -> &'static str {
        if self.identity.is_some() {
            "draft"
        } else if !self.inventory_complete {
            "draft inventory incomplete"
        } else if self.candidate_count > 1 {
            "multiple drafts available"
        } else if !self.diagnostics.is_empty() {
            "draft recovery required"
        } else {
            "ready"
        }
    }
}
