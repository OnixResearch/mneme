//! Platform-independent Android media bridge protocol, capture custody state
//! machine, `CaptureProvider` path containment, `PcmPlayback` inward frame
//! slicing/downmixing, and PDF `MediaBox`/`CropBox`/rotation coordinate mapping.
//!
//! Every rule here mirrors the Java bridge (`MnemeActivity`, `CaptureProvider`,
//! `PcmPlayback`) and the Rust consumer (`mneme_desktop::shell::mobile`) so
//! state transitions, fencing invariants, audio boundaries, and PDF box
//! geometry can be exhaustively verified on host.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Maximum original payload size accepted by picker, camera, and recording
/// (mirrors `MnemeActivity.MAX_BYTES`).
pub const MAX_MEDIA_BYTES: u64 = 256 * 1024 * 1024;

/// Maximum playback interval upper bound: four hours in microseconds
/// (mirrors `PcmPlayback`).
pub const MAX_PLAYBACK_US: u64 = 14_400_000_000;

/// Maximum PCM sample rate admitted by `PcmPlayback`.
pub const MAX_AUDIO_SAMPLE_RATE: u32 = 384_000;

/// Maximum admitted PCM channel count (`1..=8`).
pub const MAX_AUDIO_CHANNELS: u16 = 8;

/// Maximum admitted PDF page count (`1..=32`).
pub const MAX_PDF_PAGES: u32 = 32;

/// Maximum longest-side pixel dimension for Android `PdfRenderer` page renders.
pub const MAX_PDF_RENDER_SIDE: u32 = 2048;

/// Maximum queued media events in `MnemeActivity.events` and per `mediaPoll`.
pub const MEDIA_EVENT_QUEUE_BOUND: usize = 128;
pub const MEDIA_POLL_BATCH_LIMIT: usize = 32;

/// Request-code range persisted by `MnemeActivity.nextRequest()`.
pub const REQUEST_CODE_START: i32 = 8000;
pub const REQUEST_CODE_LIMIT: i32 = 65_000;

/// Validate a 32-lowercase-hex capture identity (matching `CaptureProvider` and
/// `shell::mobile::capture::Store`).
pub fn is_valid_capture_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Validate that `candidate` is strictly contained within
/// `<files_dir>/workspaces/phone-media/` after canonicalization, rejecting
/// `..` traversal and symlink escapes while tolerating OS-level canonical
/// prefixes on `files_dir` (matching `MnemeActivity.owned()`).
pub fn validate_owned_media_path(files_dir: &Path, candidate: &Path) -> Result<PathBuf, String> {
    let root = files_dir.join("workspaces/phone-media");
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("cannot canonicalize app-owned media root: {error}"))?;
    let canonical_candidate = canonicalize_allowing_missing_leaf(candidate)?;
    if !canonical_candidate.starts_with(&canonical_root) || canonical_candidate == canonical_root {
        return Err("media path is not app-owned".to_owned());
    }
    Ok(canonical_candidate)
}

/// Validate one delegated camera URI target under `CaptureProvider.openFile`:
/// write-only mode (`w|wt|rw|rwt`), valid 32-hex capture id, existing owned
/// `capture.json`, and canonical containment without directory/file symlinks.
pub fn validate_camera_provider_open(
    files_dir: &Path,
    capture_id: &str,
    mode: &str,
) -> Result<PathBuf, String> {
    if !matches!(mode, "w" | "wt" | "rw" | "rwt") {
        return Err("camera output is a write-only grant, not a media reader".to_owned());
    }
    if !is_valid_capture_id(capture_id) {
        return Err("invalid capture identity".to_owned());
    }
    let root = files_dir
        .join("workspaces/phone-media")
        .canonicalize()
        .map_err(|error| format!("capture root unavailable: {error}"))?;
    let expected_dir = root.join(capture_id);
    let actual_dir = files_dir.join("workspaces/phone-media").join(capture_id);
    if !actual_dir.join("capture.json").is_file() {
        return Err("capture is not owned".to_owned());
    }
    let canonical_dir = actual_dir
        .canonicalize()
        .map_err(|error| format!("capture directory unavailable: {error}"))?;
    if canonical_dir != expected_dir {
        return Err("capture directory is a link".to_owned());
    }
    let output = actual_dir.join("original");
    let canonical_out = canonicalize_allowing_missing_leaf(&output)?;
    let expected_out = expected_dir.join("original");
    if canonical_out != expected_out {
        return Err("camera output is a link".to_owned());
    }
    Ok(output)
}

fn canonicalize_allowing_missing_leaf(path: &Path) -> Result<PathBuf, String> {
    if path.exists() {
        return path
            .canonicalize()
            .map_err(|error| format!("cannot canonicalize media path: {error}"));
    }
    let parent = path
        .parent()
        .ok_or_else(|| "media path has no parent directory".to_owned())?;
    let file_name = path
        .file_name()
        .ok_or_else(|| "media path has no file name".to_owned())?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| format!("cannot canonicalize media parent: {error}"))?;
    Ok(canonical_parent.join(file_name))
}

/// Lowercase hex SHA-256 matching `MnemeActivity.terminal()`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Native media request JSON sent from Rust to `MnemeActivity.mediaRequest`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op")]
pub enum MediaRequest {
    #[serde(rename = "record")]
    Record { id: String, path: PathBuf },
    #[serde(rename = "stop-recording")]
    StopRecording { id: String },
    #[serde(rename = "pick")]
    Pick { id: String, path: PathBuf },
    #[serde(rename = "camera")]
    Camera { id: String, path: PathBuf },
    #[serde(rename = "abandon")]
    Abandon { id: String },
    #[serde(rename = "play")]
    Play {
        id: String,
        path: PathBuf,
        #[serde(rename = "startUs")]
        start_us: u64,
        #[serde(rename = "endUs")]
        end_us: u64,
    },
    #[serde(rename = "stop-playback")]
    StopPlayback,
    #[serde(rename = "page")]
    Page {
        id: String,
        path: PathBuf,
        output: PathBuf,
        page: u32,
    },
}

/// Native media event JSON polled from `MnemeActivity.mediaPoll()` and written
/// durably to `result.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaEvent {
    pub id: String,
    pub state: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(default)]
    pub pages: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_width_pt: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_height_pt: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

/// Persisted pending native capture record matching `MnemeActivity` preferences.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingCapture {
    pub op: String,
    pub id: String,
    pub path: PathBuf,
    pub request_code: Option<i32>,
    pub awaiting_permission: bool,
    pub permission_granted: bool,
}

/// Outcome of a platform picker or delegated camera activity result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActivityResultInput {
    CancelledOrDenied,
    Picked {
        bytes: Option<Vec<u8>>,
        mime: String,
        pdf_pages: Option<u32>,
    },
    CameraCaptured {
        /// Bytes already written to `original` via `CaptureProvider`.
        pdf_pages: Option<u32>,
    },
}

/// Host-executable state machine mirroring `MnemeActivity.java` foreground,
/// permission, recording, picker/camera, writer-close, and process-restart
/// custody rules.
#[derive(Clone, Debug)]
pub struct ActivityBridge {
    files_dir: PathBuf,
    foreground: bool,
    has_mic_permission: bool,
    has_picker_activity: bool,
    has_camera_activity: bool,
    next_request_code: i32,
    pending: Option<PendingCapture>,
    pending_granted_record: Option<PendingCapture>,
    permission_capture: Option<String>,
    recording_active: bool,
    recording_interrupted: bool,
    stopping: bool,
    playback_active_id: Option<String>,
    events: VecDeque<MediaEvent>,
}

impl ActivityBridge {
    pub fn new(files_dir: PathBuf) -> Self {
        Self {
            files_dir,
            foreground: true,
            has_mic_permission: false,
            has_picker_activity: true,
            has_camera_activity: true,
            next_request_code: REQUEST_CODE_START,
            pending: None,
            pending_granted_record: None,
            permission_capture: None,
            recording_active: false,
            recording_interrupted: false,
            stopping: false,
            playback_active_id: None,
            events: VecDeque::new(),
        }
    }

    pub fn set_mic_permission(&mut self, granted: bool) {
        self.has_mic_permission = granted;
    }

    pub fn set_picker_available(&mut self, available: bool) {
        self.has_picker_activity = available;
    }

    pub fn set_camera_available(&mut self, available: bool) {
        self.has_camera_activity = available;
    }

    pub fn is_foreground(&self) -> bool {
        self.foreground
    }

    pub fn is_recording(&self) -> bool {
        self.recording_active
    }

    pub fn is_playback_active(&self) -> bool {
        self.playback_active_id.is_some()
    }

    pub fn pending(&self) -> Option<&PendingCapture> {
        self.pending.as_ref()
    }

    /// Mirror `MnemeActivity.onCreate()` process-death recovery from persisted
    /// `pending` preference.
    pub fn recreate_after_process_death(
        files_dir: PathBuf,
        persisted_pending: Option<PendingCapture>,
        next_request_code: i32,
    ) -> Self {
        let mut bridge = Self::new(files_dir);
        bridge.foreground = false;
        bridge.next_request_code = next_request_code;
        bridge.pending = persisted_pending;
        if let Some(lost) = bridge
            .pending
            .as_ref()
            .filter(|p| p.op == "record")
            .cloned()
        {
            bridge.pending = None;
            if lost.awaiting_permission || lost.permission_granted {
                bridge.emit_terminal(
                    &lost,
                    "cancelled",
                    "Recording process ended before microphone opened.",
                    "",
                    0,
                );
            } else {
                bridge.emit_terminal(
                    &lost,
                    "interrupted",
                    "Recording process ended; recover complete PCM frames.",
                    "audio/wav",
                    0,
                );
            }
        }
        bridge
    }

    /// Mirror `MnemeActivity.onResume()`.
    pub fn on_resume(&mut self) {
        self.foreground = true;
        if let Some(mut granted) = self.pending_granted_record.take()
            && self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.id == granted.id)
        {
            granted.permission_granted = false;
            self.pending = Some(granted.clone());
            if let Err(error) = self.start_microphone(&granted) {
                self.pending = None;
                self.emit_terminal(&granted, "failed", &error, "", 0);
            }
        }
    }

    /// Mirror `MnemeActivity.onPause()`.
    pub fn on_pause(&mut self) {
        self.foreground = false;
        self.stop_recording(true);
        self.playback_active_id = None;
    }

    /// Mirror `MnemeActivity.onStop()`.
    pub fn on_stop(&mut self) {
        if let Some(cancelled) = self.pending_granted_record.take() {
            self.pending = None;
            self.emit_terminal(
                &cancelled,
                "cancelled",
                "Activity left foreground after permission grant before microphone opened",
                "",
                0,
            );
        }
    }

    /// Mirror `MnemeActivity.mediaRequest(json)`.
    pub fn media_request(&mut self, json: &str) {
        let parsed: Result<MediaRequest, _> = serde_json::from_str(json);
        let request = match parsed {
            Ok(request) => request,
            Err(error) => {
                self.emit_simple("", "failed", &error.to_string());
                return;
            }
        };
        let result = match request {
            MediaRequest::Record { id, path } => self.begin_recording(id, path),
            MediaRequest::StopRecording { id } => {
                if self.pending.as_ref().is_some_and(|p| p.id == id) {
                    self.stop_recording(false);
                }
                Ok(())
            }
            MediaRequest::Pick { id, path } => self.launch_activity("pick", id, path),
            MediaRequest::Camera { id, path } => self.launch_activity("camera", id, path),
            MediaRequest::Abandon { id } => {
                if self.pending.as_ref().is_some_and(|p| p.id == id)
                    && !self.recording_active
                    && let Some(abandoned) = self.pending.take()
                {
                    self.pending_granted_record = None;
                    self.permission_capture = None;
                    self.emit_terminal(
                        &abandoned,
                        "cancelled",
                        "Capture cancelled explicitly; late platform callbacks are ignored",
                        "",
                        0,
                    );
                }
                Ok(())
            }
            MediaRequest::Play {
                id,
                path,
                start_us,
                end_us,
            } => self.begin_playback(&id, &path, start_us, end_us),
            MediaRequest::StopPlayback => {
                self.playback_active_id = None;
                Ok(())
            }
            MediaRequest::Page {
                id, path, output, ..
            } => validate_owned_media_path(&self.files_dir, &path)
                .and_then(|_| validate_owned_media_path(&self.files_dir, &output))
                .map(|_| ())
                .map_err(|error| (id, error)),
        };
        if let Err((id, error)) = result {
            if self.pending.as_ref().is_some_and(|p| p.id == id) && !self.recording_active {
                if let Some(failed) = self.pending.take() {
                    self.emit_terminal(&failed, "failed", &error, "", 0);
                }
            } else {
                self.emit_simple(&id, "failed", &error);
            }
        }
    }

    /// Mirror `MnemeActivity.onRequestPermissionsResult`.
    pub fn on_request_permissions_result(&mut self, request_code: i32, granted: bool) {
        let Some(current) = self.pending.as_ref() else {
            return;
        };
        if current.request_code != Some(request_code) {
            return;
        }
        let expected = self.permission_capture.take();
        if expected.as_deref() != Some(current.id.as_str()) || current.op != "record" {
            return;
        }
        let mut request = current.clone();
        if !granted {
            self.pending = None;
            self.emit_terminal(
                &request,
                "denied",
                "Microphone permission denied; nothing recorded",
                "",
                0,
            );
            return;
        }
        self.has_mic_permission = true;
        request.awaiting_permission = false;
        if !self.foreground {
            request.permission_granted = true;
            self.pending = Some(request.clone());
            self.pending_granted_record = Some(request);
            return;
        }
        self.pending = Some(request.clone());
        if let Err(error) = self.start_microphone(&request) {
            self.pending = None;
            self.emit_terminal(&request, "failed", &error, "", 0);
        }
    }

    /// Mirror microphone worker thread completion (`finally` block):
    /// finalizes whole-frame WAV header, clears `recording_active` and `pending`
    /// BEFORE emitting the terminal receipt so immediate retries/next recordings
    /// never race against stale state.
    pub fn finish_recording_writer(
        &mut self,
        pcm_samples: &[i16],
        silenced_or_error: Option<&str>,
    ) -> Result<(), String> {
        if !self.recording_active {
            return Err("no active microphone writer".to_owned());
        }
        let request = self
            .pending
            .clone()
            .ok_or_else(|| "active recording has no pending request".to_owned())?;
        let data_bytes = (pcm_samples.len() * 2) as u64;
        let interrupted =
            self.recording_interrupted || !self.foreground || silenced_or_error.is_some();
        let detail = silenced_or_error.unwrap_or("");
        let mut wav = wav_header(data_bytes).to_vec();
        for sample in pcm_samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        std::fs::write(&request.path, &wav).map_err(|error| error.to_string())?;
        self.recording_active = false;
        self.pending = None;
        if data_bytes == 0 {
            self.emit_terminal(
                &request,
                "failed",
                &format!("No complete audio frame captured. {detail}"),
                "",
                0,
            );
        } else if interrupted {
            self.emit_terminal(
                &request,
                "interrupted",
                &format!("Input/activity interrupted; retained audio may end early. {detail}"),
                "audio/wav",
                0,
            );
        } else {
            self.emit_terminal(&request, "finalized", "Recording finalized", "audio/wav", 0);
        }
        Ok(())
    }

    /// Mirror `MnemeActivity.onActivityResult` for picker and delegated camera.
    pub fn on_activity_result(&mut self, request_code: i32, input: ActivityResultInput) {
        let Some(current) = self.pending.as_ref() else {
            return;
        };
        if current.request_code != Some(request_code) {
            return;
        }
        let Some(request) = self.pending.take() else {
            return;
        };
        let is_pick = request.op == "pick";
        match input {
            ActivityResultInput::CancelledOrDenied => {
                self.emit_terminal(
                    &request,
                    "cancelled",
                    "System picker/camera cancelled or access was denied; no original admitted",
                    "",
                    0,
                );
            }
            ActivityResultInput::Picked {
                bytes,
                mime,
                pdf_pages,
            } => {
                if !is_pick {
                    self.emit_terminal(&request, "failed", "mismatched picker result", "", 0);
                    return;
                }
                match self.finalize_picked(&request, bytes, mime, pdf_pages) {
                    Ok((media_type, pages)) => self.emit_terminal(
                        &request,
                        "finalized",
                        "Original staged; awaiting core admission",
                        &media_type,
                        pages,
                    ),
                    Err(error) => self.emit_terminal(&request, "failed", &error, "", 0),
                }
            }
            ActivityResultInput::CameraCaptured { pdf_pages } => {
                if is_pick {
                    self.emit_terminal(&request, "failed", "mismatched camera result", "", 0);
                    return;
                }
                match self.finalize_camera(&request, pdf_pages) {
                    Ok((media_type, pages)) => self.emit_terminal(
                        &request,
                        "finalized",
                        "Original staged; awaiting core admission",
                        &media_type,
                        pages,
                    ),
                    Err(error) => self.emit_terminal(&request, "failed", &error, "", 0),
                }
            }
        }
    }

    /// Mirror `MnemeActivity.mediaPoll()`: drain at most 32 queued JSON events.
    pub fn media_poll_json(&mut self) -> String {
        let mut batch = Vec::with_capacity(self.events.len().min(MEDIA_POLL_BATCH_LIMIT));
        while batch.len() < MEDIA_POLL_BATCH_LIMIT {
            let Some(event) = self.events.pop_front() else {
                break;
            };
            batch.push(event);
        }
        serde_json::to_string(&batch).unwrap_or_else(|_| "[]".to_owned())
    }

    fn begin_recording(&mut self, id: String, path: PathBuf) -> Result<(), (String, String)> {
        if !self.foreground {
            return Err((id, "recording requires a foreground activity".to_owned()));
        }
        if self.pending.is_some() || self.recording_active {
            return Err((id, "another capture owns the microphone/picker".to_owned()));
        }
        validate_owned_media_path(&self.files_dir, &path).map_err(|error| (id.clone(), error))?;
        if !self.has_mic_permission {
            let token = self.next_request().map_err(|error| (id.clone(), error))?;
            self.permission_capture = Some(id.clone());
            self.pending = Some(PendingCapture {
                op: "record".to_owned(),
                id,
                path,
                request_code: Some(token),
                awaiting_permission: true,
                permission_granted: false,
            });
            return Ok(());
        }
        let pending = PendingCapture {
            op: "record".to_owned(),
            id: id.clone(),
            path,
            request_code: None,
            awaiting_permission: false,
            permission_granted: false,
        };
        self.pending = Some(pending.clone());
        self.start_microphone(&pending).map_err(|error| (id, error))
    }

    fn start_microphone(&mut self, request: &PendingCapture) -> Result<(), String> {
        if !self.foreground {
            self.pending = None;
            return Err("activity left foreground before microphone opened".to_owned());
        }
        validate_owned_media_path(&self.files_dir, &request.path)?;
        self.stopping = false;
        self.recording_interrupted = false;
        self.recording_active = true;
        self.emit_simple(&request.id, "recording", "Foreground microphone active");
        Ok(())
    }

    fn stop_recording(&mut self, interrupted: bool) {
        self.recording_interrupted |= interrupted;
        self.stopping = true;
        if !interrupted
            && !self.recording_active
            && self.pending.as_ref().is_some_and(|p| p.op == "record")
            && let Some(cancelled) = self.pending.take()
        {
            self.pending_granted_record = None;
            self.permission_capture = None;
            self.emit_terminal(
                &cancelled,
                "cancelled",
                "Recording stopped before microphone opened",
                "",
                0,
            );
        }
    }

    fn launch_activity(
        &mut self,
        op: &str,
        id: String,
        path: PathBuf,
    ) -> Result<(), (String, String)> {
        if self.pending.is_some() || self.recording_active {
            return Err((id, "another capture is active".to_owned()));
        }
        validate_owned_media_path(&self.files_dir, &path).map_err(|error| (id.clone(), error))?;
        if op == "camera" && !self.has_camera_activity {
            return Err((id, "No system camera application is installed".to_owned()));
        }
        if op == "pick" && !self.has_picker_activity {
            return Err((id, "No system document picker is installed".to_owned()));
        }
        let token = self.next_request().map_err(|error| (id.clone(), error))?;
        self.pending = Some(PendingCapture {
            op: op.to_owned(),
            id,
            path,
            request_code: Some(token),
            awaiting_permission: false,
            permission_granted: false,
        });
        Ok(())
    }

    fn finalize_picked(
        &self,
        request: &PendingCapture,
        bytes: Option<Vec<u8>>,
        mut mime: String,
        pdf_pages: Option<u32>,
    ) -> Result<(String, u32), String> {
        let output = validate_owned_media_path(&self.files_dir, &request.path)?;
        let Some(bytes) = bytes else {
            return Err("picker returned no readable document URI".to_owned());
        };
        let temporary = PathBuf::from(format!("{}.part", output.display()));
        if bytes.len() as u64 > MAX_MEDIA_BYTES {
            let _ = std::fs::remove_file(&temporary);
            return Err("original exceeds 256 MiB".to_owned());
        }
        std::fs::write(&temporary, &bytes).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            error.to_string()
        })?;
        std::fs::rename(&temporary, &output).map_err(|error| {
            let _ = std::fs::remove_file(&temporary);
            error.to_string()
        })?;
        if bytes.is_empty() {
            return Err("camera/provider produced no original within 256 MiB".to_owned());
        }
        let mut pages = 0;
        if bytes.starts_with(b"%PDF-") {
            let count =
                pdf_pages.ok_or_else(|| "PDF could not be opened by PdfRenderer".to_owned())?;
            if !(1..=MAX_PDF_PAGES).contains(&count) {
                return Err("PDF must contain 1–32 pages".to_owned());
            }
            pages = count;
            mime = "application/pdf".to_owned();
        }
        Ok((mime, pages))
    }

    fn finalize_camera(
        &self,
        request: &PendingCapture,
        pdf_pages: Option<u32>,
    ) -> Result<(String, u32), String> {
        let output = validate_owned_media_path(&self.files_dir, &request.path)?;
        let bytes = std::fs::read(&output).map_err(|error| error.to_string())?;
        if bytes.is_empty() || bytes.len() as u64 > MAX_MEDIA_BYTES {
            return Err("camera/provider produced no original within 256 MiB".to_owned());
        }
        let mut media_type = "image/jpeg".to_owned();
        let mut pages = 0;
        if bytes.starts_with(b"%PDF-") {
            let count =
                pdf_pages.ok_or_else(|| "PDF could not be opened by PdfRenderer".to_owned())?;
            if !(1..=MAX_PDF_PAGES).contains(&count) {
                return Err("PDF must contain 1–32 pages".to_owned());
            }
            pages = count;
            media_type = "application/pdf".to_owned();
        }
        Ok((media_type, pages))
    }

    fn begin_playback(
        &mut self,
        id: &str,
        path: &Path,
        start_us: u64,
        end_us: u64,
    ) -> Result<(), (String, String)> {
        self.playback_active_id = None;
        if !self.foreground {
            return Err((
                id.to_owned(),
                "playback requires a foreground activity".to_owned(),
            ));
        }
        validate_owned_media_path(&self.files_dir, path).map_err(|error| (id.to_owned(), error))?;
        if end_us <= start_us || end_us > MAX_PLAYBACK_US {
            return Err((
                id.to_owned(),
                "playback interval outside four-hour bound".to_owned(),
            ));
        }
        self.playback_active_id = Some(id.to_owned());
        Ok(())
    }

    fn next_request(&mut self) -> Result<i32, String> {
        let token = self.next_request_code;
        if token >= REQUEST_CODE_LIMIT {
            return Err("capture request identity space exhausted".to_owned());
        }
        self.next_request_code = token + 1;
        Ok(token)
    }

    fn emit(&mut self, event: MediaEvent) {
        if self.events.len() == MEDIA_EVENT_QUEUE_BOUND {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn emit_simple(&mut self, id: &str, state: &str, detail: &str) {
        self.emit(MediaEvent {
            id: id.to_owned(),
            state: state.to_owned(),
            detail: detail.to_owned(),
            media_type: None,
            pages: 0,
            page: None,
            width: None,
            height: None,
            page_width_pt: None,
            page_height_pt: None,
            sha256: None,
        });
    }

    fn emit_terminal(
        &mut self,
        request: &PendingCapture,
        state: &str,
        detail: &str,
        media_type: &str,
        pages: u32,
    ) {
        let sha256 = if matches!(state, "finalized" | "interrupted") && request.path.is_file() {
            std::fs::read(&request.path)
                .ok()
                .map(|bytes| sha256_hex(&bytes))
        } else {
            None
        };
        let event = MediaEvent {
            id: request.id.clone(),
            state: state.to_owned(),
            detail: detail.to_owned(),
            media_type: Some(media_type.to_owned()),
            pages,
            page: None,
            width: None,
            height: None,
            page_width_pt: None,
            page_height_pt: None,
            sha256,
        };
        if let Some(directory) = request.path.parent()
            && directory.is_dir()
            && let Ok(encoded) = serde_json::to_vec(&event)
        {
            let temp = directory.join("result.tmp");
            if std::fs::write(&temp, &encoded).is_ok() {
                let _ = std::fs::rename(&temp, directory.join("result.json"));
            }
        }
        self.emit(event);
    }
}

/// Build the exact 44-byte canonical mono 16 kHz PCM16 WAV header matching
/// `MnemeActivity.wavHeader(long data)`.
pub fn wav_header(data_bytes: u64) -> [u8; 44] {
    let data = u32::try_from(data_bytes).unwrap_or(u32::MAX - 36);
    let mut header = [0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[4..8].copy_from_slice(&data.saturating_add(36).to_le_bytes());
    header[8..16].copy_from_slice(b"WAVEfmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes());
    header[22..24].copy_from_slice(&1u16.to_le_bytes());
    header[24..28].copy_from_slice(&16_000u32.to_le_bytes());
    header[28..32].copy_from_slice(&32_000u32.to_le_bytes());
    header[32..34].copy_from_slice(&2u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header[40..44].copy_from_slice(&data.to_le_bytes());
    header
}

/// Parsed canonical 44-byte PCM16 WAV header matching `PcmPlayback.wav()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanonicalWav {
    pub channels: u16,
    pub sample_rate: u32,
    pub frame_stride: usize,
    pub total_frames: u64,
}

pub fn parse_canonical_wav(bytes: &[u8]) -> Result<Option<CanonicalWav>, String> {
    if bytes.len() < 44 {
        return Ok(None);
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" || &bytes[36..40] != b"data" {
        return Ok(None);
    }
    let format = u16::from_le_bytes([bytes[20], bytes[21]]);
    let bits = u16::from_le_bytes([bytes[34], bytes[35]]);
    if format != 1 || bits != 16 {
        return Ok(None);
    }
    let channels = u16::from_le_bytes([bytes[22], bytes[23]]);
    let sample_rate = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let block_align = u16::from_le_bytes([bytes[32], bytes[33]]);
    let data_bytes = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as u64;
    if sample_rate == 0
        || sample_rate > MAX_AUDIO_SAMPLE_RATE
        || !(1..=MAX_AUDIO_CHANNELS).contains(&channels)
    {
        return Err("invalid WAV format".to_owned());
    }
    let stride = channels * 2;
    if data_bytes > (bytes.len() - 44) as u64 || block_align != stride {
        return Err("invalid WAV frame extent".to_owned());
    }
    Ok(Some(CanonicalWav {
        channels,
        sample_rate,
        frame_stride: usize::from(stride),
        total_frames: data_bytes / u64::from(stride),
    }))
}

/// Exact inward microsecond-to-frame slicing matching `PcmPlayback.wav()`:
/// start rounds inward/up (`ceil`), end rounds inward/down (`floor`), clamped
/// to `total_frames`, guaranteeing no frame before `start_us` or after `end_us`
/// is ever submitted to output.
pub fn inward_wav_frame_range(
    start_us: u64,
    end_us: u64,
    sample_rate: u32,
    total_frames: u64,
) -> Result<(u64, u64), String> {
    if end_us <= start_us || end_us > MAX_PLAYBACK_US {
        return Err("playback interval outside four-hour bound".to_owned());
    }
    if sample_rate == 0 || sample_rate > MAX_AUDIO_SAMPLE_RATE {
        return Err("audio output format outside admitted bounds".to_owned());
    }
    let rate = u64::from(sample_rate);
    let first = (start_us * rate).div_ceil(1_000_000);
    let last = (end_us * rate / 1_000_000).min(total_frames);
    if first >= last {
        return Err("passage is outside original audio".to_owned());
    }
    Ok((first, last))
}

/// Exact inward microsecond-to-frame slicing for one decoded `MediaCodec` PCM
/// output buffer starting at `presentation_time_us`, matching `PcmPlayback.decode()`.
pub fn inward_codec_buffer_frames(
    start_us: u64,
    end_us: u64,
    presentation_time_us: u64,
    sample_rate: u32,
    buffer_frames: u64,
) -> Result<(u64, u64), String> {
    if end_us <= start_us || end_us > MAX_PLAYBACK_US {
        return Err("playback interval outside four-hour bound".to_owned());
    }
    if sample_rate == 0 || sample_rate > MAX_AUDIO_SAMPLE_RATE {
        return Err("decoder output outside admitted audio bounds".to_owned());
    }
    let rate = u64::from(sample_rate);
    let first = if start_us <= presentation_time_us {
        0
    } else {
        ((start_us - presentation_time_us) * rate).div_ceil(1_000_000)
    };
    let last = if end_us <= presentation_time_us {
        0
    } else {
        ((end_us - presentation_time_us) * rate / 1_000_000).min(buffer_frames)
    };
    Ok((first, last))
}

/// Output channel normalization matching `PcmPlayback.write()`:
/// mono (1) and stereo (2) pass through unchanged; multichannel (3..=8)
/// averages every frame into mono PCM16 without modifying the original bytes.
pub fn normalize_pcm16_channels(samples: &[i16], channels: u16) -> Result<(u16, Vec<i16>), String> {
    if !(1..=MAX_AUDIO_CHANNELS).contains(&channels) {
        return Err("audio output format outside admitted bounds".to_owned());
    }
    let ch = usize::from(channels);
    if !samples.len().is_multiple_of(ch) {
        return Err("incomplete PCM frame".to_owned());
    }
    if channels <= 2 {
        return Ok((channels, samples.to_vec()));
    }
    let mut mono = Vec::with_capacity(samples.len() / ch);
    for frame in samples.chunks_exact(ch) {
        let sum: i32 = frame.iter().map(|&s| i32::from(s)).sum();
        mono.push((sum / i32::from(channels)) as i16);
    }
    Ok((1, mono))
}

/// Axis-aligned rectangle in PDF user-space points (`x0 < x1`, `y0 < y1`,
/// PDF origin at bottom-left, +y upward).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl PdfBox {
    pub fn new(x0: f64, y0: f64, x1: f64, y1: f64) -> Result<Self, String> {
        if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) || x1 <= x0 || y1 <= y0 {
            return Err("invalid PDF box geometry".to_owned());
        }
        Ok(Self { x0, y0, x1, y1 })
    }

    pub fn width(self) -> f64 {
        self.x1 - self.x0
    }

    pub fn height(self) -> f64 {
        self.y1 - self.y0
    }

    /// PDF 1.7 §14.11.2: effective `CropBox` is clamped to `MediaBox`.
    pub fn intersect(self, other: Self) -> Result<Self, String> {
        let x0 = self.x0.max(other.x0);
        let y0 = self.y0.max(other.y0);
        let x1 = self.x1.min(other.x1);
        let y1 = self.y1.min(other.y1);
        Self::new(x0, y0, x1, y1)
    }
}

/// Clockwise PDF `/Rotate` value in degrees (PDF 1.7 Table 30).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfRotation {
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl PdfRotation {
    pub fn from_degrees(degrees: i32) -> Result<Self, String> {
        match degrees.rem_euclid(360) {
            0 => Ok(Self::Deg0),
            90 => Ok(Self::Deg90),
            180 => Ok(Self::Deg180),
            270 => Ok(Self::Deg270),
            _ => Err("PDF /Rotate must be a multiple of 90 degrees".to_owned()),
        }
    }
}

/// Display-space rectangle in top-left origin coordinates (`+x` right, `+y` down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// PDF page geometry linking WorkerPages (`Poppler MediaBox`, rotated) to
/// Android `PdfRenderer` (effective `CropBox`, rotated, scaled to `<= 2048` px).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PdfPageGeometry {
    pub media_box: PdfBox,
    pub crop_box: PdfBox,
    pub rotation: PdfRotation,
}

impl PdfPageGeometry {
    pub fn new(
        media_box: PdfBox,
        crop_box: Option<PdfBox>,
        rotation: PdfRotation,
    ) -> Result<Self, String> {
        let effective_crop = match crop_box {
            Some(crop) => crop.intersect(media_box)?,
            None => media_box,
        };
        Ok(Self {
            media_box,
            crop_box: effective_crop,
            rotation,
        })
    }

    /// Rotated `MediaBox` dimensions in points (Poppler `pdftoppm` default frame).
    pub fn mediabox_display_size(self) -> (f64, f64) {
        match self.rotation {
            PdfRotation::Deg0 | PdfRotation::Deg180 => {
                (self.media_box.width(), self.media_box.height())
            }
            PdfRotation::Deg90 | PdfRotation::Deg270 => {
                (self.media_box.height(), self.media_box.width())
            }
        }
    }

    /// Rotated effective `CropBox` dimensions in points (Android `PdfRenderer` frame).
    pub fn cropbox_display_size(self) -> (f64, f64) {
        match self.rotation {
            PdfRotation::Deg0 | PdfRotation::Deg180 => {
                (self.crop_box.width(), self.crop_box.height())
            }
            PdfRotation::Deg90 | PdfRotation::Deg270 => {
                (self.crop_box.height(), self.crop_box.width())
            }
        }
    }

    /// Bounded Android `PdfRenderer` PNG pixel dimensions (longest side `2048`),
    /// matching `MnemeActivity.renderPage()`.
    pub fn android_render_pixels(self) -> (u32, u32) {
        let (pw, ph) = self.cropbox_display_size();
        bounded_pdf_render_dimensions(pw, ph)
    }

    /// Position of the rotated `CropBox` inside the rotated `MediaBox` display
    /// frame (top-left origin, points).
    pub fn cropbox_offset_in_mediabox_display(self) -> (f64, f64) {
        let m = self.media_box;
        let c = self.crop_box;
        match self.rotation {
            // Unrotated: display x = pdf_x - m.x0, display y = m.y1 - pdf_y
            PdfRotation::Deg0 => (c.x0 - m.x0, m.y1 - c.y1),
            // 90° CW: display x = pdf_y - m.y0, display y = pdf_x - m.x0
            PdfRotation::Deg90 => (c.y0 - m.y0, c.x0 - m.x0),
            // 180° CW: display x = m.x1 - pdf_x, display y = pdf_y - m.y0
            PdfRotation::Deg180 => (m.x1 - c.x1, c.y0 - m.y0),
            // 270° CW: display x = m.y1 - pdf_y, display y = m.x1 - pdf_x
            PdfRotation::Deg270 => (m.y1 - c.y1, m.x1 - c.x1),
        }
    }

    /// Map a normalized `[0, 1]` region from WorkerPages' rotated `MediaBox`
    /// frame into pixel coordinates on Android `PdfRenderer`'s rotated `CropBox`
    /// bitmap (returning `None` if the region lies wholly outside `CropBox`).
    pub fn map_mediabox_normalized_to_android_pixels(
        self,
        region: DisplayRect,
    ) -> Option<DisplayRect> {
        let (mw, mh) = self.mediabox_display_size();
        let in_points = DisplayRect {
            x: region.x * mw,
            y: region.y * mh,
            width: region.width * mw,
            height: region.height * mh,
        };
        self.map_mediabox_points_to_android_pixels(in_points)
    }

    /// Map a point-space region in WorkerPages' rotated `MediaBox` frame into
    /// pixel coordinates on Android `PdfRenderer`'s rotated `CropBox` bitmap,
    /// clipping cleanly to the visible `CropBox`.
    pub fn map_mediabox_points_to_android_pixels(self, region: DisplayRect) -> Option<DisplayRect> {
        if ![region.x, region.y, region.width, region.height]
            .iter()
            .all(|v| v.is_finite())
            || region.width <= 0.0
            || region.height <= 0.0
        {
            return None;
        }
        let (dx, dy) = self.cropbox_offset_in_mediabox_display();
        let (cw, ch) = self.cropbox_display_size();
        let left = (region.x - dx).clamp(0.0, cw);
        let top = (region.y - dy).clamp(0.0, ch);
        let right = (region.x + region.width - dx).clamp(0.0, cw);
        let bottom = (region.y + region.height - dy).clamp(0.0, ch);
        if right <= left || bottom <= top {
            return None;
        }
        let (px_w, px_h) = self.android_render_pixels();
        let sx = f64::from(px_w) / cw;
        let sy = f64::from(px_h) / ch;
        Some(DisplayRect {
            x: left * sx,
            y: top * sy,
            width: (right - left) * sx,
            height: (bottom - top) * sy,
        })
    }
}

/// Match `MnemeActivity.renderPage` longest-side 2048 scaling.
pub fn bounded_pdf_render_dimensions(page_width: f64, page_height: f64) -> (u32, u32) {
    let scale = f64::from(MAX_PDF_RENDER_SIDE) / page_width.max(page_height).max(1.0);
    let width = ((page_width * scale).round() as u32).max(1);
    let height = ((page_height * scale).round() as u32).max(1);
    (width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_matches_canonical_16khz_mono_pcm16() {
        let pcm_bytes = 32_000u64; // 1.0 s at 16 kHz mono 16-bit
        let mut wav = wav_header(pcm_bytes).to_vec();
        wav.resize(44 + pcm_bytes as usize, 0);
        let parsed = parse_canonical_wav(&wav)
            .expect("valid wav")
            .expect("canonical");
        assert_eq!(parsed.channels, 1);
        assert_eq!(parsed.sample_rate, 16_000);
        assert_eq!(parsed.frame_stride, 2);
        assert_eq!(parsed.total_frames, 16_000);
    }

    #[test]
    fn inward_frame_bounds_never_spill_past_passage_limits() {
        // 16 kHz = 16 frames/ms = 0.016 frames/us.
        // start = 100 us -> 1.6 frames -> rounds UP to 2 (125 us >= 100 us).
        // end   = 500 us -> 8.0 frames -> 8 (500 us <= 500 us).
        // end   = 550 us -> 8.8 frames -> rounds DOWN to 8 (500 us <= 550 us).
        let (first, last) = inward_wav_frame_range(100, 550, 16_000, 16_000).expect("range");
        assert_eq!((first, last), (2, 8));
        assert!(first * 1_000_000 >= 100 * 16_000);
        assert!(last * 1_000_000 <= 550 * 16_000);

        // Over four-hour bound is rejected.
        assert!(inward_wav_frame_range(0, MAX_PLAYBACK_US + 1, 16_000, 1_000_000_000).is_err());
        // Over sample-rate bound is rejected.
        assert!(inward_wav_frame_range(0, 1_000_000, MAX_AUDIO_SAMPLE_RATE + 1, 1000).is_err());
    }

    #[test]
    fn inward_codec_buffer_slicing_handles_buffers_starting_before_or_after_start() {
        // Buffer starts at 900_000 us; passage is [1_000_000, 1_010_000] at 48 kHz.
        let (first, last) =
            inward_codec_buffer_frames(1_000_000, 1_010_000, 900_000, 48_000, 10_000)
                .expect("slice");
        assert_eq!((first, last), (4800, 5280));
        // Buffer starts AFTER startUs (1_000_001 us): first must be 0, never negative/non-zero.
        let (first, last) =
            inward_codec_buffer_frames(1_000_000, 1_010_000, 1_000_001, 48_000, 10_000)
                .expect("after start");
        assert_eq!(first, 0);
        assert_eq!(last, 479);
    }

    #[test]
    fn multichannel_audio_downmixes_to_mono_while_mono_and_stereo_pass_through() {
        assert_eq!(
            normalize_pcm16_channels(&[100, -100, 200, -200], 2).expect("stereo"),
            (2, vec![100, -100, 200, -200])
        );
        // 4 channels -> averaged to mono.
        assert_eq!(
            normalize_pcm16_channels(&[100, 200, 300, 400, -40, -80, -120, -160], 4).expect("quad"),
            (1, vec![250, -100])
        );
        assert!(normalize_pcm16_channels(&[0; 9], 9).is_err());
    }

    #[test]
    fn pdf_mediabox_cropbox_and_rotation_mapping_covers_all_four_orientations() {
        // Non-zero MediaBox [72, 100, 672, 900] (600x800 pt),
        // inset CropBox [132, 180, 572, 780] (440x600 pt).
        let media = PdfBox::new(72.0, 100.0, 672.0, 900.0).expect("media");
        let crop = PdfBox::new(132.0, 180.0, 572.0, 780.0).expect("crop");

        // Verify a single physical PDF point P = (200, 500) inside CropBox maps
        // consistently across all 4 rotations.
        let (px, py) = (200.0, 500.0);
        for rot in [
            PdfRotation::Deg0,
            PdfRotation::Deg90,
            PdfRotation::Deg180,
            PdfRotation::Deg270,
        ] {
            let geom = PdfPageGeometry::new(media, Some(crop), rot).expect("geom");
            let (mw, mh) = geom.mediabox_display_size();
            let (cw, ch) = geom.cropbox_display_size();
            let (rw, rh) = geom.android_render_pixels();
            assert_eq!(rw.max(rh), MAX_PDF_RENDER_SIDE);

            // Compute P's display coordinate directly in MediaBox and in CropBox:
            let (mx, my) = match rot {
                PdfRotation::Deg0 => (px - media.x0, media.y1 - py),
                PdfRotation::Deg90 => (py - media.y0, px - media.x0),
                PdfRotation::Deg180 => (media.x1 - px, py - media.y0),
                PdfRotation::Deg270 => (media.y1 - py, media.x1 - px),
            };
            let (cx, cy) = match rot {
                PdfRotation::Deg0 => (px - crop.x0, crop.y1 - py),
                PdfRotation::Deg90 => (py - crop.y0, px - crop.x0),
                PdfRotation::Deg180 => (crop.x1 - px, py - crop.y0),
                PdfRotation::Deg270 => (crop.y1 - py, crop.x1 - px),
            };

            let mapped = geom
                .map_mediabox_normalized_to_android_pixels(DisplayRect {
                    x: mx / mw,
                    y: my / mh,
                    width: 20.0 / mw,
                    height: 10.0 / mh,
                })
                .expect("point inside cropbox");
            let expected_x = cx * (f64::from(rw) / cw);
            let expected_y = cy * (f64::from(rh) / ch);
            assert!(
                (mapped.x - expected_x).abs() < 1e-6,
                "rot={rot:?}: got x={} expected={expected_x}",
                mapped.x
            );
            assert!(
                (mapped.y - expected_y).abs() < 1e-6,
                "rot={rot:?}: got y={} expected={expected_y}",
                mapped.y
            );
        }

        // A region wholly outside CropBox returns None (never paints wrong pixels).
        let geom0 = PdfPageGeometry::new(media, Some(crop), PdfRotation::Deg0).expect("geom0");
        assert!(
            geom0
                .map_mediabox_points_to_android_pixels(DisplayRect {
                    x: 0.0,
                    y: 0.0,
                    width: 40.0,
                    height: 40.0,
                })
                .is_none()
        );
    }

    #[test]
    fn camera_provider_enforces_write_only_and_rejects_symlinks_and_missing_journal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let id = "0123456789abcdef0123456789abcdef";
        let capture_dir = dir.path().join("workspaces/phone-media").join(id);
        std::fs::create_dir_all(&capture_dir).expect("mkdir");

        // Missing capture.json -> refused.
        assert!(validate_camera_provider_open(dir.path(), id, "w").is_err());

        std::fs::write(capture_dir.join("capture.json"), "{}").expect("journal");
        // Read-only mode -> refused.
        assert!(validate_camera_provider_open(dir.path(), id, "r").is_err());
        // Invalid ID -> refused.
        assert!(validate_camera_provider_open(dir.path(), "../escape", "w").is_err());
        // Valid write grant -> allowed.
        let target = validate_camera_provider_open(dir.path(), id, "wt").expect("valid");
        assert_eq!(target, capture_dir.join("original"));

        // Symlink as original -> refused.
        #[cfg(unix)]
        {
            let outside = dir.path().join("outside.jpg");
            std::fs::write(&outside, b"secret").expect("outside");
            std::os::unix::fs::symlink(&outside, capture_dir.join("original")).expect("symlink");
            assert!(validate_camera_provider_open(dir.path(), id, "w").is_err());
        }
    }
}
