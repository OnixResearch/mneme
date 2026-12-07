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
        if !session_is_empty_except_lock(&owner.directory) {
            return;
        }
        if let Some(parent) = remove_empty_session(owner) {
            // Drop only reclaims empty directories; a failed sync cannot lose a draft.
            let _ = super::super::drafts::flush_directory(parent);
        }
    }
}

fn session_is_empty_except_lock(directory: &std::path::Path) -> bool {
    std::fs::read_dir(directory)
        .ok()
        .is_some_and(|mut entries| {
            entries.all(|entry| {
                entry.is_ok_and(|entry| {
                    entry.file_name() == super::super::drafts::DRAFT_OWNER_LOCK_FILE
                })
            })
        })
}

fn remove_empty_session(owner: &DraftSessionOwner) -> Option<&std::path::Path> {
    if std::fs::remove_file(&owner.lock_path).is_ok()
        && std::fs::remove_dir(&owner.directory).is_ok()
    {
        owner.directory.parent()
    } else {
        None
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
        let mut latest = self.lock_latest()?;
        if intent == DraftWriteIntent::Recover && latest.is_some() {
            return Err(recovery_conflict());
        }
        let session_id = self.ensure_session(draft.document)?;
        let version = self.next_version()?;
        let directory = self.writable_session_directory(draft.document, &session_id)?;
        self.check_session_capacity(&directory)?;
        let candidate = self.write_candidate(draft, session_id, version, &directory)?;
        self.publish_latest(&mut latest, &candidate)?;
        Ok(candidate)
    }

    fn lock_latest(
        &self,
    ) -> Result<
        std::sync::MutexGuard<'_, Option<super::super::drafts::DraftIdentity>>,
        super::super::UiError,
    > {
        self.session
            .latest
            .lock()
            .map_err(|_| draft_version_lock_poisoned())
    }

    fn writable_session_directory(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
    ) -> Result<std::path::PathBuf, super::super::UiError> {
        self.safe_directory(&self.session_directory(document, session_id), true)?
            .ok_or_else(draft_session_directory_unavailable)
    }

    fn check_session_capacity(
        &self,
        directory: &std::path::Path,
    ) -> Result<(), super::super::UiError> {
        if self.session_entry_count(directory)? >= super::super::drafts::MAX_DRAFT_SESSION_ENTRIES {
            return Err(super::super::UiError::State(
                "draft session contains too many interrupted versions".to_owned(),
            ));
        }
        Ok(())
    }

    fn write_candidate(
        &self,
        draft: &Draft,
        session_id: String,
        version: u64,
        directory: &std::path::Path,
    ) -> Result<DraftCandidate, super::super::UiError> {
        let stored = stored_draft(draft, &session_id, version);
        let bytes = serde_json::to_vec_pretty(&stored)?;
        ensure_draft_size(&bytes)?;
        let path = publish_bytes(directory, version, &bytes)?;
        Ok(DraftCandidate {
            draft: draft.clone(),
            session_id: Some(session_id),
            version,
            artifact: DraftArtifact::Final,
            identity: draft_identity(path, &bytes),
        })
    }

    fn publish_latest(
        &self,
        latest: &mut Option<super::super::drafts::DraftIdentity>,
        candidate: &DraftCandidate,
    ) -> Result<(), super::super::UiError> {
        if let Some(previous) = latest.as_ref() {
            self.remove_identity(previous)?;
        }
        *latest = Some(candidate.identity.clone());
        Ok(())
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
        let Some(entries) = session_entries(directory, discovery.inventory) else {
            return;
        };
        for entry in entries {
            if !discovery.visit("draft session inventory exceeds its entry bound") {
                break;
            }
            self.discover_session_entry(entry, discovery);
        }
    }

    fn discover_session_entry(
        &self,
        entry: std::io::Result<std::fs::DirEntry>,
        discovery: &mut DraftDiscovery<'_>,
    ) {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                discovery.inventory.complete = false;
                discovery
                    .inventory
                    .diagnostics
                    .push(format!("draft session entry is inaccessible: {error}"));
                return;
            }
        };
        self.discover_session(entry, discovery);
    }

    fn discover_session(&self, entry: std::fs::DirEntry, discovery: &mut DraftDiscovery<'_>) {
        let session_id = entry.file_name().to_string_lossy().into_owned();
        if !super::super::drafts::is_session_id(&session_id) {
            discovery.inventory.complete = false;
            discovery.inventory.diagnostics.push(format!(
                "unknown draft session entry {}",
                entry.path().display()
            ));
            return;
        }
        let path = entry.path();
        let Some(session_directory) =
            self.inventory_directory(discovery.root, &path, discovery.inventory)
        else {
            return;
        };
        self.discover_session_artifacts(&session_directory, &session_id, discovery);
    }

    fn discover_session_artifacts(
        &self,
        directory: &std::path::Path,
        session_id: &str,
        discovery: &mut DraftDiscovery<'_>,
    ) {
        let Some(entries) = session_artifact_entries(directory, discovery.inventory) else {
            return;
        };
        for entry in entries {
            if !discovery.visit("draft inventory exceeds its entry bound") {
                break;
            }
            let Some(entry) = inventory_artifact_entry(entry, discovery.inventory) else {
                continue;
            };
            self.discover_named_artifact(entry, session_id, discovery);
        }
    }

    fn discover_named_artifact(
        &self,
        entry: std::fs::DirEntry,
        session_id: &str,
        discovery: &mut DraftDiscovery<'_>,
    ) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == super::super::drafts::DRAFT_OWNER_LOCK_FILE {
            discover_owner_lock(&entry, discovery.inventory);
            return;
        }
        let Some((version, artifact)) = super::super::drafts::parse_session_artifact(&name) else {
            discovery.inventory.complete = false;
            discovery
                .inventory
                .diagnostics
                .push(format!("unknown draft artifact {}", entry.path().display()));
            return;
        };
        self.discover_artifact_location(entry, session_id, version, artifact, discovery);
    }

    fn discover_artifact_location(
        &self,
        entry: std::fs::DirEntry,
        session_id: &str,
        version: u64,
        artifact: DraftArtifact,
        discovery: &mut DraftDiscovery<'_>,
    ) {
        let path = entry.path();
        self.discover_file(
            discovery.root,
            super::super::drafts::DraftLocation {
                document: discovery.document,
                session_id: Some(session_id),
                version,
                artifact,
                path: &path,
            },
            discovery.inventory,
        );
    }

    /// Load one unambiguous draft. Multiple sessions require explicit recovery.
    pub fn load(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<Option<Draft>, super::super::UiError> {
        self.load_reporting(document)
            .map(|(draft, _diagnostic)| draft)
    }

    /// The documents the draft root holds an artifact for: a legacy
    /// `<id>.json`, `<id>.json.tmp` or `<id>.json.corrupt` file or an `<id>`
    /// session directory, with `<id>` in the canonical form [`DraftStore::load`]
    /// reads. Any other name is ignored, so a document missing from the set
    /// has no draft. `None` when the root cannot be listed or holds more than
    /// `bound` entries; the caller then checks each document.
    ///
    /// The root is opened one component at a time from the canonical
    /// workspace root, each as a directory that is not a symbolic link, and
    /// the entries are read from that open handle. No path is checked and
    /// then opened again by name, so a directory replaced while it is listed
    /// cannot redirect the listing.
    pub(crate) fn drafted_documents(
        &self,
        bound: usize,
    ) -> Option<std::collections::BTreeSet<mneme_core::RecordId>> {
        let root = match self.open_draft_root() {
            DraftRoot::Open(root) => root,
            DraftRoot::Absent => return Some(std::collections::BTreeSet::new()),
            DraftRoot::Unsafe => return None,
        };
        let entries = rustix::fs::Dir::new(root).ok()?;
        let mut documents = std::collections::BTreeSet::new();
        let listed = entries.filter(|entry| match entry {
            Ok(entry) => !matches!(entry.file_name().to_bytes(), b"." | b".."),
            Err(_) => true,
        });
        for (listed, entry) in listed.enumerate() {
            if listed >= bound {
                return None;
            }
            let entry = entry.ok()?;
            if let Some(document) = entry.file_name().to_str().ok().and_then(artifact_document) {
                documents.insert(document);
            }
        }
        Some(documents)
    }

    /// Open the draft root as a directory handle, walking from the canonical
    /// workspace root with every component opened relative to its parent's
    /// handle and refused when it is a symbolic link or not a directory.
    fn open_draft_root(&self) -> DraftRoot {
        let flags = rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::DIRECTORY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC;
        let Ok(workspace) = self.workspace_root.canonicalize() else {
            return DraftRoot::Unsafe;
        };
        let Ok(relative) = self.root.strip_prefix(&self.workspace_root) else {
            return DraftRoot::Unsafe;
        };
        let Ok(mut directory) = rustix::fs::open(&workspace, flags, rustix::fs::Mode::empty())
        else {
            return DraftRoot::Unsafe;
        };
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return DraftRoot::Unsafe;
            };
            directory = match rustix::fs::openat(&directory, name, flags, rustix::fs::Mode::empty())
            {
                Ok(child) => child,
                Err(rustix::io::Errno::NOENT) => return DraftRoot::Absent,
                Err(_) => return DraftRoot::Unsafe,
            };
        }
        DraftRoot::Open(directory)
    }

    /// Inspect draft artifacts without mutating or unlinking any candidate.
    pub fn load_reporting(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<(Option<Draft>, Option<String>), super::super::UiError> {
        let inventory = self.discover(document);
        let diagnostic = inventory.diagnostics.first().cloned();
        if !inventory.complete {
            return Ok((None, incomplete_inventory_diagnostic(diagnostic)));
        }
        match inventory.candidates.len() {
            1 => Ok((single_candidate_draft(&inventory), diagnostic)),
            0 => Ok((None, diagnostic)),
            _ => Ok((None, multiple_drafts_diagnostic())),
        }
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
        if !identity_matches(identity, &bytes)? {
            return Ok(false);
        }
        remove_matching_identity(identity)
    }

    pub(crate) fn recover_for_open(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        document: mneme_core::RecordId,
    ) -> Result<RecoveredDrafts, super::super::UiError> {
        let mut diagnostics = self.prepare_legacy(workspace, generation, document)?;
        let inventory = self.observe_inventory(workspace, generation, document)?;
        diagnostics.extend(inventory.diagnostics.clone());
        let (draft, identity) = self.adopt_open_candidate(workspace, generation, &inventory)?;
        append_recovery_diagnostics(&mut diagnostics, &inventory);
        Ok(RecoveredDrafts {
            draft,
            identity,
            inventory_complete: inventory.complete,
            candidate_count: inventory.candidates.len(),
            diagnostics,
        })
    }

    fn observe_inventory(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        document: mneme_core::RecordId,
    ) -> Result<DraftInventory, super::super::UiError> {
        let _guard = workspace.eligibility_guard(generation)?;
        Ok(self.discover(document))
    }

    fn adopt_open_candidate(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        inventory: &DraftInventory,
    ) -> Result<(Option<Draft>, Option<DraftCandidate>), super::super::UiError> {
        let Some(candidate) = open_candidate(inventory) else {
            return Ok((None, None));
        };
        let draft = candidate.draft.clone();
        let identity = self.adopt_or_save(workspace, generation, candidate, &draft)?;
        Ok((Some(draft), Some(identity)))
    }

    fn adopt_or_save(
        &self,
        workspace: &mneme_store::Workspace,
        generation: u64,
        candidate: &DraftCandidate,
        draft: &Draft,
    ) -> Result<DraftCandidate, super::super::UiError> {
        if self.adopt_candidate(workspace, generation, candidate)? {
            return Ok(candidate.clone());
        }
        self.save(workspace, generation, draft)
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
        let Some(root) = self.legacy_root(&mut diagnostics) else {
            return Ok(diagnostics);
        };
        if !self.migrate_legacy(&root, document, &mut diagnostics)? {
            return Ok(diagnostics);
        }
        diagnostics.extend(self.quarantine_corrupt_session_finals(document, &root));
        Ok(diagnostics)
    }

    fn legacy_root(&self, diagnostics: &mut Vec<String>) -> Option<std::path::PathBuf> {
        match self.safe_directory(&self.root, false) {
            Ok(root) => root,
            Err(error) => {
                diagnostics.push(format!("legacy draft inventory is unavailable: {error}"));
                None
            }
        }
    }

    fn migrate_legacy(
        &self,
        root: &std::path::Path,
        document: mneme_core::RecordId,
        diagnostics: &mut Vec<String>,
    ) -> Result<bool, super::super::UiError> {
        let legacy = self.legacy_path(document);
        let bytes = match self.read_optional_bytes(root, &legacy) {
            Ok(bytes) => bytes,
            Err(error) => {
                diagnostics.push(format!("legacy draft could not be inspected: {error}"));
                return Ok(false);
            }
        };
        let Some(bytes) = bytes else {
            return Ok(true);
        };
        self.migrate_legacy_bytes(root, document, &legacy, &bytes, diagnostics)?;
        Ok(true)
    }

    fn migrate_legacy_bytes(
        &self,
        root: &std::path::Path,
        document: mneme_core::RecordId,
        legacy: &std::path::Path,
        bytes: &[u8],
        diagnostics: &mut Vec<String>,
    ) -> Result<(), super::super::UiError> {
        if super::super::drafts::decode_stored_draft(bytes, document, None, 0).is_ok() {
            return self.migrate_valid_legacy(root, document, legacy, diagnostics);
        }
        if let Some(diagnostic) = self.quarantine_legacy_final(root, legacy, document)? {
            diagnostics.push(diagnostic);
        }
        Ok(())
    }

    fn migrate_valid_legacy(
        &self,
        root: &std::path::Path,
        document: mneme_core::RecordId,
        legacy: &std::path::Path,
        diagnostics: &mut Vec<String>,
    ) -> Result<(), super::super::UiError> {
        let session_id = self.ensure_session(document)?;
        let (directory, destination) = self.legacy_destination(document, &session_id)?;
        match std::fs::rename(legacy, &destination) {
            Ok(()) => {
                super::super::drafts::flush_directory(&directory)?;
                super::super::drafts::flush_directory(root)?;
            }
            Err(error) => {
                diagnostics.push(format!("legacy draft migration was not completed: {error}"))
            }
        }
        Ok(())
    }

    fn legacy_destination(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
    ) -> Result<(std::path::PathBuf, std::path::PathBuf), super::super::UiError> {
        let version = self.next_version()?;
        let directory = self.writable_session_directory(document, session_id)?;
        let destination =
            self.session_artifact_path(document, session_id, version, DraftArtifact::Final);
        Ok((directory, destination))
    }

    fn quarantine_legacy_final(
        &self,
        root: &std::path::Path,
        legacy: &std::path::Path,
        document: mneme_core::RecordId,
    ) -> Result<Option<String>, super::super::UiError> {
        let quarantined = self.legacy_quarantined_path(document);
        let diagnostic = Self::quarantine_legacy_artifact(root, legacy, &quarantined)?;
        Ok(Some(diagnostic))
    }

    fn quarantine_legacy_artifact(
        root: &std::path::Path,
        legacy: &std::path::Path,
        quarantined: &std::path::Path,
    ) -> Result<String, super::super::UiError> {
        match std::fs::symlink_metadata(quarantined) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                move_legacy_to_quarantine(root, legacy, quarantined)
            }
            Ok(_) => Ok(
                "malformed legacy draft remains because its quarantine path is occupied".to_owned(),
            ),
            Err(error) => Ok(format!(
                "malformed legacy draft quarantine path is inaccessible: {error}"
            )),
        }
    }

    fn quarantine_corrupt_session_finals(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
    ) -> Vec<String> {
        let mut diagnostics = Vec::with_capacity(super::super::drafts::MAX_DRAFT_SESSION_ENTRIES);
        let Some(sessions) = self.corrupt_session_walk(document, root, &mut diagnostics) else {
            return diagnostics;
        };
        for session in sessions {
            self.quarantine_corrupt_session_entry(document, root, session, &mut diagnostics);
        }
        diagnostics
    }

    fn corrupt_session_walk(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
        diagnostics: &mut Vec<String>,
    ) -> Option<std::fs::ReadDir> {
        let document_directory = self.quarantined_document_directory(root, document)?;
        readable_sessions(&document_directory, diagnostics)
    }

    fn quarantined_document_directory(
        &self,
        root: &std::path::Path,
        document: mneme_core::RecordId,
    ) -> Option<std::path::PathBuf> {
        self.inventory_directory(
            root,
            &self.document_directory(document),
            &mut DraftInventory::default(),
        )
    }

    fn quarantine_corrupt_session_entry(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
        session: std::io::Result<std::fs::DirEntry>,
        diagnostics: &mut Vec<String>,
    ) {
        let session = match session {
            Ok(session) => session,
            Err(error) => {
                diagnostics.push(format!("draft session entry is inaccessible: {error}"));
                return;
            }
        };
        let session_id = session.file_name().to_string_lossy().into_owned();
        if !super::super::drafts::is_session_id(&session_id) {
            return;
        }
        self.quarantine_named_session(document, root, &session, &session_id, diagnostics);
    }

    fn quarantine_named_session(
        &self,
        document: mneme_core::RecordId,
        root: &std::path::Path,
        session: &std::fs::DirEntry,
        session_id: &str,
        diagnostics: &mut Vec<String>,
    ) {
        let Some(directory) =
            self.inventory_directory(root, &session.path(), &mut DraftInventory::default())
        else {
            return;
        };
        let quarantine = SessionQuarantine {
            document,
            root,
            directory: &directory,
            session_id,
        };
        self.quarantine_session_finals(&quarantine, diagnostics);
    }

    fn quarantine_session_finals(
        &self,
        session: &SessionQuarantine<'_>,
        diagnostics: &mut Vec<String>,
    ) {
        diagnostics.reserve(super::super::drafts::MAX_DRAFT_SESSION_ENTRIES);
        let Some(files) = readable_session_files(session.directory, diagnostics) else {
            return;
        };
        for file in files {
            self.quarantine_session_final_entry(session, file, diagnostics);
        }
    }

    fn quarantine_session_final_entry(
        &self,
        session: &SessionQuarantine<'_>,
        file: std::io::Result<std::fs::DirEntry>,
        diagnostics: &mut Vec<String>,
    ) {
        let Some(file) = quarantine_artifact_entry(file, diagnostics) else {
            return;
        };
        let name = file.file_name().to_string_lossy().into_owned();
        let Some(version) = final_artifact_version(&name) else {
            return;
        };
        let path = file.path();
        let location = final_location(session.document, session.session_id, version, &path);
        self.quarantine_session_final(session.root, session.directory, location, diagnostics);
    }

    fn quarantine_session_final(
        &self,
        root: &std::path::Path,
        session_directory: &std::path::Path,
        location: super::super::drafts::DraftLocation<'_>,
        diagnostics: &mut Vec<String>,
    ) {
        let Some(bytes) = self.inspect_session_final(root, location.path, diagnostics) else {
            return;
        };
        if session_final_is_valid(&bytes, &location) {
            return;
        }
        let Some(session_id) = location.session_id else {
            return;
        };
        let quarantine = self.quarantine_path(location.document, session_id, location.version);
        quarantine_session_bytes(session_directory, location.path, &quarantine, diagnostics);
    }

    fn quarantine_path(
        &self,
        document: mneme_core::RecordId,
        session_id: &str,
        version: u64,
    ) -> std::path::PathBuf {
        self.session_artifact_path(document, session_id, version, DraftArtifact::Quarantined)
    }

    fn inspect_session_final(
        &self,
        root: &std::path::Path,
        path: &std::path::Path,
        diagnostics: &mut Vec<String>,
    ) -> Option<Vec<u8>> {
        match self.read_optional_bytes(root, path) {
            Ok(Some(bytes)) => Some(bytes),
            Ok(None) => None,
            Err(error) => {
                diagnostics.push(format!("draft final could not be inspected: {error}"));
                None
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
        if !artifact_within_root(root, location.path, inventory) {
            return;
        }
        let Some(bytes) = self.read_discoverable_bytes(root, location.path, inventory) else {
            return;
        };
        record_decoded_artifact(inventory, &location, &bytes);
    }

    fn read_discoverable_bytes(
        &self,
        root: &std::path::Path,
        path: &std::path::Path,
        inventory: &mut DraftInventory,
    ) -> Option<Vec<u8>> {
        match self.read_optional_bytes(root, path) {
            Ok(Some(bytes)) => Some(bytes),
            Ok(None) => None,
            Err(error) => {
                inventory.complete = false;
                inventory.diagnostics.push(format!(
                    "draft artifact {} is inaccessible: {error}",
                    path.display()
                ));
                None
            }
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
        let Some(metadata) = optional_metadata(path)? else {
            return Ok(None);
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(super::super::UiError::State(
                "draft artifact is not a regular file".to_owned(),
            ));
        }
        ensure_within_participant(root, path)?;
        read_bounded_file(path).map(Some)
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
        let relative = path
            .strip_prefix(&self.workspace_root)
            .map_err(|_| draft_path_escapes_workspace())?;
        let Some(current) = self.walk_directory(&workspace, relative, create)? else {
            return Ok(None);
        };
        let canonical = current.canonicalize().map_err(super::super::io_error)?;
        if !canonical.starts_with(&workspace) {
            return Err(super::super::UiError::State(
                "draft directory escapes the workspace".to_owned(),
            ));
        }
        Ok(Some(canonical))
    }

    fn walk_directory(
        &self,
        workspace: &std::path::Path,
        relative: &std::path::Path,
        create: bool,
    ) -> Result<Option<std::path::PathBuf>, super::super::UiError> {
        let mut current = workspace.to_path_buf();
        for component in relative.components() {
            let std::path::Component::Normal(name) = component else {
                return Err(super::super::UiError::State(
                    "draft path is not canonical".to_owned(),
                ));
            };
            current.push(name);
            if !self.ensure_directory_component(&current, create)? {
                return Ok(None);
            }
        }
        Ok(Some(current))
    }

    fn ensure_directory_component(
        &self,
        path: &std::path::Path,
        create: bool,
    ) -> Result<bool, super::super::UiError> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) => {
                ensure_directory_metadata(&metadata)?;
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                create_directory(path)?;
                Ok(true)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(super::super::io_error(error)),
        }
    }

    fn ensure_session(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<String, super::super::UiError> {
        let mut owner = self.lock_owner()?;
        if let Some(existing) = owner.as_ref() {
            return self.reuse_session(existing, document);
        }
        self.ensure_document_directory(document)?;
        for _ in 0..16 {
            let Some(session) = self.create_session_attempt(document)? else {
                continue;
            };
            let id = session.id.clone();
            *owner = Some(session);
            return Ok(id);
        }
        Err(draft_session_allocation_exhausted())
    }

    fn lock_owner(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, Option<DraftSessionOwner>>, super::super::UiError> {
        self.session
            .owner
            .lock()
            .map_err(|_| draft_session_lock_poisoned())
    }

    fn reuse_session(
        &self,
        existing: &DraftSessionOwner,
        document: mneme_core::RecordId,
    ) -> Result<String, super::super::UiError> {
        if existing.document != document {
            return Err(super::super::UiError::State(
                "draft store session belongs to another document".to_owned(),
            ));
        }
        self.safe_directory(&existing.directory, true)?;
        Ok(existing.id.clone())
    }

    fn ensure_document_directory(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<(), super::super::UiError> {
        self.safe_directory(&self.document_directory(document), true)?
            .ok_or_else(draft_document_directory_unavailable)?;
        Ok(())
    }

    fn create_session_attempt(
        &self,
        document: mneme_core::RecordId,
    ) -> Result<Option<DraftSessionOwner>, super::super::UiError> {
        let session_id = mneme_store::payload::random_hex(16).map_err(session_random_failure)?;
        let directory = self.session_directory(document, &session_id);
        match std::fs::create_dir(&directory) {
            Ok(()) => self
                .finish_session(document, session_id, directory)
                .map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
            Err(error) => Err(super::super::io_error(error)),
        }
    }

    fn finish_session(
        &self,
        document: mneme_core::RecordId,
        session_id: String,
        created: std::path::PathBuf,
    ) -> Result<DraftSessionOwner, super::super::UiError> {
        let directory = self
            .safe_directory(&created, false)?
            .ok_or_else(draft_session_directory_unavailable)?;
        let lock_path = directory.join(super::super::drafts::DRAFT_OWNER_LOCK_FILE);
        let lock = open_session_lock(&lock_path)?;
        flush_session_directories(&directory)?;
        Ok(DraftSessionOwner {
            document,
            id: session_id,
            directory,
            lock_path,
            _lock: lock,
        })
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
        let Some(session_id) = candidate_session_id(candidate)? else {
            return Ok(false);
        };
        let _guard = workspace.eligibility_guard(pinned_generation)?;
        let mut current = self.lock_latest()?;
        let mut owner = self.lock_owner()?;
        if let Some(existing) = owner.as_ref() {
            return adopt_owned_session(existing, &mut current, candidate, session_id);
        }
        self.adopt_absent_session(&mut owner, &mut current, candidate, session_id)
    }

    fn adopt_absent_session(
        &self,
        owner: &mut Option<DraftSessionOwner>,
        current: &mut Option<super::super::drafts::DraftIdentity>,
        candidate: &DraftCandidate,
        session_id: &str,
    ) -> Result<bool, super::super::UiError> {
        let Some(session_owner) = self.acquire_session_owner(candidate, session_id)? else {
            return Ok(false);
        };
        *owner = Some(session_owner);
        *current = Some(candidate.identity.clone());
        Ok(true)
    }

    fn acquire_session_owner(
        &self,
        candidate: &DraftCandidate,
        session_id: &str,
    ) -> Result<Option<DraftSessionOwner>, super::super::UiError> {
        let Some(directory) = self.session_directory_if_present(candidate, session_id)? else {
            return Err(super::super::UiError::Io(
                "draft session directory is absent".to_owned(),
            ));
        };
        let lock_path = directory.join(super::super::drafts::DRAFT_OWNER_LOCK_FILE);
        let lock = open_owner_lock(&lock_path)?;
        if !try_lock_owner(&lock)? {
            return Ok(None);
        }
        self.scan_and_flush_session(&directory, candidate.version)?;
        Ok(Some(new_session_owner(
            candidate, session_id, directory, lock,
        )))
    }

    fn session_directory_if_present(
        &self,
        candidate: &DraftCandidate,
        session_id: &str,
    ) -> Result<Option<std::path::PathBuf>, super::super::UiError> {
        self.safe_directory(
            &self.session_directory(candidate.draft.document, session_id),
            false,
        )
    }

    fn scan_and_flush_session(
        &self,
        directory: &std::path::Path,
        minimum: u64,
    ) -> Result<(), super::super::UiError> {
        super::super::drafts::flush_directory(directory)?;
        let latest = latest_session_version(directory, minimum)?;
        self.session
            .next_version
            .store(latest, std::sync::atomic::Ordering::Relaxed);
        Ok(())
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

struct SessionQuarantine<'a> {
    document: mneme_core::RecordId,
    root: &'a std::path::Path,
    directory: &'a std::path::Path,
    session_id: &'a str,
}

impl DraftDiscovery<'_> {
    fn visit(&mut self, bound_message: &'static str) -> bool {
        let Some(visited) = self
            .visited
            .checked_add(1)
            .filter(|count| *count <= super::super::drafts::MAX_DRAFT_INVENTORY_ENTRIES)
        else {
            self.inventory.complete = false;
            self.inventory.diagnostics.push(bound_message.to_owned());
            return false;
        };
        self.visited = visited;
        true
    }
}

fn session_entries(
    directory: &std::path::Path,
    inventory: &mut DraftInventory,
) -> Option<std::fs::ReadDir> {
    match std::fs::read_dir(directory) {
        Ok(entries) => Some(entries),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            inventory.complete = false;
            inventory.diagnostics.push(format!(
                "draft session inventory could not read {}: {error}",
                directory.display(),
            ));
            None
        }
    }
}

fn session_artifact_entries(
    directory: &std::path::Path,
    inventory: &mut DraftInventory,
) -> Option<std::fs::ReadDir> {
    match std::fs::read_dir(directory) {
        Ok(entries) => Some(entries),
        Err(error) => {
            inventory.complete = false;
            inventory.diagnostics.push(format!(
                "draft session {} is inaccessible: {error}",
                directory.display()
            ));
            None
        }
    }
}

fn inventory_artifact_entry(
    entry: std::io::Result<std::fs::DirEntry>,
    inventory: &mut DraftInventory,
) -> Option<std::fs::DirEntry> {
    match entry {
        Ok(entry) => Some(entry),
        Err(error) => {
            inventory.complete = false;
            inventory
                .diagnostics
                .push(format!("draft artifact is inaccessible: {error}"));
            None
        }
    }
}

fn discover_owner_lock(entry: &std::fs::DirEntry, inventory: &mut DraftInventory) {
    let path = entry.path();
    let is_safe = std::fs::symlink_metadata(&path).is_ok_and(|metadata| {
        metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() == 0
    });
    if !is_safe {
        inventory.complete = false;
        inventory.diagnostics.push(format!(
            "draft session owner lock is inaccessible or malformed: {}",
            path.display()
        ));
    }
}

fn artifact_within_root(
    root: &std::path::Path,
    path: &std::path::Path,
    inventory: &mut DraftInventory,
) -> bool {
    if path.starts_with(root) {
        return true;
    }
    inventory.complete = false;
    inventory
        .diagnostics
        .push("draft artifact escapes its registered participant".to_owned());
    false
}

fn draft_candidate(
    draft: Draft,
    location: &super::super::drafts::DraftLocation<'_>,
    bytes: &[u8],
) -> DraftCandidate {
    DraftCandidate {
        draft,
        session_id: location.session_id.map(str::to_owned),
        version: location.version,
        artifact: location.artifact,
        identity: super::super::drafts::DraftIdentity {
            path: location.path.to_path_buf(),
            digest: mneme_core::ContentDigest::of_source_bytes(bytes),
        },
    }
}

fn record_undecodable(
    inventory: &mut DraftInventory,
    path: &std::path::Path,
    error: &impl std::fmt::Display,
) {
    inventory.diagnostics.push(format!(
        "draft artifact {} is not recoverable: {error}",
        path.display()
    ));
}

fn record_decoded_artifact(
    inventory: &mut DraftInventory,
    location: &super::super::drafts::DraftLocation<'_>,
    bytes: &[u8],
) {
    match super::super::drafts::decode_stored_draft(
        bytes,
        location.document,
        location.session_id,
        location.version,
    ) {
        Ok(draft) => inventory
            .candidates
            .push(draft_candidate(draft, location, bytes)),
        Err(error) => record_undecodable(inventory, location.path, &error),
    }
}

fn optional_metadata(
    path: &std::path::Path,
) -> Result<Option<std::fs::Metadata>, super::super::UiError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(super::super::io_error(error)),
    }
}

fn ensure_within_participant(
    root: &std::path::Path,
    path: &std::path::Path,
) -> Result<(), super::super::UiError> {
    let canonical = path.canonicalize().map_err(super::super::io_error)?;
    if !canonical.starts_with(root) {
        return Err(super::super::UiError::State(
            "draft artifact escapes its participant".to_owned(),
        ));
    }
    Ok(())
}

fn read_bounded_file(path: &std::path::Path) -> Result<Vec<u8>, super::super::UiError> {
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
    Ok(bytes)
}

fn ensure_directory_metadata(metadata: &std::fs::Metadata) -> Result<(), super::super::UiError> {
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(super::super::UiError::State(
            "draft directory path is unsafe".to_owned(),
        ));
    }
    Ok(())
}

fn create_directory(path: &std::path::Path) -> Result<(), super::super::UiError> {
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(super::super::io_error(error)),
    }
    let metadata = std::fs::symlink_metadata(path).map_err(super::super::io_error)?;
    ensure_directory_metadata(&metadata)
}

fn identity_matches(
    identity: &super::super::drafts::DraftIdentity,
    bytes: &[u8],
) -> Result<bool, super::super::UiError> {
    if mneme_core::ContentDigest::of_source_bytes(bytes) != identity.digest {
        return Ok(false);
    }
    let metadata = std::fs::symlink_metadata(&identity.path).map_err(super::super::io_error)?;
    Ok(metadata.is_file() && !metadata.file_type().is_symlink())
}

fn remove_matching_identity(
    identity: &super::super::drafts::DraftIdentity,
) -> Result<bool, super::super::UiError> {
    std::fs::remove_file(&identity.path).map_err(super::super::io_error)?;
    if let Some(parent) = identity.path.parent() {
        super::super::drafts::flush_directory(parent)?;
    }
    Ok(true)
}

fn incomplete_inventory_diagnostic(diagnostic: Option<String>) -> Option<String> {
    diagnostic.or_else(|| Some("draft inventory is incomplete; no draft was recovered".to_owned()))
}

fn single_candidate_draft(inventory: &DraftInventory) -> Option<Draft> {
    inventory
        .candidates
        .first()
        .map(|candidate| candidate.draft.clone())
}

fn multiple_drafts_diagnostic() -> Option<String> {
    Some("multiple independent drafts are available for explicit recovery".to_owned())
}

fn session_final_is_valid(
    bytes: &[u8],
    location: &super::super::drafts::DraftLocation<'_>,
) -> bool {
    super::super::drafts::decode_stored_draft(
        bytes,
        location.document,
        location.session_id,
        location.version,
    )
    .is_ok()
}

fn open_candidate(inventory: &DraftInventory) -> Option<&DraftCandidate> {
    if !inventory.complete
        || inventory.candidates.len() != 1
        || inventory.candidates[0].artifact != DraftArtifact::Final
    {
        return None;
    }
    inventory.candidates.first()
}

fn append_recovery_diagnostics(diagnostics: &mut Vec<String>, inventory: &DraftInventory) {
    if inventory.candidates.len() > 1 {
        diagnostics
            .push("multiple independent drafts are available for explicit recovery".to_owned());
    } else if is_interrupted_candidate(inventory) {
        diagnostics.push(
            "an interrupted or quarantined draft is available for explicit recovery".to_owned(),
        );
    }
    if !inventory.complete {
        diagnostics.push("draft inventory is incomplete; no draft was recovered".to_owned());
    }
}

fn is_interrupted_candidate(inventory: &DraftInventory) -> bool {
    inventory.candidates.len() == 1 && inventory.candidates[0].artifact != DraftArtifact::Final
}

fn move_legacy_to_quarantine(
    root: &std::path::Path,
    legacy: &std::path::Path,
    quarantined: &std::path::Path,
) -> Result<String, super::super::UiError> {
    match std::fs::rename(legacy, quarantined) {
        Err(error) => Ok(format!(
            "malformed legacy draft could not be quarantined: {error}"
        )),
        Ok(()) => {
            super::super::drafts::flush_directory(root)?;
            Ok("a saved draft was unreadable and has been quarantined; the committed source is unchanged"
                .to_owned())
        }
    }
}

fn readable_sessions(
    directory: &std::path::Path,
    diagnostics: &mut Vec<String>,
) -> Option<std::fs::ReadDir> {
    match std::fs::read_dir(directory) {
        Ok(sessions) => Some(sessions),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            diagnostics.push(format!("draft sessions could not be inspected: {error}"));
            None
        }
    }
}

fn readable_session_files(
    directory: &std::path::Path,
    diagnostics: &mut Vec<String>,
) -> Option<std::fs::ReadDir> {
    match std::fs::read_dir(directory) {
        Ok(files) => Some(files),
        Err(error) => {
            diagnostics.push(format!("draft session is inaccessible: {error}"));
            None
        }
    }
}

fn quarantine_artifact_entry(
    file: std::io::Result<std::fs::DirEntry>,
    diagnostics: &mut Vec<String>,
) -> Option<std::fs::DirEntry> {
    match file {
        Ok(file) => Some(file),
        Err(error) => {
            diagnostics.push(format!("draft artifact is inaccessible: {error}"));
            None
        }
    }
}

fn final_artifact_version(name: &str) -> Option<u64> {
    match super::super::drafts::parse_session_artifact(name) {
        Some((version, DraftArtifact::Final)) => Some(version),
        _ => None,
    }
}

fn final_location<'a>(
    document: mneme_core::RecordId,
    session_id: &'a str,
    version: u64,
    path: &'a std::path::Path,
) -> super::super::drafts::DraftLocation<'a> {
    super::super::drafts::DraftLocation {
        document,
        session_id: Some(session_id),
        version,
        artifact: DraftArtifact::Final,
        path,
    }
}

fn quarantine_session_bytes(
    session_directory: &std::path::Path,
    path: &std::path::Path,
    quarantine: &std::path::Path,
    diagnostics: &mut Vec<String>,
) {
    match std::fs::symlink_metadata(quarantine) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            move_session_to_quarantine(session_directory, path, quarantine, diagnostics);
        }
        Ok(_) => diagnostics.push(
            "malformed session draft remains because its quarantine path is occupied".to_owned(),
        ),
        Err(error) => diagnostics.push(format!("session quarantine path is inaccessible: {error}")),
    }
}

fn move_session_to_quarantine(
    session_directory: &std::path::Path,
    path: &std::path::Path,
    quarantine: &std::path::Path,
    diagnostics: &mut Vec<String>,
) {
    if let Err(error) = std::fs::rename(path, quarantine) {
        diagnostics.push(format!(
            "malformed session draft could not be quarantined: {error}"
        ));
        return;
    }
    if let Err(error) = super::super::drafts::flush_directory(session_directory) {
        diagnostics.push(format!(
            "session quarantine directory flush failed: {error}"
        ));
    }
    diagnostics.push("a saved session draft was unreadable and has been quarantined".to_owned());
}

fn candidate_session_id(candidate: &DraftCandidate) -> Result<Option<&str>, super::super::UiError> {
    let Some(session_id) = candidate.session_id.as_deref() else {
        return Ok(None);
    };
    if !super::super::drafts::is_session_id(session_id) {
        return Err(super::super::UiError::State(
            "draft session identity is malformed".to_owned(),
        ));
    }
    Ok(Some(session_id))
}

fn adopt_owned_session(
    existing: &DraftSessionOwner,
    current: &mut Option<super::super::drafts::DraftIdentity>,
    candidate: &DraftCandidate,
    session_id: &str,
) -> Result<bool, super::super::UiError> {
    if existing.document != candidate.draft.document || existing.id != session_id {
        return Ok(false);
    }
    if current
        .as_ref()
        .is_some_and(|identity| identity != &candidate.identity)
    {
        return Err(recovery_conflict());
    }
    *current = Some(candidate.identity.clone());
    Ok(true)
}

fn try_lock_owner(lock: &std::fs::File) -> Result<bool, super::super::UiError> {
    match lock.try_lock() {
        Ok(()) => Ok(true),
        Err(std::fs::TryLockError::WouldBlock) => Ok(false),
        Err(std::fs::TryLockError::Error(error)) => Err(super::super::io_error(error)),
    }
}

fn latest_session_version(
    directory: &std::path::Path,
    minimum: u64,
) -> Result<u64, super::super::UiError> {
    let mut latest = minimum;
    for entry in std::fs::read_dir(directory).map_err(super::super::io_error)? {
        let entry = entry.map_err(super::super::io_error)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some((version, _)) = super::super::drafts::parse_session_artifact(&name) {
            latest = latest.max(version);
        }
    }
    Ok(latest)
}

fn new_session_owner(
    candidate: &DraftCandidate,
    session_id: &str,
    directory: std::path::PathBuf,
    lock: std::fs::File,
) -> DraftSessionOwner {
    DraftSessionOwner {
        document: candidate.draft.document,
        id: session_id.to_owned(),
        lock_path: directory.join(super::super::drafts::DRAFT_OWNER_LOCK_FILE),
        directory,
        _lock: lock,
    }
}

fn open_session_lock(lock_path: &std::path::Path) -> Result<std::fs::File, super::super::UiError> {
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(lock_path)
        .map_err(super::super::io_error)?;
    lock.lock().map_err(super::super::io_error)?;
    Ok(lock)
}

fn flush_session_directories(directory: &std::path::Path) -> Result<(), super::super::UiError> {
    super::super::drafts::flush_directory(directory)?;
    let parent = directory
        .parent()
        .ok_or_else(draft_document_directory_has_no_parent)?;
    super::super::drafts::flush_directory(parent)
}

fn stored_draft(
    draft: &Draft,
    session_id: &str,
    version: u64,
) -> super::super::drafts::StoredDraft {
    super::super::drafts::StoredDraft {
        schema_version: Some(super::super::drafts::DRAFT_SCHEMA_VERSION),
        session_id: Some(session_id.to_owned()),
        version: Some(version),
        document: draft.document.to_hex(),
        path: draft.path.clone(),
        title: draft.title.clone(),
        base_revision: draft.base_revision.to_hex(),
        source: draft.source.clone(),
        idempotency_key: draft.idempotency_key.clone(),
    }
}

fn ensure_draft_size(bytes: &[u8]) -> Result<(), super::super::UiError> {
    if bytes.len() > super::super::drafts::MAX_DRAFT_FILE_BYTES {
        return Err(super::super::UiError::State(
            "draft artifact exceeds its size bound".to_owned(),
        ));
    }
    Ok(())
}

fn publish_bytes(
    directory: &std::path::Path,
    version: u64,
    bytes: &[u8],
) -> Result<std::path::PathBuf, super::super::UiError> {
    let temp = directory.join(format!("{version:020}.tmp"));
    let path = directory.join(format!("{version:020}.json"));
    write_flushed(&temp, bytes)?;
    if let Err(error) = std::fs::rename(&temp, &path) {
        return Err(remove_failed_artifact(&temp, error));
    }
    super::super::drafts::flush_directory(directory)?;
    Ok(path)
}

fn remove_failed_artifact(
    temp: &std::path::Path,
    publication: std::io::Error,
) -> super::super::UiError {
    // Remove only this save's temporary file, never another session's artifact.
    match std::fs::remove_file(temp) {
        Ok(()) => super::super::io_error(publication),
        Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => {
            super::super::io_error(publication)
        }
        Err(cleanup) => super::super::UiError::Io(format!(
            "{publication}; temporary draft cleanup failed: {cleanup}"
        )),
    }
}

fn draft_identity(path: std::path::PathBuf, bytes: &[u8]) -> super::super::drafts::DraftIdentity {
    super::super::drafts::DraftIdentity {
        path,
        digest: mneme_core::ContentDigest::of_source_bytes(bytes),
    }
}

fn draft_version_lock_poisoned() -> super::super::UiError {
    super::super::UiError::State("draft version lock is poisoned".to_owned())
}

fn recovery_conflict() -> super::super::UiError {
    super::super::UiError::Conflict("newer draft text exists; recovery was not applied".to_owned())
}

fn draft_session_lock_poisoned() -> super::super::UiError {
    super::super::UiError::State("draft session lock is poisoned".to_owned())
}

fn draft_session_directory_unavailable() -> super::super::UiError {
    super::super::UiError::State("draft session directory is unavailable".to_owned())
}

fn draft_document_directory_unavailable() -> super::super::UiError {
    super::super::UiError::State("draft document directory is unavailable".to_owned())
}

fn draft_document_directory_has_no_parent() -> super::super::UiError {
    super::super::UiError::State("draft document directory has no parent".to_owned())
}

fn draft_session_allocation_exhausted() -> super::super::UiError {
    super::super::UiError::State("could not allocate a unique draft session".to_owned())
}

fn session_random_failure(error: impl std::fmt::Display) -> super::super::UiError {
    super::super::UiError::Io(error.to_string())
}

fn draft_path_escapes_workspace() -> super::super::UiError {
    super::super::UiError::State("draft path escapes the workspace".to_owned())
}

fn draft_session_lock_has_no_parent() -> super::super::UiError {
    super::super::UiError::State("draft session lock has no parent".to_owned())
}

fn unsafe_lock_error() -> super::super::UiError {
    super::super::UiError::State("draft session lock is unsafe".to_owned())
}

fn lock_escapes_directory_error() -> super::super::UiError {
    super::super::UiError::State("draft session lock escapes its directory".to_owned())
}

fn lock_changed_error() -> super::super::UiError {
    super::super::UiError::State("draft session lock changed during inspection".to_owned())
}

pub(crate) fn open_owner_lock(
    path: &std::path::Path,
) -> Result<std::fs::File, super::super::UiError> {
    let parent = path.parent().ok_or_else(draft_session_lock_has_no_parent)?;
    for _ in 0..2 {
        if let Some(file) = inspect_owner_lock(path, parent)? {
            return Ok(file);
        }
    }
    Err(lock_changed_error())
}

fn inspect_owner_lock(
    path: &std::path::Path,
    parent: &std::path::Path,
) -> Result<Option<std::fs::File>, super::super::UiError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if owner_lock_is_unsafe(&metadata) => Err(unsafe_lock_error()),
        Ok(_) => open_existing_owner_lock(path, parent).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => create_owner_lock(path),
        Err(error) => Err(super::super::io_error(error)),
    }
}

fn owner_lock_is_unsafe(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() != 0
}

fn open_existing_owner_lock(
    path: &std::path::Path,
    parent: &std::path::Path,
) -> Result<std::fs::File, super::super::UiError> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(super::super::io_error)?;
    if !owner_file_is_safe(&file, path, parent)? {
        return Err(lock_escapes_directory_error());
    }
    Ok(file)
}

fn owner_file_is_safe(
    file: &std::fs::File,
    path: &std::path::Path,
    parent: &std::path::Path,
) -> Result<bool, super::super::UiError> {
    let metadata = file.metadata().map_err(super::super::io_error)?;
    if !metadata.is_file() || metadata.len() != 0 {
        return Ok(false);
    }
    let canonical_parent = parent.canonicalize().map_err(super::super::io_error)?;
    let canonical_path = path.canonicalize().map_err(super::super::io_error)?;
    Ok(canonical_path.parent() == Some(canonical_parent.as_path()))
}

fn create_owner_lock(
    path: &std::path::Path,
) -> Result<Option<std::fs::File>, super::super::UiError> {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(super::super::io_error(error)),
    }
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

/// The document one draft-root entry belongs to, when its name is a legacy
/// artifact (`<id>.json`, `<id>.json.tmp`, `<id>.json.corrupt`) or a session
/// directory (`<id>`) of a canonically spelled document identity.
fn artifact_document(name: &str) -> Option<mneme_core::RecordId> {
    let stem = [".json.corrupt", ".json.tmp", ".json"]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    let document = mneme_core::RecordId::from_hex(stem).ok()?;
    (document.to_hex() == stem).then_some(document)
}

/// The draft root as one walk from the workspace root opened it.
enum DraftRoot {
    /// The open directory handle the root's entries are read from.
    Open(rustix::fd::OwnedFd),
    /// No draft was ever written: a component of the root does not exist.
    Absent,
    /// A component is a symbolic link, not a directory, or unreadable.
    Unsafe,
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

#[cfg(test)]
mod cleanup {
    #[test]
    fn a_failed_temporary_unlink_does_not_hide_the_publication_error() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let staged = root.path().join("staged.tmp");
        std::fs::write(&staged, b"draft")?;
        let publication = std::io::Error::other("draft rename failed");
        let expected = crate::model::io_error(std::io::Error::other("draft rename failed"));
        let cleaned = super::remove_failed_artifact(&staged, publication);
        assert_eq!(cleaned.to_string(), expected.to_string());
        assert!(!staged.exists());

        std::fs::create_dir(&staged)?;
        let publication = std::io::Error::other("draft rename failed");
        let refused = super::remove_failed_artifact(&staged, publication);
        assert!(
            refused
                .to_string()
                .contains("draft rename failed; temporary draft cleanup failed:")
        );
        assert!(staged.is_dir());
        Ok(())
    }
}
