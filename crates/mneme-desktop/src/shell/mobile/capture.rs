//! App-owned capture journal. Platform callbacks can finalize only their own
//! capture; saving is independent of recognition and retry preserves identity.

use std::io::{Read, Write};

const JOURNAL_LIMIT: u64 = 16 * 1024;
const CAPTURE_LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Record,
    Pick,
    Camera,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Waiting,
    Recording,
    Uncertain,
    Finalized,
    Interrupted,
    Denied,
    Cancelled,
    Failed,
    Saved,
    Discarded,
}

/// One durable journal record. The name says what the record is, not which
/// module stores it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JournalEntry {
    pub version: u32,
    pub id: String,
    pub folder: std::path::PathBuf,
    pub workspace: std::path::PathBuf,
    pub scope: String,
    pub title: String,
    pub kind: Kind,
    pub phase: Phase,
    pub created_ms: u64,
    pub detail: String,
    pub pages: u32,
    pub document: Option<String>,
    pub source: Option<String>,
    pub revision: Option<String>,
    pub original_sha256: Option<String>,
}

impl JournalEntry {
    pub fn recoverable(&self) -> bool {
        matches!(
            self.phase,
            Phase::Finalized | Phase::Interrupted | Phase::Failed
        )
    }
}

/// Native event payloads are data, not authorization or filesystem paths.
/// A native event that omits its detail text reports an empty detail, written
/// out here rather than inheriting a foreign default.
const fn no_detail() -> String {
    String::new()
}

/// A native event that omits a page count reports no pages.
const fn no_pages() -> u32 {
    0
}

/// The staged file name for a captured photo or a picked original.
fn original_name(is_captured: bool) -> &'static str {
    if is_captured {
        "phone-camera.jpg"
    } else {
        "phone-picker"
    }
}

/// The acquisition origin of a staged audio original.
fn audio_origin(capture: &JournalEntry) -> crate::model::media::intake::AudioOrigin {
    if capture.kind == Kind::Record {
        crate::model::media::intake::AudioOrigin::Recording
    } else {
        crate::model::media::intake::AudioOrigin::File {
            name: "phone-picker".to_owned(),
        }
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeEvent {
    pub id: String,
    pub state: String,
    #[serde(default = "no_detail")]
    pub detail: String,
    #[serde(default = "no_pages")]
    pub pages: u32,
    pub page: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Store {
    root: std::path::PathBuf,
}

impl Store {
    pub fn new(root: std::path::PathBuf) -> Self {
        Self { root }
    }
    pub fn root(&self) -> &std::path::Path {
        &self.root
    }
    pub fn directory(&self, id: &str) -> Result<std::path::PathBuf, String> {
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err("invalid capture identity".to_owned());
        }
        Ok(self.root.join(id))
    }
    pub fn original(&self, id: &str) -> Result<std::path::PathBuf, String> {
        Ok(self.directory(id)?.join("original"))
    }

    #[allow(unknown_lints, ambient_clock)] // recorded capture time, never an identity
    pub fn begin(
        &self,
        folder: &std::path::Path,
        workspace: &std::path::Path,
        scope: &str,
        title: &str,
        kind: Kind,
    ) -> Result<JournalEntry, String> {
        private_directory(&self.root)?;
        if self.all()?.len() >= CAPTURE_LIMIT {
            return Err("128 captures retained in recovery; discard or save one first".to_owned());
        }
        let id = mneme_store::payload::random_hex(16).map_err(|e| e.to_string())?;
        let directory = self.directory(&id)?;
        let created_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())
            .and_then(|d| u64::try_from(d.as_millis()).map_err(|e| e.to_string()))?;
        let title = if title.trim().is_empty() {
            format!("Phone capture {created_ms}")
        } else {
            title.trim().to_owned()
        };
        let title = crate::notes::validate_title(&title).map_err(|e| e.to_string())?;
        std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
        private_directory(&directory)?;
        let capture = JournalEntry {
            version: 1,
            id,
            folder: folder.to_owned(),
            workspace: workspace.to_owned(),
            scope: scope.to_owned(),
            title,
            kind,
            phase: Phase::Waiting,
            created_ms,
            detail: "Waiting for Android".to_owned(),
            pages: 0,
            document: None,
            source: None,
            revision: None,
            original_sha256: None,
        };
        self.write(&capture)?;
        Ok(capture)
    }

    pub fn request(&self, capture: &JournalEntry) -> Result<String, String> {
        Ok(serde_json::json!({"op":capture.kind,"id":capture.id,"path":self.original(&capture.id)?}).to_string())
    }

    pub fn all(&self) -> Result<Vec<JournalEntry>, String> {
        let entries = match std::fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("cannot list capture recovery: {e}")),
        };
        let mut records = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| e.to_string())?;
            let id = entry.file_name().to_string_lossy().into_owned();
            // view caches are not capture journals.
            if id == "views" {
                continue;
            }
            if records.len() >= CAPTURE_LIMIT {
                return Err("capture recovery inventory exceeds 128 entries".to_owned());
            }
            let path = self.directory(&id)?;
            if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
                return Err("capture directory is not a real directory".to_owned());
            }
            let capture: JournalEntry =
                serde_json::from_slice(&bounded_file(&path.join("capture.json"), JOURNAL_LIMIT)?)
                    .map_err(|e| format!("cannot decode capture {id}: {e}"))?;
            if capture.id != id || capture.version != 1 {
                return Err("capture journal identity/version mismatch".to_owned());
            }
            records.push(capture);
        }
        records.sort_by_key(|c| c.created_ms);
        Ok(records)
    }

    /// Results are durable even if the activity returned while winit had no surface.
    pub fn refresh(&self, captures: &mut [JournalEntry]) -> Result<(), String> {
        for capture in captures {
            if matches!(capture.phase, Phase::Saved | Phase::Discarded) {
                continue;
            }
            let path = self.directory(&capture.id)?.join("result.json");
            if path.exists() {
                let event: NativeEvent =
                    serde_json::from_slice(&bounded_file(&path, JOURNAL_LIMIT)?)
                        .map_err(|e| e.to_string())?;
                self.apply(capture, &event)?;
                remove_if_present(&path)?;
            }
        }
        Ok(())
    }

    pub fn apply(&self, capture: &mut JournalEntry, event: &NativeEvent) -> Result<(), String> {
        if event.id != capture.id {
            return Err("delayed callback belongs to another capture".to_owned());
        }
        if matches!(
            capture.phase,
            Phase::Finalized
                | Phase::Denied
                | Phase::Cancelled
                | Phase::Failed
                | Phase::Saved
                | Phase::Discarded
        ) {
            return Ok(());
        }
        if event.state == "recording" && capture.phase != Phase::Waiting {
            return Ok(());
        }
        if event.pages > 32 || (capture.kind == Kind::Record && event.pages != 0) {
            return Err("native capture page count is outside the admitted extent".to_owned());
        }
        if event.sha256.as_ref().is_some_and(|digest| {
            digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }) {
            return Err("native original digest is malformed".to_owned());
        }
        capture.phase = match event.state.as_str() {
            "recording" => Phase::Recording,
            "finalized" => Phase::Finalized,
            "interrupted" => Phase::Interrupted,
            "denied" => Phase::Denied,
            "cancelled" => Phase::Cancelled,
            "failed" => Phase::Failed,
            _ => return Ok(()),
        };
        capture.detail = event.detail.clone();
        capture.pages = event.pages;
        if let Some(digest) = &event.sha256 {
            capture.original_sha256 = Some(digest.clone());
        }
        self.write(capture)
    }

    /// Explicit Recover may use an interrupted WAV's whole frames. No bytes,
    /// denied access or an unknown result is never a successfully saved capture.
    pub fn admit(
        &self,
        capture: &mut JournalEntry,
        vault: &crate::notes::Vault,
    ) -> Result<mneme_core::RecordId, String> {
        if capture.workspace != vault.root() || capture.scope != vault.scope().to_string() {
            return Err("capture belongs to a different vault or scope".to_owned());
        }
        if capture.phase == Phase::Saved {
            return self.admitted_identity(capture);
        }
        if !capture.recoverable() {
            return Err("capture has not finalized; no original was admitted".to_owned());
        }
        let bytes = bounded_file(
            &self.original(&capture.id)?,
            crate::model::audio::MAX_AUDIO_FILE_BYTES,
        )?;
        let bytes = self.verified_original(capture, bytes)?;
        let (document, pin) = self.import_original(capture, vault, &bytes)?;
        self.persist_capture_metadata(capture, vault, document)?;
        capture.phase = Phase::Saved;
        capture.document = Some(document.to_hex());
        capture.source = Some(pin.source().to_hex());
        capture.revision = Some(pin.revision().to_hex());
        capture.detail =
            "Original saved; recognition pending until a configured local/peer worker processes it"
                .to_owned();
        self.write(capture)?;
        // Do not leave a second unmanaged original after admission. A crash here
        // is retried from the Saved journal, never by creating a second note.
        self.release_saved(capture)?;
        Ok(document)
    }

    /// A journal that already admitted its original answers with that note
    /// identity after finishing its staging cleanup.
    fn admitted_identity(&self, capture: &JournalEntry) -> Result<mneme_core::RecordId, String> {
        let document = capture
            .document
            .as_deref()
            .ok_or("saved capture has no note identity")?;
        let document = mneme_core::RecordId::from_hex(document).map_err(|e| e.to_string())?;
        self.release_saved(capture)?;
        Ok(document)
    }

    /// The staged original must be exactly what the platform finalized: a PDF
    /// needs its native page-count receipt, and a recording needs whole frames.
    fn verified_original(&self, capture: &JournalEntry, bytes: Vec<u8>) -> Result<Vec<u8>, String> {
        if bytes.starts_with(b"%PDF-") && (capture.pages == 0 || capture.original_sha256.is_none())
        {
            return Err("PDF recovery needs a native page-count receipt bound to these exact bytes; pick this PDF again rather than guessing its extent".to_owned());
        }
        if let Some(expected) = &capture.original_sha256 {
            use sha2::Digest;
            let actual = format!("{:x}", sha2::Sha256::digest(&bytes));
            if &actual != expected {
                return Err("staged original changed after native finalization; refusing mismatched page/audio metadata".to_owned());
            }
        }
        if capture.kind != Kind::Record {
            return Ok(bytes);
        }
        crate::model::audio::recovered_wav(bytes)
            .ok_or_else(|| "recording has no complete PCM frame".to_owned())
    }

    /// Audio takes the owned audio intake; everything else takes bounded pages
    /// with the native page-count receipt the platform reported.
    fn import_original(
        &self,
        capture: &JournalEntry,
        vault: &crate::notes::Vault,
        bytes: &[u8],
    ) -> Result<(mneme_core::RecordId, mneme_core::SourcePin), String> {
        if crate::model::audio::sniff(bytes).is_some() {
            return self.import_audio_original(capture, vault, bytes);
        }
        self.import_pages_original(capture, vault, bytes)
    }

    /// Admit a staged audio original under the journal's owned identity.
    fn import_audio_original(
        &self,
        capture: &JournalEntry,
        vault: &crate::notes::Vault,
        bytes: &[u8],
    ) -> Result<(mneme_core::RecordId, mneme_core::SourcePin), String> {
        let origin = audio_origin(capture);
        let imported = vault
            .import_audio_owned(
                bytes,
                crate::model::media::intake::OwnedAudio {
                    title: &capture.title,
                    key: &capture.id,
                },
                &origin,
            )
            .map_err(|e| e.to_string())?;
        Ok((imported.document, imported.capture))
    }

    /// Admit a staged page original with the platform's page-count receipt.
    fn import_pages_original(
        &self,
        capture: &JournalEntry,
        vault: &crate::notes::Vault,
        bytes: &[u8],
    ) -> Result<(mneme_core::RecordId, mneme_core::SourcePin), String> {
        let pages = (capture.pages > 0).then_some(capture.pages);
        let is_captured = capture.kind == Kind::Camera;
        let name = original_name(is_captured);
        let imported = vault
            .import_pages_owned(&crate::model::media::pages::Owned {
                bytes,
                title: &capture.title,
                name,
                native_page_count: pages,
                key: &capture.id,
                is_captured,
            })
            .map_err(|e| e.to_string())?;
        Ok((imported.document, imported.capture))
    }

    pub(super) fn release_saved(&self, capture: &JournalEntry) -> Result<(), String> {
        if capture.phase != Phase::Saved {
            return Err("cannot release an unsaved capture".to_owned());
        }
        let directory = self.directory(&capture.id)?;
        match std::fs::remove_dir_all(&directory) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("saved capture staging cleanup failed: {e}")),
        }
    }

    fn persist_capture_metadata(
        &self,
        capture: &JournalEntry,
        vault: &crate::notes::Vault,
        document: mneme_core::RecordId,
    ) -> Result<(), String> {
        let mut controller = vault.open_note(document).map_err(|e| e.to_string())?;
        let marker = format!("<!-- mneme-phone-capture:{} -->", capture.id);
        if controller.state().source.contains(&marker) {
            return Ok(());
        }
        if controller.state().draft.is_some() {
            return Err("Original admitted; capture metadata waits because the note has a recoverable draft. Resolve it, then retry this same capture.".to_owned());
        }
        let metadata = serde_json::json!({"capture-id":capture.id,"recorded-at-unix-ms":capture.created_ms,"platform":"android-native-activity","intake":capture.kind,"interrupted":capture.phase == Phase::Interrupted,"native-detail":capture.detail,"original-sha256":capture.original_sha256});
        let metadata = serde_json::to_string_pretty(&metadata).map_err(|e| e.to_string())?;
        let source = format!(
            "{}\n\n## Phone capture metadata\n\n```json\n{metadata}\n```\n{marker}\n",
            controller.state().source
        );
        controller.set_draft(source).map_err(|e| e.to_string())?;
        controller
            .save_draft()
            .map_err(|e| format!("Original admitted; capture metadata was not committed: {e}"))?;
        Ok(())
    }

    pub fn discard(&self, capture: &mut JournalEntry) -> Result<(), String> {
        if matches!(
            capture.phase,
            Phase::Waiting | Phase::Recording | Phase::Uncertain
        ) {
            return Err("stop the platform capture before discarding".to_owned());
        }
        if capture.phase == Phase::Saved {
            return Err("saved originals must be forgotten through the workspace".to_owned());
        }
        capture.phase = Phase::Discarded;
        self.write(capture)?; // the fence is durable before removing payloads
        for name in ["original", "original.part", "result.json", "result.tmp"] {
            remove_if_present(&self.directory(&capture.id)?.join(name))?;
        }
        std::fs::remove_dir_all(self.directory(&capture.id)?).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn write(&self, capture: &JournalEntry) -> Result<(), String> {
        let directory = self.directory(&capture.id)?;
        let bytes = serde_json::to_vec(capture).map_err(|e| e.to_string())?;
        write_private(&directory.join("capture.tmp"), &bytes)?;
        std::fs::rename(
            directory.join("capture.tmp"),
            directory.join("capture.json"),
        )
        .map_err(|e| e.to_string())?;
        std::fs::File::open(directory)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())
    }
}

pub(super) fn private_directory(path: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    if !std::fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .is_dir()
    {
        return Err("private media directory is a link or file".to_owned());
    }
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .map_err(|e| e.to_string())?;
    Ok(())
}
pub(super) fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(|e| e.to_string())?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| e.to_string())
}
pub(super) fn bounded_file(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, String> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err("media file is not a bounded regular file".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > limit) {
        return Err("media file grew beyond its bound".to_owned());
    }
    Ok(bytes)
}
fn remove_if_present(path: &std::path::Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    struct Fixture {
        _temp: tempfile::TempDir,
        folder: std::path::PathBuf,
        store: Store,
        vault: crate::notes::Vault,
    }
    fn fixture() -> Fixture {
        let temp = tempfile::tempdir().expect("fixture");
        let folder = temp.path().join("folder");
        std::fs::create_dir(&folder).expect("folder");
        let workspace = temp.path().join("private/workspace");
        let scope =
            mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "default").expect("scope");
        let vault = crate::notes::Vault::ensure_external_folder(
            &workspace,
            &folder,
            "phone-fixture",
            scope,
        )
        .expect("vault");
        let store = Store::new(temp.path().join("private/captures"));
        Fixture {
            _temp: temp,
            folder,
            store,
            vault,
        }
    }
    fn begin_journal(f: &Fixture) -> JournalEntry {
        f.store
            .begin(
                &f.folder,
                f.vault.root(),
                &f.vault.scope().to_string(),
                "Fixture memo",
                Kind::Record,
            )
            .expect("capture")
    }
    fn pcm(frames: usize, extra_byte: bool) -> Vec<u8> {
        let mut bytes = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\x3e\0\0\0\x7d\0\0\x02\0\x10\0data\0\0\0\0".to_vec();
        for frame in 0..frames {
            bytes.extend_from_slice(
                &(i16::try_from(frame % 1000).expect("sample") - 500).to_le_bytes(),
            );
        }
        if extra_byte {
            bytes.push(127);
        }
        bytes
    }
    fn event(id: &str, state: &str) -> NativeEvent {
        serde_json::from_value(serde_json::json!({"id":id,"state":state,"detail":"fixture"}))
            .expect("event")
    }

    #[test]
    fn denial_never_admits_a_leftover_file() {
        let f = fixture();
        let mut item = begin_journal(&f);
        std::fs::write(f.store.original(&item.id).expect("path"), pcm(1600, false))
            .expect("leftover");
        let denied = event(&item.id, "denied");
        f.store.apply(&mut item, &denied).expect("denial");
        assert!(f.store.admit(&mut item, &f.vault).is_err());
        assert_eq!(f.vault.notes().expect("notes").total, 0);
        assert_eq!(item.phase, Phase::Denied);
    }

    #[test]
    fn a_callback_cannot_finalize_another_entry_or_revive_a_discard() {
        let f = fixture();
        let mut item = begin_journal(&f);
        assert!(
            f.store
                .apply(
                    &mut item,
                    &event("00000000000000000000000000000000", "finalized")
                )
                .is_err()
        );
        assert_eq!(item.phase, Phase::Waiting);
        let finalized = event(&item.id, "finalized");
        f.store.apply(&mut item, &finalized).expect("finalized");
        f.store.discard(&mut item).expect("discard");
        f.store
            .apply(&mut item, &finalized)
            .expect("late event suppressed");
        assert_eq!(item.phase, Phase::Discarded);
        assert!(!f.store.directory(&item.id).expect("path").exists());
        assert!(f.store.admit(&mut item, &f.vault).is_err());
    }

    #[test]
    fn interrupted_recording_recovers_whole_frames_and_the_same_core_admission() {
        let f = fixture();
        let mut item = begin_journal(&f);
        item.phase = Phase::Interrupted;
        let raw = pcm(1600, true);
        std::fs::write(f.store.original(&item.id).expect("path"), &raw).expect("partial WAV");
        let recovered = crate::model::audio::recovered_wav(raw).expect("whole frames");
        // The core saved the original and note, then the process died before
        // the phone journal received that completion. Recovery must reuse both.
        let first = f
            .vault
            .import_audio_owned(
                &recovered,
                crate::model::media::intake::OwnedAudio {
                    title: &item.title,
                    key: &item.id,
                },
                &crate::model::media::intake::AudioOrigin::Recording,
            )
            .expect("first admission");
        let document = f.store.admit(&mut item, &f.vault).expect("recover");
        assert_eq!(document, first.document);
        assert_eq!(f.vault.notes().expect("notes").total, 1);
        assert_eq!(
            f.vault.audio_bytes(first.capture).expect("retained"),
            recovered
        );
        let note = f.vault.open_note(document).expect("note");
        assert!(note.state().source.contains("\"interrupted\": true"));
        assert_eq!(
            f.store.admit(&mut item, &f.vault).expect("saved replay"),
            document
        );
        assert!(f.store.all().expect("staging released").is_empty());
    }

    #[test]
    fn missing_audio_frames_and_a_wrong_scope_cannot_be_admitted() {
        let f = fixture();
        let mut item = begin_journal(&f);
        item.phase = Phase::Interrupted;
        std::fs::write(f.store.original(&item.id).expect("path"), pcm(0, true)).expect("no frames");
        assert!(f.store.admit(&mut item, &f.vault).is_err());
        std::fs::write(f.store.original(&item.id).expect("path"), pcm(1600, false)).expect("sound");
        item.scope = "user:other".to_owned();
        assert!(f.store.admit(&mut item, &f.vault).is_err());
        assert_eq!(f.vault.notes().expect("notes").total, 0);
    }

    #[test]
    fn changed_original_cannot_reuse_native_page_or_audio_facts() {
        use sha2::Digest;
        let f = fixture();
        let mut item = begin_journal(&f);
        item.phase = Phase::Finalized;
        let mut raw = pcm(1600, false);
        item.original_sha256 = Some(format!("{:x}", sha2::Sha256::digest(&raw)));
        raw[44] ^= 1;
        std::fs::write(f.store.original(&item.id).expect("path"), raw).expect("changed input");
        assert!(
            f.store
                .admit(&mut item, &f.vault)
                .expect_err("mismatch")
                .contains("changed")
        );
        assert_eq!(f.vault.notes().expect("notes").total, 0);
    }

    #[test]
    fn durable_result_is_consumed_by_its_own_journal_without_a_live_callback() {
        let f = fixture();
        let item = begin_journal(&f);
        let result =
            serde_json::json!({"id":item.id,"state":"interrupted","detail":"process lost"});
        std::fs::write(
            f.store
                .directory(&item.id)
                .expect("directory")
                .join("result.json"),
            result.to_string(),
        )
        .expect("durable result");
        let mut reopened = f.store.all().expect("reopen journal");
        f.store.refresh(&mut reopened).expect("refresh");
        assert_eq!(reopened[0].phase, Phase::Interrupted);
        assert!(
            !f.store
                .directory(&item.id)
                .expect("directory")
                .join("result.json")
                .exists()
        );
        assert_eq!(f.vault.notes().expect("notes").total, 0);
    }

    #[test]
    fn pdf_page_count_is_not_trusted_without_an_exact_original_receipt() {
        let f = fixture();
        let mut item = f
            .store
            .begin(
                &f.folder,
                f.vault.root(),
                &f.vault.scope().to_string(),
                "Scanned page",
                Kind::Pick,
            )
            .expect("capture");
        item.phase = Phase::Interrupted;
        item.pages = 2;
        std::fs::write(
            f.store.original(&item.id).expect("path"),
            b"%PDF-1.7\ntruncated input",
        )
        .expect("partial PDF");
        assert!(
            f.store
                .admit(&mut item, &f.vault)
                .expect_err("no native byte binding")
                .contains("page-count receipt")
        );
        assert_eq!(f.vault.notes().expect("notes").total, 0);
    }
}
