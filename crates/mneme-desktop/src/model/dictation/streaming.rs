//! sherpa-onnx online WebSocket transport. One connection preserves encoder
//! state across PCM blocks; only server endpoint finals are final. This is not
//! whisper-cli file polling. The server is an explicitly configured local
//! inference service, not silently started or downloaded by the application.

use serde::{Deserialize, Serialize};

pub const UPSTREAM: &str = "5ce3d6d93a5f4fe11657bf11a6bf3a022eeef22f";
const MAX_REPLY: usize = 128 * 1024;
const MAX_PENDING_AUDIO_MS: u64 = 4000;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Artifact {
    pub role: String,
    pub path: std::path::PathBuf,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Settings {
    pub endpoint: std::net::SocketAddr,
    pub sample_rate: u32,
    pub upstream_revision: String,
    /// Pinned native server process, not merely the executable at some path.
    pub server_pid: u32,
    pub artifacts: Vec<Artifact>,
    /// Exact server flags (including endpoint rules and input sample rate).
    pub server_arguments: Vec<String>,
    pub max_session_seconds: u32,
}

impl Settings {
    pub fn from_json(json: &str) -> Result<Self, String> {
        if json.len() > 64 * 1024 {
            return Err("streaming configuration exceeds 64 KiB".to_owned());
        }
        let settings: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        settings.check()?;
        Ok(settings)
    }
    pub fn load(directory: Option<&std::path::Path>) -> Result<Option<Self>, String> {
        let Some(directory) = directory else {
            return Ok(None);
        };
        let path = directory.join("dictation.json");
        match super::files::bounded_file(&path, 64 * 1024) {
            Ok(bytes) => {
                Self::from_json(std::str::from_utf8(&bytes).map_err(|e| e.to_string())?).map(Some)
            }
            Err(_) if !path.try_exists().map_err(|e| e.to_string())? => Ok(None),
            Err(error) => Err(error),
        }
    }
    fn check(&self) -> Result<(), String> {
        if !self.endpoint.ip().is_loopback()
            || self.endpoint.port() == 0
            || self.sample_rate != 16_000
            || self.server_pid == 0
            || self.upstream_revision != UPSTREAM
            || !(1..=3600).contains(&self.max_session_seconds)
            || self.artifacts.len() > 16
            || self.server_arguments.len() > 128
            || self
                .server_arguments
                .iter()
                .any(|a| a.len() > 4096 || a.contains('\0'))
        {
            return Err("dictation requires the reviewed local sherpa online protocol, 16 kHz input and bounded sessions".to_owned());
        }
        for role in ["runtime", "encoder", "decoder", "joiner", "tokens"] {
            if self.artifacts.iter().filter(|a| a.role == role).count() != 1 {
                return Err(format!(
                    "dictation requires exactly one pinned {role} artifact"
                ));
            }
        }
        for artifact in &self.artifacts {
            if !artifact.path.is_absolute()
                || artifact.sha256.len() != 64
                || !artifact
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err("dictation artifact path or SHA-256 is invalid".to_owned());
            }
            if artifact.role != "runtime"
                && ["encoder", "decoder", "joiner", "tokens"].contains(&artifact.role.as_str())
            {
                let argument = format!("--{}={}", artifact.role, artifact.path.display());
                if !self.server_arguments.contains(&argument) {
                    return Err(format!("server arguments do not bind {}", artifact.role));
                }
            }
        }
        for flag in [
            format!("--port={}", self.endpoint.port()),
            format!("--sample-rate={}", self.sample_rate),
            "--enable-endpoint=true".to_owned(),
            "--num-io-threads=1".to_owned(),
        ] {
            if !self.server_arguments.contains(&flag) {
                return Err(format!("missing server setting {flag}"));
            }
        }
        Ok(())
    }

    /// Hash every actual artifact and bind Linux's running executable/argv.
    /// This is a runtime identity check, not a claim of speech quality.
    pub fn identity(&self) -> Result<String, String> {
        self.check()?;
        for artifact in &self.artifacts {
            if file_digest(&artifact.path)? != artifact.sha256 {
                return Err(format!(
                    "dictation {} artifact differs from its pin",
                    artifact.role
                ));
            }
        }
        self.check_process()?;
        let encoded = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        Ok(format!(
            "sherpa-onnx-online/{UPSTREAM}; settings-sha256:{}",
            sha256_bytes(&encoded)
        ))
    }

    #[cfg(target_os = "linux")]
    fn check_process(&self) -> Result<(), String> {
        let root = std::path::PathBuf::from(format!("/proc/{}", self.server_pid));
        let runtime = self
            .artifacts
            .iter()
            .find(|a| a.role == "runtime")
            .ok_or("no runtime artifact")?;
        if file_digest(&root.join("exe"))? != runtime.sha256 {
            return Err("the running sherpa server is not the pinned executable".to_owned());
        }
        let args = std::fs::read(root.join("cmdline")).map_err(|e| e.to_string())?;
        let actual: Vec<&[u8]> = args
            .split(|b| *b == 0)
            .skip(1)
            .filter(|a| !a.is_empty())
            .collect();
        if actual
            != self
                .server_arguments
                .iter()
                .map(|a| a.as_bytes())
                .collect::<Vec<_>>()
        {
            return Err("running sherpa arguments differ from the pinned configuration".to_owned());
        }
        // Prove this process owns the socket reached at the configured port.
        let sockets: Vec<String> = std::fs::read_dir(root.join("fd"))
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .filter_map(|e| std::fs::read_link(e.path()).ok())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let table = std::fs::read_to_string(root.join(if self.endpoint.is_ipv4() {
            "net/tcp"
        } else {
            "net/tcp6"
        }))
        .map_err(|e| e.to_string())?;
        let port = format!(":{:04X}", self.endpoint.port());
        let is_listener_owner = table.lines().skip(1).any(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            fields
                .get(1)
                .is_some_and(|address| address.ends_with(&port))
                && fields.get(3) == Some(&"0A")
                && fields
                    .get(9)
                    .is_some_and(|inode| sockets.contains(&format!("socket:[{inode}]")))
        });
        if !is_listener_owner {
            return Err("configured sherpa process does not own the listening socket".to_owned());
        }
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    fn check_process(&self) -> Result<(), String> {
        Err("live dictation runtime attribution is currently available on Linux; voice-note recording still works".to_owned())
    }
}

pub fn file_digest(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hash = <sha2::Sha256 as sha2::Digest>::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        sha2::Digest::update(&mut hash, &buffer[..count]);
    }
    Ok(sha2::Digest::finalize(hash)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    let hash = <sha2::Sha256 as sha2::Digest>::digest(bytes);
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Times are monotonic wall-clock observations at the client, not chunk sizes.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Hypothesis {
    pub sequence: u64,
    pub text: String,
    pub start_frame: u64,
    pub end_frame: u64,
    pub elapsed_ms: u64,
    pub is_final: bool,
}

#[derive(Deserialize)]
struct Reply {
    text: String,
    segment: u64,
    start_time: f64,
    is_final: bool,
    #[serde(default)]
    is_eof: bool,
}

/// Original range covers the model's segment start through audio actually sent
/// when this result arrived. It deliberately does not claim word timestamps.
fn decode_reply(
    json: &str,
    frames: u64,
    rate: u32,
    elapsed_ms: u64,
) -> Result<(Option<Hypothesis>, bool), String> {
    if json.len() > MAX_REPLY {
        return Err("sherpa response exceeds its bound".to_owned());
    }
    let reply: Reply = serde_json::from_str(json).map_err(|e| e.to_string())?;
    if reply.text.len() > super::MAX_UTTERANCE_BYTES || reply.text.contains('\0') {
        return Err("sherpa response has invalid text".to_owned());
    }
    if reply.is_eof
        && reply.is_final
        && reply.text.trim().is_empty()
        && reply.start_time.is_finite()
        && reply.start_time >= frames as f64 / f64::from(rate)
    {
        // The server adds endpoint tail padding after Done. It is not part of
        // the original and cannot manufacture a source interval.
        return Ok((None, true));
    }
    if !reply.start_time.is_finite()
        || reply.start_time < 0.0
        || reply.start_time > frames as f64 / f64::from(rate)
    {
        return Err("sherpa response has invalid text or original time".to_owned());
    }
    let start_frame = (reply.start_time * f64::from(rate)).round() as u64;
    if start_frame >= frames {
        return Err("sherpa response has no captured audio interval".to_owned());
    }
    Ok((
        Some(Hypothesis {
            sequence: reply.segment,
            text: reply.text,
            start_frame,
            end_frame: frames,
            elapsed_ms,
            is_final: reply.is_final,
        }),
        reply.is_eof,
    ))
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub struct Stats {
    pub frames: u64,
    pub elapsed_ms: u64,
    /// Actual interleaved PCM16 bytes accepted from the capture.
    pub input_pcm_bytes: u64,
    /// Mono float32 payload bytes; excludes WebSocket/TCP framing overhead.
    pub wire_f32_bytes: u64,
}

#[cfg(not(target_os = "android"))]
pub struct Connection {
    socket: tungstenite::WebSocket<std::net::TcpStream>,
    started: std::time::Instant,
    rate: u32,
    frames: u64,
    input_pcm_bytes: u64,
    max_frames: u64,
    finished: bool,
    eof: bool,
}

#[cfg(not(target_os = "android"))]
impl Connection {
    pub fn connect(settings: &Settings) -> Result<(Self, String), String> {
        let identity = settings.identity()?;
        let connection = Self::connect_socket(
            settings.endpoint,
            settings.sample_rate,
            settings.max_session_seconds,
        )?;
        Ok((connection, identity))
    }

    // The stream's latency clock starts at connection; tungstenite's
    // WebSocketConfig is #[non_exhaustive], so it can only be built from
    // its default.
    #[allow(unknown_lints, ambient_clock, explicit_defaults)]
    fn connect_socket(
        endpoint: std::net::SocketAddr,
        rate: u32,
        max_session_seconds: u32,
    ) -> Result<Self, String> {
        let timeout = std::time::Duration::from_secs(3);
        let socket =
            std::net::TcpStream::connect_timeout(&endpoint, timeout).map_err(|e| e.to_string())?;
        socket
            .set_write_timeout(Some(timeout))
            .map_err(|e| e.to_string())?;
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|e| e.to_string())?;
        let config = tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(Some(MAX_REPLY))
            .max_frame_size(Some(MAX_REPLY))
            .max_write_buffer_size(1024 * 1024);
        let (socket, _) = tungstenite::client::client_with_config(
            format!("ws://{endpoint}/").as_str(),
            socket,
            Some(config),
        )
        .map_err(|e| e.to_string())?;
        socket
            .get_ref()
            .set_read_timeout(Some(std::time::Duration::from_millis(2)))
            .map_err(|e| e.to_string())?;
        let started = std::time::Instant::now();
        Ok(Self {
            socket,
            started,
            rate,
            frames: 0,
            input_pcm_bytes: 0,
            max_frames: u64::from(max_session_seconds) * u64::from(rate),
            finished: false,
            eof: false,
        })
    }

    #[cfg(test)]
    fn connect_loopback(
        endpoint: std::net::SocketAddr,
        max_session_seconds: u32,
    ) -> Result<Self, String> {
        Self::connect_socket(endpoint, 16_000, max_session_seconds)
    }

    /// Interleaved PCM is mixed at its actual device rate. The server's
    /// feature sample rate is selected explicitly by --sample-rate, never guessed.
    pub fn send_pcm(&mut self, bytes: &[u8], channels: u16, rate: u32) -> Result<(), String> {
        let frame_bytes = usize::from(channels) * 2;
        if self.finished
            || rate != self.rate
            || channels == 0
            || !bytes.len().is_multiple_of(frame_bytes)
        {
            return Err(
                "PCM format differs from the configured stream; use record-then-transcribe"
                    .to_owned(),
            );
        }
        let out_of_bounds = || "dictation PCM block/session exceeds its bounds".to_owned();
        let frames = bytes
            .len()
            .checked_div(frame_bytes)
            .ok_or_else(out_of_bounds)?;
        let block_frames = u64::try_from(frames).map_err(|_| out_of_bounds())?;
        if block_frames == 0
            || block_frames > u64::from(self.rate) / 2
            || self
                .frames
                .checked_add(block_frames)
                .is_none_or(|total| total > self.max_frames)
        {
            return Err(out_of_bounds());
        }
        let mut encoded = Vec::with_capacity(frames * 4);
        for frame in bytes.chunks_exact(frame_bytes) {
            let sum = frame
                .as_chunks::<2>()
                .0
                .iter()
                .map(|sample| f32::from(i16::from_le_bytes([sample[0], sample[1]])))
                .sum::<f32>();
            let sample = sum / (f32::from(channels) * 32768.0);
            encoded.extend_from_slice(&sample.to_le_bytes());
        }
        self.socket
            .send(tungstenite::Message::Binary(encoded.into()))
            .map_err(|e| e.to_string())?;
        self.frames += block_frames;
        self.input_pcm_bytes += bytes.len() as u64;
        Ok(())
    }
    pub fn input_finished(&mut self) -> Result<(), String> {
        self.finished = true;
        self.socket
            .send(tungstenite::Message::Text("Done".into()))
            .map_err(|e| e.to_string())
    }
    pub fn read(&mut self) -> Result<Option<Hypothesis>, String> {
        match self.socket.read() {
            Ok(tungstenite::Message::Text(text)) if text.as_str() == "Done!" => {
                self.eof = true;
                Ok(None)
            }
            Ok(tungstenite::Message::Text(text)) => {
                let (hypothesis, eof) =
                    decode_reply(text.as_str(), self.frames, self.rate, self.elapsed_ms())?;
                self.eof |= eof;
                Ok(hypothesis)
            }
            Ok(tungstenite::Message::Ping(_)) => {
                self.socket.flush().map_err(|e| e.to_string())?;
                Ok(None)
            }
            Ok(tungstenite::Message::Pong(_)) => Ok(None),
            Ok(_) => Err("sherpa stream closed or returned an unsupported frame".to_owned()),
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error.to_string()),
        }
    }
    pub fn is_finished(&self) -> bool {
        self.eof
    }
    /// Milliseconds since the stream started.
    pub fn elapsed_ms(&self) -> u64 {
        crate::model::views::runtime::elapsed_ms(self.started)
    }
    pub fn stats(&self) -> Stats {
        Stats {
            frames: self.frames,
            elapsed_ms: self.elapsed_ms(),
            input_pcm_bytes: self.input_pcm_bytes,
            wire_f32_bytes: self.frames * 4,
        }
    }
}

#[derive(Debug)]
pub struct Runner {
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub events: std::sync::mpsc::Receiver<Hypothesis>,
    /// The capture/stream thread; what it returns is the session's outcome.
    worker: Option<std::thread::JoinHandle<Result<Stats, String>>>,
}

impl Runner {
    pub fn cancel(&self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Release);
    }

    /// The session's outcome once its worker has finished, or `None` while
    /// it still streams. Taken once.
    pub fn finished(&mut self) -> Option<Result<Stats, String>> {
        let worker = self.worker.take_if(|worker| worker.is_finished())?;
        Some(outcome(worker))
    }

    /// Wait for a worker whose stream has ended and take its outcome.
    pub fn wait(&mut self) -> Option<Result<Stats, String>> {
        self.worker.take().map(outcome)
    }

    #[cfg(not(target_os = "android"))]
    #[allow(unknown_lints, ambient_clock)] // the session's latency clock restarts with capture
    pub fn start(
        mut connection: Connection,
        audio: crate::model::audio::Stream,
        channels: u16,
        rate: u32,
    ) -> Result<Self, String> {
        if rate != connection.rate {
            return Err("microphone does not supply the configured 16 kHz stream; voice recording remains available".to_owned());
        }
        connection.started = std::time::Instant::now();
        let (sender, events) = std::sync::mpsc::sync_channel(64);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = cancel.clone();
        let worker = std::thread::Builder::new()
            .name("mneme-live-dictation".to_owned())
            .spawn(move || stream_loop(&mut connection, &audio, &stop, &sender, (channels, rate)))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            cancel,
            events,
            worker: Some(worker),
        })
    }
}

#[cfg(not(target_os = "android"))]
fn stream_loop(
    connection: &mut Connection,
    audio: &crate::model::audio::Stream,
    stop: &std::sync::atomic::AtomicBool,
    sender: &std::sync::mpsc::SyncSender<Hypothesis>,
    (channels, rate): (u16, u32),
) -> Result<Stats, String> {
    let interrupted = "microphone was interrupted; no late insertion is permitted";
    loop {
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            return Ok(connection.stats());
        }
        if audio.is_interrupted() {
            return Err(interrupted.to_owned());
        }
        if audio.lost_samples() != 0 {
            return Err(
                "live PCM queue overflowed or capture lost samples; dictation interrupted, WAV recovery remains available"
                    .to_owned(),
            );
        }
        match audio.recv_timeout(std::time::Duration::from_millis(10)) {
            Ok(chunk) => {
                if stop.load(std::sync::atomic::Ordering::Acquire) {
                    return Ok(connection.stats());
                }
                if audio.is_interrupted() {
                    return Err(interrupted.to_owned());
                }
                if chunk.start_frame != connection.frames {
                    return Err("live PCM has an original-time gap".to_owned());
                }
                connection.send_pcm(chunk.bytes.as_slice(), channels, rate)?;
                let delivered_ms = super::frame_ms(connection.frames, rate)?;
                let backlog = connection.elapsed_ms().saturating_sub(delivered_ms);
                if backlog > MAX_PENDING_AUDIO_MS {
                    return Err(
                        "PCM delivery fell more than four seconds behind capture".to_owned()
                    );
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                if stop.load(std::sync::atomic::Ordering::Acquire) {
                    return Ok(connection.stats());
                }
                return Err(interrupted.to_owned());
            }
        }
        // Bounded work per pass also prevents a noisy peer starving capture.
        for _ in 0..16 {
            if stop.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(connection.stats());
            }
            if audio.is_interrupted() {
                return Err(interrupted.to_owned());
            }
            let Some(result) = connection.read()? else {
                break;
            };
            if stop.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(connection.stats());
            }
            if audio.is_interrupted() {
                return Err(interrupted.to_owned());
            }
            sender
                .try_send(result)
                .map_err(|_| "dictation result queue is full or detached".to_owned())?;
        }
    }
}

/// A worker's outcome; one that panicked reports that as its error.
fn outcome(worker: std::thread::JoinHandle<Result<Stats, String>>) -> Result<Stats, String> {
    match worker.join() {
        Ok(outcome) => outcome,
        Err(_) => Err("the dictation worker stopped unexpectedly".to_owned()),
    }
}

impl Drop for Runner {
    /// Cancellation stops the worker within one capture poll; it then exits
    /// on its own, so dropping never blocks on it.
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn revisions_and_finals_keep_the_original_clock_including_silence() {
        let partial = decode_reply(
            r#"{"text":"Alice sixty","segment":3,"start_time":7.5,"is_final":false}"#,
            160_000,
            16_000,
            10_200,
        )
        .expect("partial reply")
        .0
        .expect("partial hypothesis");
        let final_text = decode_reply(
            r#"{"text":"Alice sixteen","segment":3,"start_time":7.5,"is_final":true}"#,
            176_000,
            16_000,
            11_200,
        )
        .expect("final reply")
        .0
        .expect("final hypothesis");
        assert_eq!(
            (partial.sequence, partial.start_frame, partial.end_frame),
            (3, 120_000, 160_000)
        );
        assert_eq!(
            (
                final_text.sequence,
                final_text.start_frame,
                final_text.end_frame
            ),
            (3, 120_000, 176_000)
        );
        assert!(!partial.is_final);
        assert!(final_text.is_final);
        assert_eq!(final_text.elapsed_ms, 11_200);
    }

    #[test]
    fn server_tail_padding_never_becomes_retained_original_time() {
        let (empty, eof) = decode_reply(
            r#"{"text":"","segment":2,"start_time":12.8,"is_final":true,"is_eof":true}"#,
            160_000,
            16_000,
            11_000,
        )
        .expect("empty padded tail");
        assert!(empty.is_none());
        assert!(eof);
        assert!(decode_reply(r#"{"text":"invented beyond the original","segment":2,"start_time":12.8,"is_final":true,"is_eof":true}"#,
            160_000, 16_000, 11_000).is_err());
    }

    #[test]
    fn text_and_time_bounds_refuse_malformed_endpoint_answers() {
        let oversized = serde_json::json!({"text":"x".repeat(super::super::MAX_UTTERANCE_BYTES + 1),
            "segment":0,"start_time":0,"is_final":true});
        assert!(decode_reply(&oversized.to_string(), 16_000, 16_000, 1000).is_err());
        assert!(
            decode_reply(
                r#"{"text":"outside","segment":0,"start_time":-1,"is_final":true}"#,
                16_000,
                16_000,
                1000
            )
            .is_err()
        );
    }

    #[cfg(not(target_os = "android"))]
    fn chunk(start_frame: u64, frames: u64) -> crate::model::audio::Chunk {
        crate::model::audio::Chunk {
            start_frame,
            frames,
            bytes: std::sync::Arc::new(vec![0_u8; (frames as usize) * 2]),
        }
    }

    #[cfg(not(target_os = "android"))]
    fn spawn_ws_echo(
        received_frames: std::sync::Arc<std::sync::atomic::AtomicU64>,
        reply_on_chunk: &'static str,
    ) -> (std::net::SocketAddr, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let addr = listener.local_addr().expect("local addr");
        let handle = std::thread::spawn(move || {
            let Ok((stream, _)) = listener.accept() else {
                return;
            };
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(50)));
            let Ok(mut ws) = tungstenite::accept(stream) else {
                return;
            };
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
            while std::time::Instant::now() < deadline {
                match ws.read() {
                    Ok(tungstenite::Message::Binary(payload)) => {
                        let frames = (payload.len() / 4) as u64;
                        received_frames.fetch_add(frames, std::sync::atomic::Ordering::Release);
                        if !reply_on_chunk.is_empty() {
                            let _ = ws.send(tungstenite::Message::Text(reply_on_chunk.into()));
                        }
                    }
                    Ok(tungstenite::Message::Close(_)) => break,
                    Ok(_) => {}
                    Err(tungstenite::Error::Io(e))
                        if matches!(
                            e.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                        ) => {}
                    Err(_) => break,
                }
            }
        });
        (addr, handle)
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn cancel_fences_runner_without_forwarding_post_cancel_frames_or_replies() {
        let received = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (addr, server) = spawn_ws_echo(
            received.clone(),
            r#"{"text":"late reply","segment":0,"start_time":0.0,"is_final":true}"#,
        );
        let connection = Connection::connect_loopback(addr, 30).expect("connect");
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stream = crate::model::audio::Stream::for_test(rx, lost, interrupted);
        let mut runner = Runner::start(connection, stream, 1, 16_000).expect("start runner");

        // Cancel before pushing any chunk; post-cancel frames must never be forwarded.
        runner.cancel();
        let stats = runner.wait().expect("worker handle").expect("clean cancel");
        let _ = tx.try_send(chunk(0, 1600));
        assert_eq!(stats.frames, 0);
        assert_eq!(received.load(std::sync::atomic::Ordering::Acquire), 0);
        assert!(runner.events.try_recv().is_err());
        drop(tx);
        let _ = server.join();
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn device_interruption_stops_runner_without_forwarding_buffered_frames() {
        let received = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (addr, server) = spawn_ws_echo(
            received.clone(),
            r#"{"text":"post disconnect","segment":0,"start_time":0.0,"is_final":true}"#,
        );
        let connection = Connection::connect_loopback(addr, 30).expect("connect");
        let (tx, rx) = std::sync::mpsc::sync_channel(8);
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        // Queue a chunk AND mark the stream interrupted before starting: the runner must
        // refuse buffered post-disconnect frames instead of sending them to the backend.
        tx.send(chunk(0, 1600)).expect("buffered chunk");
        let stream = crate::model::audio::Stream::for_test(rx, lost, interrupted);
        let mut runner = Runner::start(connection, stream, 1, 16_000).expect("start runner");

        let outcome = runner.wait().expect("worker handle");
        assert!(
            outcome
                .as_ref()
                .is_err_and(|error| error.contains("microphone was interrupted")),
            "expected interruption error, got {outcome:?}"
        );
        assert_eq!(received.load(std::sync::atomic::Ordering::Acquire), 0);
        assert!(runner.events.try_recv().is_err());
        drop(tx);
        let _ = server.join();
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn channel_disconnect_and_lost_samples_interrupt_runner() {
        for simulate_loss in [false, true] {
            let received = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let (addr, server) = spawn_ws_echo(received, "");
            let connection = Connection::connect_loopback(addr, 30).expect("connect");
            let (tx, rx) = std::sync::mpsc::sync_channel(8);
            let lost = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(if simulate_loss {
                16
            } else {
                0
            }));
            let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let stream = crate::model::audio::Stream::for_test(rx, lost, interrupted);
            let mut runner = Runner::start(connection, stream, 1, 16_000).expect("start runner");
            if !simulate_loss {
                drop(tx);
            }
            let outcome = runner.wait().expect("worker handle");
            assert!(outcome.is_err(), "expected interruption error");
            let _ = server.join();
        }
    }
}
