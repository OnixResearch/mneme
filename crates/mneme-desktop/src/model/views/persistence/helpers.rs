//! Draft session discovery, quarantine, locking, and bounded file I/O helpers.

use super::*;

pub(super) fn session_entries(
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

pub(super) fn session_artifact_entries(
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

pub(super) fn inventory_artifact_entry(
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

pub(super) fn discover_owner_lock(entry: &std::fs::DirEntry, inventory: &mut DraftInventory) {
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

pub(super) fn artifact_within_root(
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

pub(super) fn draft_candidate(
    draft: Draft,
    location: &crate::model::drafts::DraftLocation<'_>,
    bytes: &[u8],
) -> DraftCandidate {
    DraftCandidate {
        draft,
        session_id: location.session_id.map(str::to_owned),
        version: location.version,
        artifact: location.artifact,
        identity: crate::model::drafts::DraftIdentity {
            path: location.path.to_path_buf(),
            digest: mneme_core::ContentDigest::of_source_bytes(bytes),
        },
    }
}

pub(super) fn record_undecodable(
    inventory: &mut DraftInventory,
    path: &std::path::Path,
    error: &impl std::fmt::Display,
) {
    inventory.diagnostics.push(format!(
        "draft artifact {} is not recoverable: {error}",
        path.display()
    ));
}

pub(super) fn record_decoded_artifact(
    inventory: &mut DraftInventory,
    location: &crate::model::drafts::DraftLocation<'_>,
    bytes: &[u8],
) {
    match crate::model::drafts::decode_stored_draft(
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

pub(super) fn optional_metadata(
    path: &std::path::Path,
) -> Result<Option<std::fs::Metadata>, crate::model::UiError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(crate::model::io_error(error)),
    }
}

pub(super) fn ensure_within_participant(
    root: &std::path::Path,
    path: &std::path::Path,
) -> Result<(), crate::model::UiError> {
    let canonical = path.canonicalize().map_err(crate::model::io_error)?;
    if !canonical.starts_with(root) {
        return Err(crate::model::UiError::State(
            "draft artifact escapes its participant".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn read_bounded_file(path: &std::path::Path) -> Result<Vec<u8>, crate::model::UiError> {
    use std::io::Read as _;
    let file = std::fs::File::open(path).map_err(crate::model::io_error)?;
    let mut bytes = Vec::new();
    file.take((crate::model::drafts::MAX_DRAFT_FILE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(crate::model::io_error)?;
    if bytes.len() > crate::model::drafts::MAX_DRAFT_FILE_BYTES {
        return Err(crate::model::UiError::State(
            "draft artifact exceeds its size bound".to_owned(),
        ));
    }
    Ok(bytes)
}

pub(super) fn ensure_directory_metadata(
    metadata: &std::fs::Metadata,
) -> Result<(), crate::model::UiError> {
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(crate::model::UiError::State(
            "draft directory path is unsafe".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn create_directory(path: &std::path::Path) -> Result<(), crate::model::UiError> {
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(crate::model::io_error(error)),
    }
    let metadata = std::fs::symlink_metadata(path).map_err(crate::model::io_error)?;
    ensure_directory_metadata(&metadata)
}

pub(super) fn identity_matches(
    identity: &crate::model::drafts::DraftIdentity,
    bytes: &[u8],
) -> Result<bool, crate::model::UiError> {
    if mneme_core::ContentDigest::of_source_bytes(bytes) != identity.digest {
        return Ok(false);
    }
    let metadata = std::fs::symlink_metadata(&identity.path).map_err(crate::model::io_error)?;
    Ok(metadata.is_file() && !metadata.file_type().is_symlink())
}

pub(super) fn remove_matching_identity(
    identity: &crate::model::drafts::DraftIdentity,
) -> Result<bool, crate::model::UiError> {
    std::fs::remove_file(&identity.path).map_err(crate::model::io_error)?;
    if let Some(parent) = identity.path.parent() {
        crate::model::drafts::flush_directory(parent)?;
    }
    Ok(true)
}

pub(super) fn incomplete_inventory_diagnostic(diagnostic: Option<String>) -> Option<String> {
    diagnostic.or_else(|| Some("draft inventory is incomplete; no draft was recovered".to_owned()))
}

pub(super) fn single_candidate_draft(inventory: &DraftInventory) -> Option<Draft> {
    inventory
        .candidates
        .first()
        .map(|candidate| candidate.draft.clone())
}

pub(super) fn multiple_drafts_diagnostic() -> Option<String> {
    Some("multiple independent drafts are available for explicit recovery".to_owned())
}

pub(super) fn session_final_is_valid(
    bytes: &[u8],
    location: &crate::model::drafts::DraftLocation<'_>,
) -> bool {
    crate::model::drafts::decode_stored_draft(
        bytes,
        location.document,
        location.session_id,
        location.version,
    )
    .is_ok()
}

pub(super) fn open_candidate(inventory: &DraftInventory) -> Option<&DraftCandidate> {
    if !inventory.complete
        || inventory.candidates.len() != 1
        || inventory.candidates[0].artifact != DraftArtifact::Final
    {
        return None;
    }
    inventory.candidates.first()
}

pub(super) fn append_recovery_diagnostics(
    diagnostics: &mut Vec<String>,
    inventory: &DraftInventory,
) {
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

pub(super) fn is_interrupted_candidate(inventory: &DraftInventory) -> bool {
    inventory.candidates.len() == 1 && inventory.candidates[0].artifact != DraftArtifact::Final
}

pub(super) fn move_legacy_to_quarantine(
    root: &std::path::Path,
    legacy: &std::path::Path,
    quarantined: &std::path::Path,
) -> Result<String, crate::model::UiError> {
    match std::fs::rename(legacy, quarantined) {
        Err(error) => Ok(format!(
            "malformed legacy draft could not be quarantined: {error}"
        )),
        Ok(()) => {
            crate::model::drafts::flush_directory(root)?;
            Ok("a saved draft was unreadable and has been quarantined; the committed source is unchanged"
                .to_owned())
        }
    }
}

pub(super) fn readable_sessions(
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

pub(super) fn readable_session_files(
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

pub(super) fn quarantine_artifact_entry(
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

pub(super) fn final_artifact_version(name: &str) -> Option<u64> {
    match crate::model::drafts::parse_session_artifact(name) {
        Some((version, DraftArtifact::Final)) => Some(version),
        _ => None,
    }
}

pub(super) fn final_location<'a>(
    document: mneme_core::RecordId,
    session_id: &'a str,
    version: u64,
    path: &'a std::path::Path,
) -> crate::model::drafts::DraftLocation<'a> {
    crate::model::drafts::DraftLocation {
        document,
        session_id: Some(session_id),
        version,
        artifact: DraftArtifact::Final,
        path,
    }
}

pub(super) fn quarantine_session_bytes(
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

pub(super) fn move_session_to_quarantine(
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
    if let Err(error) = crate::model::drafts::flush_directory(session_directory) {
        diagnostics.push(format!(
            "session quarantine directory flush failed: {error}"
        ));
    }
    diagnostics.push("a saved session draft was unreadable and has been quarantined".to_owned());
}

pub(super) fn candidate_session_id(
    candidate: &DraftCandidate,
) -> Result<Option<&str>, crate::model::UiError> {
    let Some(session_id) = candidate.session_id.as_deref() else {
        return Ok(None);
    };
    if !crate::model::drafts::is_session_id(session_id) {
        return Err(crate::model::UiError::State(
            "draft session identity is malformed".to_owned(),
        ));
    }
    Ok(Some(session_id))
}

pub(super) fn adopt_owned_session(
    existing: &DraftSessionOwner,
    current: &mut Option<crate::model::drafts::DraftIdentity>,
    candidate: &DraftCandidate,
    session_id: &str,
) -> Result<bool, crate::model::UiError> {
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

pub(super) fn try_lock_owner(lock: &std::fs::File) -> Result<bool, crate::model::UiError> {
    match lock.try_lock() {
        Ok(()) => Ok(true),
        Err(std::fs::TryLockError::WouldBlock) => Ok(false),
        Err(std::fs::TryLockError::Error(error)) => Err(crate::model::io_error(error)),
    }
}

pub(super) fn latest_session_version(
    directory: &std::path::Path,
    minimum: u64,
) -> Result<u64, crate::model::UiError> {
    let mut latest = minimum;
    for entry in std::fs::read_dir(directory).map_err(crate::model::io_error)? {
        let entry = entry.map_err(crate::model::io_error)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some((version, _)) = crate::model::drafts::parse_session_artifact(&name) {
            latest = latest.max(version);
        }
    }
    Ok(latest)
}

pub(super) fn new_session_owner(
    candidate: &DraftCandidate,
    session_id: &str,
    directory: std::path::PathBuf,
    lock: std::fs::File,
) -> DraftSessionOwner {
    DraftSessionOwner {
        document: candidate.draft.document,
        id: session_id.to_owned(),
        lock_path: directory.join(crate::model::drafts::DRAFT_OWNER_LOCK_FILE),
        directory,
        _lock: lock,
    }
}

pub(super) fn open_session_lock(
    lock_path: &std::path::Path,
) -> Result<std::fs::File, crate::model::UiError> {
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(lock_path)
        .map_err(crate::model::io_error)?;
    lock.lock().map_err(crate::model::io_error)?;
    Ok(lock)
}

pub(super) fn flush_session_directories(
    directory: &std::path::Path,
) -> Result<(), crate::model::UiError> {
    crate::model::drafts::flush_directory(directory)?;
    let parent = directory
        .parent()
        .ok_or_else(draft_document_directory_has_no_parent)?;
    crate::model::drafts::flush_directory(parent)
}

pub(super) fn stored_draft(
    draft: &Draft,
    session_id: &str,
    version: u64,
) -> crate::model::drafts::StoredDraft {
    crate::model::drafts::StoredDraft {
        schema_version: Some(crate::model::drafts::DRAFT_SCHEMA_VERSION),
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

pub(super) fn ensure_draft_size(bytes: &[u8]) -> Result<(), crate::model::UiError> {
    if bytes.len() > crate::model::drafts::MAX_DRAFT_FILE_BYTES {
        return Err(crate::model::UiError::State(
            "draft artifact exceeds its size bound".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn publish_bytes(
    directory: &std::path::Path,
    version: u64,
    bytes: &[u8],
) -> Result<std::path::PathBuf, crate::model::UiError> {
    let temp = directory.join(format!("{version:020}.tmp"));
    let path = directory.join(format!("{version:020}.json"));
    write_flushed(&temp, bytes)?;
    if let Err(error) = std::fs::rename(&temp, &path) {
        return Err(remove_failed_artifact(&temp, error));
    }
    crate::model::drafts::flush_directory(directory)?;
    Ok(path)
}

pub(super) fn remove_failed_artifact(
    temp: &std::path::Path,
    publication: std::io::Error,
) -> crate::model::UiError {
    // Remove only this save's temporary file, never another session's artifact.
    match std::fs::remove_file(temp) {
        Ok(()) => crate::model::io_error(publication),
        Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => {
            crate::model::io_error(publication)
        }
        Err(cleanup) => crate::model::UiError::Io(format!(
            "{publication}; temporary draft cleanup failed: {cleanup}"
        )),
    }
}

pub(super) fn draft_identity(
    path: std::path::PathBuf,
    bytes: &[u8],
) -> crate::model::drafts::DraftIdentity {
    crate::model::drafts::DraftIdentity {
        path,
        digest: mneme_core::ContentDigest::of_source_bytes(bytes),
    }
}

pub(super) fn draft_version_lock_poisoned() -> crate::model::UiError {
    crate::model::UiError::State("draft version lock is poisoned".to_owned())
}

pub(super) fn recovery_conflict() -> crate::model::UiError {
    crate::model::UiError::Conflict("newer draft text exists; recovery was not applied".to_owned())
}

pub(super) fn draft_session_lock_poisoned() -> crate::model::UiError {
    crate::model::UiError::State("draft session lock is poisoned".to_owned())
}

pub(super) fn draft_session_directory_unavailable() -> crate::model::UiError {
    crate::model::UiError::State("draft session directory is unavailable".to_owned())
}

pub(super) fn draft_document_directory_unavailable() -> crate::model::UiError {
    crate::model::UiError::State("draft document directory is unavailable".to_owned())
}

pub(super) fn draft_document_directory_has_no_parent() -> crate::model::UiError {
    crate::model::UiError::State("draft document directory has no parent".to_owned())
}

pub(super) fn draft_session_allocation_exhausted() -> crate::model::UiError {
    crate::model::UiError::State("could not allocate a unique draft session".to_owned())
}

pub(super) fn session_random_failure(error: impl std::fmt::Display) -> crate::model::UiError {
    crate::model::UiError::Io(error.to_string())
}

pub(super) fn draft_path_escapes_workspace() -> crate::model::UiError {
    crate::model::UiError::State("draft path escapes the workspace".to_owned())
}

pub(super) fn draft_session_lock_has_no_parent() -> crate::model::UiError {
    crate::model::UiError::State("draft session lock has no parent".to_owned())
}

pub(super) fn unsafe_lock_error() -> crate::model::UiError {
    crate::model::UiError::State("draft session lock is unsafe".to_owned())
}

pub(super) fn lock_escapes_directory_error() -> crate::model::UiError {
    crate::model::UiError::State("draft session lock escapes its directory".to_owned())
}

pub(super) fn lock_changed_error() -> crate::model::UiError {
    crate::model::UiError::State("draft session lock changed during inspection".to_owned())
}

pub(crate) fn open_owner_lock(
    path: &std::path::Path,
) -> Result<std::fs::File, crate::model::UiError> {
    let parent = path.parent().ok_or_else(draft_session_lock_has_no_parent)?;
    for _ in 0..2 {
        if let Some(file) = inspect_owner_lock(path, parent)? {
            return Ok(file);
        }
    }
    Err(lock_changed_error())
}

pub(super) fn inspect_owner_lock(
    path: &std::path::Path,
    parent: &std::path::Path,
) -> Result<Option<std::fs::File>, crate::model::UiError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if owner_lock_is_unsafe(&metadata) => Err(unsafe_lock_error()),
        Ok(_) => open_existing_owner_lock(path, parent).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => create_owner_lock(path),
        Err(error) => Err(crate::model::io_error(error)),
    }
}

pub(super) fn owner_lock_is_unsafe(metadata: &std::fs::Metadata) -> bool {
    metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() != 0
}

pub(super) fn open_existing_owner_lock(
    path: &std::path::Path,
    parent: &std::path::Path,
) -> Result<std::fs::File, crate::model::UiError> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(crate::model::io_error)?;
    if !owner_file_is_safe(&file, path, parent)? {
        return Err(lock_escapes_directory_error());
    }
    Ok(file)
}

pub(super) fn owner_file_is_safe(
    file: &std::fs::File,
    path: &std::path::Path,
    parent: &std::path::Path,
) -> Result<bool, crate::model::UiError> {
    let metadata = file.metadata().map_err(crate::model::io_error)?;
    if !metadata.is_file() || metadata.len() != 0 {
        return Ok(false);
    }
    let canonical_parent = parent.canonicalize().map_err(crate::model::io_error)?;
    let canonical_path = path.canonicalize().map_err(crate::model::io_error)?;
    Ok(canonical_path.parent() == Some(canonical_parent.as_path()))
}

pub(super) fn create_owner_lock(
    path: &std::path::Path,
) -> Result<Option<std::fs::File>, crate::model::UiError> {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(crate::model::io_error(error)),
    }
}

pub(super) fn write_flushed(
    path: &std::path::Path,
    bytes: &[u8],
) -> Result<(), crate::model::UiError> {
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(crate::model::io_error)?;
    file.write_all(bytes).map_err(crate::model::io_error)?;
    file.sync_all().map_err(crate::model::io_error)
}

/// The document one draft-root entry belongs to, when its name is a legacy
/// artifact (`<id>.json`, `<id>.json.tmp`, `<id>.json.corrupt`) or a session
/// directory (`<id>`) of a canonically spelled document identity.
pub(super) fn artifact_document(name: &str) -> Option<mneme_core::RecordId> {
    let stem = [".json.corrupt", ".json.tmp", ".json"]
        .into_iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .unwrap_or(name);
    let document = mneme_core::RecordId::from_hex(stem).ok()?;
    (document.to_hex() == stem).then_some(document)
}

/// The draft root as one walk from the workspace root opened it.
pub(super) enum DraftRoot {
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
