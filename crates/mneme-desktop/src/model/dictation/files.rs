//! Session-owned journals and capture files use the existing engine retention
//! inventory's document/session/version layout. No arbitrary path from JSON is
//! opened. A generation guard precedes every journal write and capture open.

use std::io::{Read, Write};

const DIRECTORY: &str = ".mneme-ui/dictation";
const AUDIO: &str = "00000000000000000000.tmp";

#[derive(Debug)]
pub struct Store {
    vault: crate::notes::Vault,
    document: mneme_core::RecordId,
    generation: u64,
    session: String,
    directory: std::path::PathBuf,
    version: u64,
    _owner: std::fs::File,
}

#[derive(Clone, Debug)]
pub struct Recovered {
    pub session: String,
    pub journal: crate::model::dictation::Journal,
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Store {
    pub fn create(
        vault: &crate::notes::Vault,
        controller: &crate::model::WorkspaceController,
        retention: crate::model::dictation::Retention,
        selection: String,
    ) -> Result<(Self, crate::model::dictation::Journal), String> {
        if controller.state().unavailable.is_some() {
            return Err("the dictation target is unavailable".to_owned());
        }
        let document = controller.state().document;
        vault.scoped_document(document).map_err(error)?;
        if discover(vault, document)?.len() >= super::MAX_SESSIONS {
            return Err("dictation session inventory reached its bound".to_owned());
        }
        let generation = controller.state().generation;
        let workspace = vault.open_workspace_handle().map_err(error)?;
        let _guard = workspace.eligibility_guard(generation).map_err(error)?;
        let session = mneme_store::payload::random_hex(16).map_err(error)?;
        let directory = session_directory(vault, document, &session, true)?;
        let owner =
            crate::model::views::persistence::open_owner_lock(&directory.join(".owner.lock"))
                .map_err(error)?;
        owner.try_lock().map_err(error)?;
        let mut journal = crate::model::dictation::Journal::new(super::Start {
            session_id: session.clone(),
            target_document: document.to_hex(),
            target_scope: vault.scope().to_string(),
            retention,
            anchor: super::anchor_marker(&session),
            selection,
            audio_path: directory.join(AUDIO).to_string_lossy().into_owned(),
            sample_rate: 16_000,
            channels: 1,
        })?;
        journal.generation = generation;
        journal.asciidoc = !controller.state().path.ends_with(".md");
        journal.expected_source_digest = super::source_digest(controller.draft_source());
        let mut store = Self {
            vault: vault.clone(),
            document,
            generation,
            session,
            directory,
            version: 0,
            _owner: owner,
        };
        store.save(&journal)?;
        Ok((store, journal))
    }

    /// Reopen an explicitly chosen abandoned session. Listening never resumes
    /// automatically: the old connection's final delivery is uncertain.
    pub fn reopen(
        vault: &crate::notes::Vault,
        document: mneme_core::RecordId,
        session: &str,
    ) -> Result<(Self, crate::model::dictation::Journal), String> {
        vault.scoped_document(document).map_err(error)?;
        let directory = session_directory(vault, document, session, false)?;
        let owner =
            crate::model::views::persistence::open_owner_lock(&directory.join(".owner.lock"))
                .map_err(error)?;
        owner
            .try_lock()
            .map_err(|e| format!("dictation is owned by another process: {e}"))?;
        let (version, mut journal) = latest(&directory)?;
        if journal.target_document != document.to_hex()
            || journal.target_scope != vault.scope().to_string()
            || journal.session_id != session
        {
            return Err("dictation journal belongs to another target or scope".to_owned());
        }
        let workspace = vault.open_workspace_handle().map_err(error)?;
        let _guard = workspace
            .eligibility_guard(journal.generation)
            .map_err(error)?;
        journal.audio_path = directory.join(AUDIO).to_string_lossy().into_owned();
        if matches!(
            journal.lifecycle,
            crate::model::dictation::Lifecycle::Starting
                | crate::model::dictation::Lifecycle::Listening
                | crate::model::dictation::Lifecycle::Stopping
        ) {
            journal.fence(
                crate::model::dictation::Lifecycle::Interrupted,
                "process/connection interrupted; only durable endpoint finals may be recovered",
            );
        }
        let mut store = Self {
            vault: vault.clone(),
            document,
            generation: journal.generation,
            session: session.to_owned(),
            directory,
            version,
            _owner: owner,
        };
        if journal.retention == crate::model::dictation::Retention::NonRetained {
            store.discard_audio()?;
            journal.original_available = false;
            journal.original_unavailable_reason =
                Some("non-retained dictation: audio discarded".to_owned());
        }
        store.save(&journal)?;
        Ok((store, journal))
    }

    pub fn audio_path(&self) -> std::path::PathBuf {
        self.directory.join(AUDIO)
    }
    pub fn journal_path(&self) -> std::path::PathBuf {
        self.directory.join(format!("{:020}.json", self.version))
    }
    pub fn publication_path(
        &self,
        journal: &crate::model::dictation::Journal,
    ) -> Result<std::path::PathBuf, String> {
        let version = journal
            .publication_version
            .ok_or("dictation publication is not frozen")?;
        Ok(self.directory.join(format!("{version:020}.json")))
    }
    pub fn freeze(&mut self, journal: &mut crate::model::dictation::Journal) -> Result<(), String> {
        if journal.publication_version.is_none() {
            journal.publication_version = Some(next_version(&self.directory)?);
            self.save(journal)?;
        }
        Ok(())
    }
    pub fn vault(&self) -> &crate::notes::Vault {
        &self.vault
    }

    pub fn check(&self) -> Result<(), String> {
        self.vault.scoped_document(self.document).map_err(error)?;
        let workspace = self.vault.open_workspace_handle().map_err(error)?;
        let _guard = workspace
            .eligibility_guard(self.generation)
            .map_err(error)?;
        session_directory(&self.vault, self.document, &self.session, false)?;
        Ok(())
    }

    /// Hold the barrier guard until the recording file has actually opened.
    /// A returned input error is a failed start, not an uncertain interruption.
    pub fn start_recording(
        &mut self,
        journal: &mut super::Journal,
    ) -> Result<(crate::model::audio::Recording, crate::model::audio::Stream), String> {
        self.start_with(journal, crate::model::audio::Recording::start_streaming)
    }

    fn start_with<T>(
        &mut self,
        journal: &mut super::Journal,
        open: impl FnOnce(std::path::PathBuf) -> Result<T, String>,
    ) -> Result<T, String> {
        self.check_journal(journal)?;
        if journal.lifecycle != super::Lifecycle::Starting {
            return Err("dictation is not awaiting a new microphone".to_owned());
        }
        self.check()?;
        let workspace = self.vault.open_workspace_handle().map_err(error)?;
        let guard = workspace
            .eligibility_guard(self.generation)
            .map_err(error)?;
        let path = self.audio_path();
        if path.try_exists().map_err(error)? {
            return Err("this session already has capture bytes; recover them instead".to_owned());
        }
        let result = open(path);
        drop(guard);
        match result {
            Ok(input) => Ok(input),
            Err(reason) => {
                journal.fence(super::Lifecycle::Failed, reason.as_str());
                journal.original_unavailable_reason = Some("microphone did not open".to_owned());
                self.save(journal).map_err(|error| {
                    format!("{reason}; could not record the dictation failure: {error}")
                })?;
                self.discard_audio().map_err(|error| {
                    format!("{reason}; incomplete capture cleanup failed: {error}")
                })?;
                Err(reason)
            }
        }
    }

    fn check_journal(&self, journal: &super::Journal) -> Result<(), String> {
        journal.validate()?;
        if journal.session_id != self.session
            || journal.generation != self.generation
            || journal.target_document != self.document.to_hex()
            || journal.target_scope != self.vault.scope().to_string()
        {
            return Err("dictation journal identity changed".to_owned());
        }
        Ok(())
    }

    /// Persist a new immutable version before removing this owner's old one.
    /// A lost response leaves at worst two discoverable valid versions.
    pub fn save(&mut self, journal: &crate::model::dictation::Journal) -> Result<(), String> {
        self.check_journal(journal)?;
        let workspace = self.vault.open_workspace_handle().map_err(error)?;
        let _guard = workspace
            .eligibility_guard(self.generation)
            .map_err(error)?;
        session_directory(&self.vault, self.document, &self.session, false)?;
        let bytes = serde_json::to_vec(journal).map_err(error)?;
        if bytes.len() > super::MAX_JOURNAL_BYTES {
            return Err("dictation journal reached its byte bound".to_owned());
        }
        // An interrupted flushed temporary is preserved, not overwritten or
        // mistaken for a final. Continue above every inventoried artifact.
        let next = next_version(&self.directory)?;
        let temp = self.directory.join(format!("{next:020}.tmp"));
        let final_path = self.directory.join(format!("{next:020}.json"));
        let mut file = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)
            .map_err(error)?;
        file.write_all(&bytes).map_err(error)?;
        file.sync_all().map_err(error)?;
        // A final is never replaced; hard-link publishes with no-clobber semantics.
        std::fs::hard_link(&temp, &final_path).map_err(error)?;
        crate::model::drafts::flush_directory(&self.directory).map_err(error)?;
        let previous = self.journal_path();
        let previous_version = self.version;
        self.version = next;
        std::fs::remove_file(temp).map_err(error)?;
        if previous_version > 0 && journal.publication_version != Some(previous_version) {
            match std::fs::remove_file(previous) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(error(e)),
            }
        }
        crate::model::drafts::flush_directory(&self.directory).map_err(error)
    }

    pub fn audio_bytes(&self) -> Result<Vec<u8>, String> {
        self.check()?;
        let workspace = self.vault.open_workspace_handle().map_err(error)?;
        let _guard = workspace
            .eligibility_guard(self.generation)
            .map_err(error)?;
        let bytes = bounded_file(
            &self.audio_path(),
            crate::model::audio::MAX_AUDIO_BYTES as u64,
        )?;
        crate::model::audio::recovered_wav(bytes)
            .ok_or("capture has no whole audio frame".to_owned())
    }

    /// Only this session's exact managed file is removed, never a tree.
    pub fn discard_audio(&self) -> Result<(), String> {
        // Do not follow a replaced parent directory during a cleanup failure.
        if !self.directory.try_exists().map_err(error)? {
            return Ok(());
        }
        session_directory(&self.vault, self.document, &self.session, false)?;
        let path = self.audio_path();
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && !metadata.file_type().is_symlink() => {
                std::fs::remove_file(path).map_err(error)?;
                crate::model::drafts::flush_directory(&self.directory).map_err(error)
            }
            Ok(_) => Err("dictation capture is not a regular owned file".to_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(error(e)),
        }
    }
}

pub fn discover(
    vault: &crate::notes::Vault,
    document: mneme_core::RecordId,
) -> Result<Vec<Recovered>, String> {
    vault.scoped_document(document).map_err(error)?;
    let path = vault.root().join(DIRECTORY).join(document.to_hex());
    let safe = crate::model::views::persistence::DraftStore::new(vault.root());
    let Some(path) = safe.safe_directory(&path, false).map_err(error)? else {
        return Ok(Vec::new());
    };
    let workspace = vault.open_workspace_handle().map_err(error)?;
    let generation = workspace.eligibility_generation().map_err(error)?;
    let _guard = workspace.eligibility_guard(generation).map_err(error)?;
    let mut found = Vec::with_capacity(super::MAX_SESSIONS);
    for (count, entry) in std::fs::read_dir(path).map_err(error)?.enumerate() {
        if count >= super::MAX_SESSIONS {
            return Err("dictation session inventory exceeds its bound".to_owned());
        }
        let entry = entry.map_err(error)?;
        let session = entry.file_name().to_string_lossy().into_owned();
        let directory = session_directory(vault, document, &session, false)?;
        let (_, journal) = latest(&directory)?;
        if journal.target_scope != vault.scope().to_string()
            || journal.target_document != document.to_hex()
            || journal.session_id != session
        {
            return Err("dictation journal target mismatch".to_owned());
        }
        if journal.generation == generation {
            found.push(Recovered { session, journal });
        }
    }
    found.sort_by(|a, b| a.session.cmp(&b.session));
    Ok(found)
}

fn session_directory(
    vault: &crate::notes::Vault,
    document: mneme_core::RecordId,
    session: &str,
    create: bool,
) -> Result<std::path::PathBuf, String> {
    if !super::valid_session_id(session) {
        return Err("invalid dictation session identity".to_owned());
    }
    let path = vault
        .root()
        .join(DIRECTORY)
        .join(document.to_hex())
        .join(session);
    crate::model::views::persistence::DraftStore::new(vault.root())
        .safe_directory(&path, create)
        .map_err(error)?
        .ok_or("dictation session no longer exists".to_owned())
}

pub fn bounded_file(path: &std::path::Path, bound: u64) -> Result<Vec<u8>, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(error)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > bound {
        return Err("dictation artifact is not a bounded regular file".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(error)?
        .take(bound.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(error)?;
    if bytes.len() as u64 > bound {
        return Err("dictation artifact grew beyond its bound".to_owned());
    }
    Ok(bytes)
}

fn latest(directory: &std::path::Path) -> Result<(u64, crate::model::dictation::Journal), String> {
    let mut latest = None;
    for (count, entry) in std::fs::read_dir(directory).map_err(error)?.enumerate() {
        if count > 256 {
            return Err("dictation journal inventory exceeds its bound".to_owned());
        }
        let entry = entry.map_err(error)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((version, kind)) = crate::model::drafts::parse_session_artifact(&name) else {
            if name == ".owner.lock" {
                continue;
            }
            return Err("unknown dictation session artifact".to_owned());
        };
        if kind != crate::model::views::persistence::DraftArtifact::Final {
            continue;
        }
        if latest.as_ref().is_none_or(|(old, _)| version > *old) {
            let bytes = bounded_file(&entry.path(), super::MAX_JOURNAL_BYTES as u64)?;
            let journal: crate::model::dictation::Journal =
                serde_json::from_slice(&bytes).map_err(error)?;
            journal.validate()?;
            latest = Some((version, journal));
        }
    }
    latest.ok_or("dictation has no durable journal; interrupted temporary is preserved".to_owned())
}

fn next_version(directory: &std::path::Path) -> Result<u64, String> {
    let mut maximum = 0_u64;
    for (count, entry) in std::fs::read_dir(directory).map_err(error)?.enumerate() {
        if count >= 256 {
            return Err("dictation journal inventory exceeds its bound".to_owned());
        }
        let name = entry.map_err(error)?.file_name();
        let name = name.to_string_lossy();
        if name == ".owner.lock" {
            continue;
        }
        let (version, _) = crate::model::drafts::parse_session_artifact(&name)
            .ok_or("unknown dictation session artifact")?;
        maximum = maximum.max(version);
    }
    maximum
        .checked_add(1)
        .ok_or("dictation journal version exhausted".to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn refused_microphone_is_discoverable_as_failed_without_audio() -> Result<(), String> {
        let temp = tempfile::tempdir().map_err(super::error)?;
        let _workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .map_err(super::error)?;
        let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "input")
            .map_err(super::error)?;
        let vault = crate::notes::Vault::open(temp.path(), "open-refusal", scope);
        let document = vault
            .create_note("Input refusal", mneme_notes::Format::Markdown)
            .map_err(super::error)?;
        let controller = vault.open_note(document).map_err(super::error)?;
        let (mut store, mut journal) = super::Store::create(
            &vault,
            &controller,
            super::super::Retention::NonRetained,
            String::new(),
        )?;
        let reason = "the input stopped before opening its capture";
        let refused = store.start_with(&mut journal, |path| {
            std::fs::write(path, b"incomplete header").map_err(super::error)?;
            Err::<(), String>(reason.to_owned())
        });
        assert_eq!(refused, Err(reason.to_owned()));
        let audio = store.audio_path();
        drop(store);
        let sessions = super::discover(&vault, document)?;
        let [session] = sessions.as_slice() else {
            return Err("expected one durable session".to_owned());
        };
        assert_eq!(session.journal.lifecycle, super::super::Lifecycle::Failed);
        assert_eq!(session.journal.last_error.as_deref(), Some(reason));
        assert!(!session.journal.original_available);
        assert!(!audio.try_exists().map_err(super::error)?);
        Ok(())
    }
}
