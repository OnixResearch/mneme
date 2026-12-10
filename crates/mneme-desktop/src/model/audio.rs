//! Audio originals: what an imported or recorded original holds, and
//! playback of one interval of a retained original.
//!
//! An original is admitted only when it decodes completely as WAV, FLAC, MP3
//! or Ogg Vorbis within the bounds below; its duration is what decoded, not
//! what a header claims. A player plays one interval of one original at a
//! time, so a transcript segment can be heard where it was recognized, and
//! stops at the interval's end. A machine without an audio output reports
//! that instead of playing.

pub mod diarization;
pub mod meetings;
mod pcm;

pub use pcm::{DecodedPcm, mono_samples};

/// The largest audio original admitted, the most one recognition unit reads.
pub const MAX_AUDIO_BYTES: usize = 256 * 1024 * 1024;
/// The largest audio file read for import, in bytes: the same bound, checked
/// on the file's length before it is read.
pub const MAX_AUDIO_FILE_BYTES: u64 = 256 * 1024 * 1024;
/// The longest audio original admitted: four hours.
pub const MAX_AUDIO_MS: u64 = 4 * 60 * 60 * 1000;
/// The most channels an admitted original has.
pub const MAX_AUDIO_CHANNELS: u16 = 8;
const MS_PER_SECOND: u128 = 1000;

/// What an admitted audio original holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub media_type: &'static str,
    pub channels: u16,
    pub sample_rate: u32,
    /// The decoded duration in milliseconds.
    pub duration_ms: u64,
}

/// The media type an original's leading bytes declare, among the formats the
/// decoder reads.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    let is_wav = bytes.get(..4) == Some(&b"RIFF"[..]) && bytes.get(8..12) == Some(&b"WAVE"[..]);
    let is_mpeg_frame = matches!(bytes, [0xff, second, ..] if second & 0xe0 == 0xe0);
    if is_wav {
        Some("audio/wav")
    } else if bytes.starts_with(b"fLaC") {
        Some("audio/flac")
    } else if bytes.starts_with(b"OggS") {
        Some("audio/ogg")
    } else if bytes.starts_with(b"ID3") || is_mpeg_frame {
        Some("audio/mpeg")
    } else {
        None
    }
}

/// Decode an original completely and report what it holds, or why it is not
/// admitted.
pub fn probe(bytes: &[u8]) -> Result<Probe, String> {
    let media_type = sniff(bytes).ok_or("the file is not WAV, FLAC, MP3 or Ogg Vorbis audio")?;
    if bytes.len() > MAX_AUDIO_BYTES {
        return Err(format!(
            "the audio is larger than the {MAX_AUDIO_BYTES}-byte bound"
        ));
    }
    let (channels, sample_rate, samples) = pcm::decode(bytes)?;
    if channels > MAX_AUDIO_CHANNELS {
        return Err(format!(
            "the audio has {channels} channels; at most {MAX_AUDIO_CHANNELS} are admitted"
        ));
    }
    let per_second = u128::from(sample_rate).saturating_mul(u128::from(channels));
    let duration_ms = u128::from(samples)
        .saturating_mul(MS_PER_SECOND)
        .checked_div(per_second)
        .and_then(|ms| u64::try_from(ms).ok())
        .ok_or("the audio declares no sample rate")?;
    if duration_ms == 0 {
        return Err("the audio holds no sound".to_owned());
    }
    if duration_ms > MAX_AUDIO_MS {
        return Err("the audio is longer than four hours".to_owned());
    }
    Ok(Probe {
        media_type,
        channels,
        sample_rate,
        duration_ms,
    })
}

/// Milliseconds of audio one loudness measure covers.
const PLAN_FRAME_MS: u64 = 10;
/// Frames of the stretch whose loudness places a unit's end: 150 ms, so the
/// end falls in the middle of a pause rather than at its edge.
const PLAN_QUIET_FRAMES: u16 = 15;
/// The most units a plan makes: the engine's bound on a job's units.
const MAX_PLANNED_UNITS: usize = 10_000;
/// The shortest unit, and how far a unit's end moves to the quietest point
/// when no pause is near.
const PLAN_SEARCH_MS: u64 = 1000;
/// A pause is at most this share of the recording's speech level: about
/// 17 dB below it.
const PLAN_PAUSE_SHARE: f32 = 0.02;
/// The percentile of frame loudness taken as the recording's speech level.
const PLAN_SPEECH_PERCENTILE: usize = 90;
/// A pause is at most this multiple of the recording's noise floor: about
/// 6 dB above it, so a quiet syllable in a noisy room is not one.
const PLAN_PAUSE_OVER_NOISE: f32 = 4.0;
/// The percentile of frame loudness taken as the recording's noise floor.
const PLAN_NOISE_PERCENTILE: usize = 10;

/// Where an audio original's recognition units end, in its ticks: about
/// every `chunk_ms`, each end placed in the pause nearest that point, up to
/// half a unit away, or, without a pause, at the quietest 150 ms within a
/// second of it; the last at the original's end. A pause is a 150 ms stretch
/// near the recording's noise floor and well below its speech. A unit cut
/// inside speech makes a recognizer finish the phrase on both sides of the
/// cut.
pub fn unit_ends(
    original: Vec<u8>,
    (duration_ticks, time_base): (u64, mneme_core::TimeBase),
    chunk_ms: u64,
) -> Result<Vec<u64>, String> {
    let ticks_per_ms = |ms: u64| {
        u128::from(ms)
            .checked_mul(u128::from(time_base.denominator()))
            .and_then(|scaled| {
                scaled.checked_div(u128::from(time_base.numerator()).saturating_mul(MS_PER_SECOND))
            })
            .and_then(|ticks| u64::try_from(ticks).ok())
    };
    let duration_ms = u128::from(duration_ticks)
        .checked_mul(u128::from(time_base.numerator()).saturating_mul(MS_PER_SECOND))
        .and_then(|scaled| scaled.checked_div(u128::from(time_base.denominator())))
        .and_then(|ms| u64::try_from(ms).ok())
        .ok_or("the original's duration cannot be measured")?;
    let loudness = pcm::loudness(original, PLAN_FRAME_MS)?;
    let quiet = quiet_ends(&loudness, duration_ms, chunk_ms);
    let mut ends = Vec::with_capacity(quiet.len().saturating_add(1));
    for end_ms in quiet {
        let Some(tick) = ticks_per_ms(end_ms) else {
            continue;
        };
        let is_after = ends.last().is_none_or(|last| tick > *last);
        if is_after && tick < duration_ticks {
            ends.push(tick);
        }
    }
    ends.push(duration_ticks);
    Ok(ends)
}

/// Unit ends in milliseconds, before the original's end: each about
/// `chunk_ms` after the last, in the middle of the pause nearest that point
/// within half a unit, else of the quietest [`PLAN_QUIET_FRAMES`] frames
/// within [`PLAN_SEARCH_MS`] of it; no unit, the last included, is shorter
/// than [`PLAN_SEARCH_MS`].
pub fn quiet_ends(loudness: &[f32], duration_ms: u64, chunk_ms: u64) -> Vec<u64> {
    let pause = pause_level(loudness);
    let reach = (chunk_ms / 2).max(PLAN_SEARCH_MS);
    let expected = duration_ms
        .checked_div(chunk_ms)
        .and_then(|count| usize::try_from(count).ok());
    let mut ends = expected.map_or_else(Vec::new, |count| {
        Vec::with_capacity(count.min(MAX_PLANNED_UNITS))
    });
    let mut last = 0_u64;
    loop {
        let nominal = last.saturating_add(chunk_ms);
        let latest = duration_ms.saturating_sub(PLAN_SEARCH_MS);
        if chunk_ms == 0 || nominal >= latest || ends.len() >= MAX_PLANNED_UNITS {
            return ends;
        }
        let earliest = last.saturating_add(PLAN_SEARCH_MS);
        let wide = (
            nominal.saturating_sub(reach).max(earliest),
            nominal.saturating_add(reach).min(latest),
        );
        let near = (
            nominal.saturating_sub(PLAN_SEARCH_MS).max(earliest),
            nominal.saturating_add(PLAN_SEARCH_MS).min(latest),
        );
        let end = quietest(loudness, wide, nominal, Some(pause))
            .or_else(|| quietest(loudness, near, nominal, None))
            .unwrap_or(nominal);
        ends.push(end);
        last = end;
    }
}

/// The loudness at or below which a stretch is a pause: near the
/// recording's noise floor and well below its speech.
fn pause_level(loudness: &[f32]) -> f32 {
    let mut sorted = loudness.to_vec();
    sorted.sort_by(f32::total_cmp);
    let percentile = |percent: usize| {
        let index = sorted
            .len()
            .saturating_mul(percent)
            .checked_div(100)
            .unwrap_or(0)
            .min(sorted.len().saturating_sub(1));
        sorted.get(index).copied().unwrap_or(0.0)
    };
    let over_noise = percentile(PLAN_NOISE_PERCENTILE) * PLAN_PAUSE_OVER_NOISE;
    let under_speech = percentile(PLAN_SPEECH_PERCENTILE) * PLAN_PAUSE_SHARE;
    over_noise.min(under_speech)
}

/// The middle of the stretch whose middle lies in `[from, to]`: with
/// `pause`, the pause nearest `nominal`, a stretch whose mean loudness is
/// at most `pause`; without, the quietest, the nearest of equally quiet ones.
fn quietest(
    loudness: &[f32],
    (from, to): (u64, u64),
    nominal: u64,
    pause: Option<f32>,
) -> Option<u64> {
    let half_ms = PLAN_FRAME_MS.saturating_mul(u64::from(PLAN_QUIET_FRAMES / 2));
    let first = usize::try_from(from.saturating_sub(half_ms) / PLAN_FRAME_MS).ok()?;
    let last = usize::try_from(to.saturating_sub(half_ms) / PLAN_FRAME_MS).ok()?;
    let mut best: Option<(f32, u64, u64)> = None;
    for start in first..=last {
        let Some(stretch) =
            loudness.get(start..start.saturating_add(usize::from(PLAN_QUIET_FRAMES)))
        else {
            continue;
        };
        let energy: f32 = stretch.iter().sum();
        let is_pause = pause.is_none_or(|level| energy <= level * f32::from(PLAN_QUIET_FRAMES));
        if !is_pause {
            continue;
        }
        // Among pauses only nearness counts; otherwise quietness, then nearness.
        let energy = if pause.is_some() { 0.0 } else { energy };
        let middle = u64::try_from(start)
            .ok()?
            .saturating_mul(PLAN_FRAME_MS)
            .saturating_add(half_ms);
        let distance = middle.abs_diff(nominal);
        let is_better = best.is_none_or(|(quietest, _, nearest)| {
            energy < quietest || (energy <= quietest && distance < nearest)
        });
        if is_better {
            best = Some((energy, middle, distance));
        }
    }
    best.map(|(_, middle, _)| middle)
}

/// An interval of an audio original, in seconds from its start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub capture: mneme_core::SourcePin,
    pub start_seconds: f64,
    pub end_seconds: f64,
}

impl Interval {
    /// The interval a recognized audio location names, when its time base is
    /// usable.
    pub fn of_location(
        capture: mneme_core::SourcePin,
        location: &mneme_core::MediaLocation,
    ) -> Option<Self> {
        match location {
            mneme_core::MediaLocation::Audio {
                start_tick,
                end_tick,
                time_base,
                ..
            } => Some(Interval {
                capture,
                start_seconds: seconds(*start_tick, *time_base)?,
                end_seconds: seconds(*end_tick, *time_base)?,
            }),
            mneme_core::MediaLocation::PageRegion { .. }
            | mneme_core::MediaLocation::InkStrokes { .. } => None,
        }
    }
}

/// Ticks in seconds under a rational time base.
pub fn seconds(ticks: u64, time_base: mneme_core::TimeBase) -> Option<f64> {
    let denominator = time_base.denominator();
    if denominator == 0 {
        return None;
    }
    #[allow(unknown_lints, lossy_cast)] // seconds are shown and sought, never stored
    let value = ticks as f64 * time_base.numerator() as f64 / denominator as f64;
    value.is_finite().then_some(value)
}

/// What a player is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    /// Playing `interval`, at `position_seconds` from the original's start.
    Playing {
        interval: Interval,
        position_seconds: f64,
    },
}

const WAV_HEADER_BYTES: usize = 44;
const PCM_BITS: u16 = 16;
const PCM_BYTES: u16 = 2;

/// A recording that ended, as a finished WAV file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub path: std::path::PathBuf,
    pub channels: u16,
    pub sample_rate: u32,
    /// Interleaved samples written.
    pub samples: u64,
    /// The input stopped before it was asked to: the recording holds what
    /// was heard until then.
    pub is_cut_short: bool,
    /// The microphone failed, so the recorded bytes cannot establish a clock.
    pub has_input_error: bool,
    /// Samples heard but not written because the disk fell behind; the
    /// recording is shorter than the time it took by these.
    pub lost_samples: u64,
    /// The input stopped answering and the recording was finished from what
    /// had been written.
    pub is_unresponsive: bool,
}

impl Recorded {
    /// Whole audio frames written: interleaved samples per channel.
    pub fn frames(&self) -> Result<u64, String> {
        self.samples
            .checked_div(u64::from(self.channels))
            .ok_or_else(|| "the recording declares no channels".to_owned())
    }

    pub(super) fn check_clock(&self) -> Result<(), &'static str> {
        if self.has_input_error {
            Err("microphone was interrupted")
        } else if self.is_unresponsive {
            Err("microphone did not close")
        } else if self.lost_samples != 0 {
            Err("capture lost samples")
        } else {
            Ok(())
        }
    }
}

/// One bounded, contiguous block of little-endian signed 16-bit PCM from a
/// recording, with its start in interleaved audio frames.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub start_frame: u64,
    pub frames: u64,
    pub bytes: std::sync::Arc<Vec<u8>>,
}

/// Error reported when a pending microphone opening is cancelled before capture starts.
pub const CANCELLED_OPEN_ERROR: &str = "dictation was cancelled while input opened";

/// Live PCM delivery. A nonzero lost-sample count or interruption means the
/// recognizer must stop consuming this stream; the WAV recording continues
/// independently.
pub struct Stream {
    chunks: std::sync::mpsc::Receiver<Chunk>,
    lost_samples: std::sync::Arc<std::sync::atomic::AtomicU64>,
    interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Stream {
    /// Wait for one chunk without allowing the queue to grow beyond its cap.
    pub fn recv_timeout(
        &self,
        timeout: std::time::Duration,
    ) -> Result<Chunk, std::sync::mpsc::RecvTimeoutError> {
        self.chunks.recv_timeout(timeout)
    }

    /// Samples which could not be written to either bounded stream queue.
    pub fn lost_samples(&self) -> u64 {
        self.lost_samples.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Whether the underlying input reported an error or stream loss.
    pub fn is_interrupted(&self) -> bool {
        self.interrupted.load(std::sync::atomic::Ordering::Acquire)
    }

    #[cfg(test)]
    pub(crate) fn for_test(
        chunks: std::sync::mpsc::Receiver<Chunk>,
        lost_samples: std::sync::Arc<std::sync::atomic::AtomicU64>,
        interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            chunks,
            lost_samples,
            interrupted,
        }
    }
}

/// How long Stop waits for the recording thread to finish its file.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// A recording in progress, written to its file as it is heard.
pub struct Recording {
    path: std::path::PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    samples: std::sync::Arc<std::sync::atomic::AtomicU64>,
    rate: (u16, u32),
    /// The recording thread's result once it has finished the file.
    done: std::sync::mpsc::Receiver<Result<Recorded, String>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        // A failed journal/draft write or a closing window must not leave a
        // detached input recording for the rest of its four-hour bound.
        self.stop.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl std::fmt::Debug for Recording {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Recording")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl Recording {
    /// The file the recording is written to.
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Actual input format, not the preferred format requested from a device.
    pub fn format(&self) -> (u16, u32) {
        self.rate
    }

    /// Record the default input into a new WAV file at `path`. Only one native
    /// recording in this process can own the input at a time.
    pub fn start(path: std::path::PathBuf) -> Result<Recording, String> {
        imp::start_recording(path)
    }

    /// Start a normal recoverable WAV recording and expose a bounded PCM
    /// stream for incremental recognition. A slow recognizer is reported as
    /// stream loss instead of growing an unbounded queue or altering the WAV.
    /// This shares the same input reservation as [`Self::start`].
    pub fn start_streaming(path: std::path::PathBuf) -> Result<(Recording, Stream), String> {
        Self::start_streaming_cancellable(
            path,
            std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
    }

    /// Start a streaming capture whose pending microphone opening observes
    /// `cancel`. If `cancel` becomes true before or while the input opens, the
    /// late device is closed immediately without creating capture bytes and the
    /// input lease is held until that close finishes.
    pub fn start_streaming_cancellable(
        path: std::path::PathBuf,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<(Recording, Stream), String> {
        imp::start_streaming_cancellable(path, cancel)
    }

    /// Seconds recorded so far.
    pub fn seconds(&self) -> f64 {
        let (channels, rate) = self.rate;
        let samples = self.samples.load(std::sync::atomic::Ordering::Relaxed);
        let per_second = u64::from(rate).saturating_mul(u64::from(channels)).max(1);
        #[allow(unknown_lints, lossy_cast)] // a duration shown to the reader
        let seconds = samples as f64 / per_second as f64;
        seconds
    }

    /// Stop recording and finish the file. An input that stopped answering
    /// never lets its thread finish; after [`STOP_WAIT`] the recording is
    /// what was written, recovered as a recording the program stopped
    /// during is.
    pub fn stop(mut self) -> Result<Recorded, String> {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        match self.done.recv_timeout(STOP_WAIT) {
            Ok(result) => {
                // The thread has sent its last word; it ends at once.
                if self
                    .thread
                    .take()
                    .is_some_and(|thread| thread.join().is_err())
                {
                    return Err("the recording thread failed".to_owned());
                }
                result
            }
            Err(_) => {
                // The thread waits on an input that stopped answering; it is
                // left to end when the input does.
                drop(self.thread.take());
                let (channels, sample_rate) = self.rate;
                Ok(Recorded {
                    path: std::mem::take(&mut self.path),
                    channels,
                    sample_rate,
                    samples: self.samples.load(std::sync::atomic::Ordering::Relaxed),
                    is_cut_short: true,
                    has_input_error: false,
                    lost_samples: 0,
                    is_unresponsive: true,
                })
            }
        }
    }
}

/// Where recordings of the vault rooted at `workspace` are written while
/// they are made: `$XDG_STATE_HOME/mneme/recordings/<vault>`, else under
/// `$HOME/.local/state`. A recording left there when the program stopped is
/// recovered into the same vault.
#[allow(unknown_lints, ambient_env)] // the desktop's state directory boundary
pub fn recordings_directory(workspace: &std::path::Path) -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .filter(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| std::path::PathBuf::from(home).join(".local").join("state"))
        })?;
    // The same vault reached by another path is the same vault.
    let workspace = workspace
        .canonicalize()
        .unwrap_or_else(|_| workspace.to_path_buf());
    let vault =
        mneme_core::ContentDigest::of_source_bytes(workspace.as_os_str().as_encoded_bytes())
            .to_hex();
    Some(
        base.join("mneme")
            .join("recordings")
            .join(vault.get(..16).unwrap_or(&vault)),
    )
}

/// The header of a 16-bit PCM WAV file holding `data_bytes` of samples.
fn wav_header(channels: u16, sample_rate: u32, data_bytes: u32) -> Vec<u8> {
    let frame_bytes = channels.saturating_mul(PCM_BYTES);
    let mut header = Vec::with_capacity(WAV_HEADER_BYTES);
    header.extend_from_slice(b"RIFF");
    header.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    header.extend_from_slice(b"WAVEfmt ");
    header.extend_from_slice(&16_u32.to_le_bytes());
    header.extend_from_slice(&1_u16.to_le_bytes());
    header.extend_from_slice(&channels.to_le_bytes());
    header.extend_from_slice(&sample_rate.to_le_bytes());
    header.extend_from_slice(
        &sample_rate
            .saturating_mul(u32::from(frame_bytes))
            .to_le_bytes(),
    );
    header.extend_from_slice(&frame_bytes.to_le_bytes());
    header.extend_from_slice(&PCM_BITS.to_le_bytes());
    header.extend_from_slice(b"data");
    header.extend_from_slice(&data_bytes.to_le_bytes());
    header
}

/// A recording file left behind when the program stopped, as a finished WAV:
/// its header counts the whole frames it holds. `None` when it holds none.
pub fn recovered_wav(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    let format = bytes.get(..WAV_HEADER_BYTES)?;
    let channels = u16::from_le_bytes([*format.get(22)?, *format.get(23)?]);
    let sample_rate = u32::from_le_bytes([
        *format.get(24)?,
        *format.get(25)?,
        *format.get(26)?,
        *format.get(27)?,
    ]);
    let frame_bytes = usize::from(channels.saturating_mul(PCM_BYTES));
    let data = bytes.len().checked_sub(WAV_HEADER_BYTES)?;
    let whole = data.checked_sub(data.checked_rem(frame_bytes)?)?;
    if whole == 0 {
        return None;
    }
    bytes.truncate(WAV_HEADER_BYTES.saturating_add(whole));
    let header = wav_header(channels, sample_rate, u32::try_from(whole).ok()?);
    bytes.get_mut(..WAV_HEADER_BYTES)?.copy_from_slice(&header);
    Some(bytes)
}

/// One sample as signed 16-bit PCM.
fn pcm(sample: f32) -> i16 {
    let scaled = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round();
    #[allow(unknown_lints, lossy_cast)] // clamped to the i16 range above
    let value = scaled as i16;
    value
}

/// One output and at most one interval playing on it.
#[derive(Default)]
pub struct Player {
    inner: imp::Player,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Player")
    }
}

impl Player {
    /// Play `interval` of the original `bytes`, replacing what was playing.
    pub fn play(&mut self, interval: Interval, bytes: Vec<u8>) -> Result<(), String> {
        self.inner.play(interval, bytes)
    }

    /// Stop playing.
    pub fn stop(&mut self) {
        self.inner.stop();
    }

    /// The player's state, after stopping at the end of its interval.
    pub fn poll(&mut self) -> State {
        self.inner.poll()
    }
}

#[cfg(not(target_os = "android"))]
mod imp {
    /// Samples written to a recording at a time, so little is lost when the
    /// program stops abruptly.
    const RECORDING_CHUNK_SAMPLES: usize = 4096;
    /// Chunks waiting for the disk: about a minute of 16 kHz mono, so a
    /// slow disk never stops the input being drained.
    const WRITE_QUEUE_CHUNKS: usize = 256;
    /// Chunks waiting for a recognizer: about four seconds at 16 kHz mono.
    const STREAM_QUEUE_CHUNKS: usize = 16;
    /// Channel counts a recording asks the input for, in order: speech needs one.
    const RECORDING_CHANNELS: [u16; 2] = [1, 2];
    /// Sample rates a recording asks the input for, in order: 16 kHz is the
    /// recognizer's own rate and keeps an hour of 16-bit mono to 115 MB; the
    /// input's own configuration is kept when it supports none of them.
    const RECORDING_RATES: [u32; 3] = [16_000, 48_000, 44_100];

    static DEFAULT_INPUT_BUSY: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    /// The recorder thread owns this through native input teardown, even when
    /// the caller stops waiting for it.
    struct InputLease;

    impl InputLease {
        fn acquire() -> Result<Self, String> {
            DEFAULT_INPUT_BUSY
                .compare_exchange(
                    false,
                    true,
                    std::sync::atomic::Ordering::Acquire,
                    std::sync::atomic::Ordering::Relaxed,
                )
                .map(|_| Self)
                .map_err(|_| "the microphone is still in use by another Mneme recording".to_owned())
        }
    }

    impl Drop for InputLease {
        fn drop(&mut self) {
            DEFAULT_INPUT_BUSY.store(false, std::sync::atomic::Ordering::Release);
        }
    }

    trait InputSource: Iterator<Item = f32> {
        fn channels(&self) -> u16;
        fn sample_rate(&self) -> u32;
    }

    impl InputSource for rodio::microphone::Microphone {
        fn channels(&self) -> u16 {
            rodio::Source::channels(self).get()
        }

        fn sample_rate(&self) -> u32 {
            rodio::Source::sample_rate(self).get()
        }
    }

    struct StreamSink {
        sender: std::sync::mpsc::SyncSender<super::Chunk>,
        lost: std::sync::Arc<std::sync::atomic::AtomicU64>,
        interrupted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    /// Open the default input, then write what it hears to `path` until
    /// asked to stop.
    pub(super) fn start_recording(path: std::path::PathBuf) -> Result<super::Recording, String> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        start_with(InputLease::acquire()?, path, stop, None, open_microphone)
    }

    /// Open the default input and expose the same samples to a bounded stream,
    /// observing `cancel` while the microphone is opening.
    pub(super) fn start_streaming_cancellable(
        path: std::path::PathBuf,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<(super::Recording, super::Stream), String> {
        let input = InputLease::acquire()?;
        let (sender, chunks) = std::sync::mpsc::sync_channel(STREAM_QUEUE_CHUNKS);
        let lost_samples = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let sink = StreamSink {
            sender,
            lost: lost_samples.clone(),
            interrupted: interrupted.clone(),
        };
        let recording = start_with(input, path, cancel, Some(sink), open_microphone)?;
        Ok((
            recording,
            super::Stream {
                chunks,
                lost_samples,
                interrupted,
            },
        ))
    }

    /// Shared recorder construction for ordinary and live-stream captures.
    fn start_with<S, F>(
        input: InputLease,
        path: std::path::PathBuf,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        stream: Option<StreamSink>,
        open: F,
    ) -> Result<super::Recording, String>
    where
        S: InputSource,
        F: FnOnce() -> Result<S, String> + Send + 'static,
    {
        let samples = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (ready, opened) = std::sync::mpsc::sync_channel::<Result<(u16, u32), String>>(1);
        let (finished, done) = std::sync::mpsc::sync_channel::<Result<super::Recorded, String>>(1);
        let thread = {
            let (path, stop, samples) = (path.clone(), stop.clone(), samples.clone());
            spawn_recorder(input, finished, move || {
                record_with(&path, (&stop, &samples), &ready, stream, open)
            })?
        };
        let rate = opened
            .recv()
            .map_err(|_| "the recording could not start: its thread ended".to_owned())??;
        Ok(super::Recording {
            path,
            stop,
            samples,
            rate,
            done,
            thread: Some(thread),
        })
    }

    fn spawn_recorder(
        input: InputLease,
        finished: std::sync::mpsc::SyncSender<Result<super::Recorded, String>>,
        run: impl FnOnce() -> Result<super::Recorded, String> + Send + 'static,
    ) -> Result<std::thread::JoinHandle<()>, String> {
        std::thread::Builder::new()
            .name("mneme-recording".to_owned())
            .spawn(move || {
                let result = run();
                drop(input);
                // Nobody waits once a stop gave up on an unanswering input.
                if finished.send(result).is_err() {
                    eprintln!("a recording finished after it was given up");
                }
            })
            .map_err(|error| format!("the recording could not start: {error}"))
    }

    /// An error and the errors it wraps: the audio stack's outermost message
    /// alone ("Could not open microphone") does not say why.
    fn with_causes(error: &dyn std::error::Error) -> String {
        let mut message = error.to_string();
        let mut cause = error.source();
        while let Some(inner) = cause {
            message.push_str(": ");
            message.push_str(&inner.to_string());
            cause = inner.source();
        }
        message
    }

    /// The recording thread: the input is opened here, since its stream stays
    /// on the thread that opened it. If `stop` is already set before or right
    /// after opening completes, the device is dropped immediately without
    /// creating capture bytes, while the input lease stays held until teardown.
    fn record_with<S, F>(
        path: &std::path::Path,
        (stop, written): (
            &std::sync::atomic::AtomicBool,
            &std::sync::atomic::AtomicU64,
        ),
        ready: &std::sync::mpsc::SyncSender<Result<(u16, u32), String>>,
        stream: Option<StreamSink>,
        open: F,
    ) -> Result<super::Recorded, String>
    where
        S: InputSource,
        F: FnOnce() -> Result<S, String>,
    {
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            return Err(refuse(ready, super::CANCELLED_OPEN_ERROR.to_owned()));
        }
        let microphone = open().map_err(|error| refuse(ready, error))?;
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            drop(microphone);
            return Err(refuse(ready, super::CANCELLED_OPEN_ERROR.to_owned()));
        }
        let channels = microphone.channels();
        let sample_rate = microphone.sample_rate();
        let file =
            create_file(path, channels, sample_rate).map_err(|error| refuse(ready, error))?;
        if ready.send(Ok((channels, sample_rate))).is_err() {
            drop(file);
            if let Err(error) = std::fs::remove_file(path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("failed to remove abandoned recording: {error}");
            }
            drop(microphone);
            return Err("the recording was abandoned".to_owned());
        }
        let max_samples = maximum_samples(channels, sample_rate)?;
        let heard = capture(
            microphone,
            file,
            (stop, written),
            (channels, max_samples),
            stream.as_ref(),
        )?;
        let mut file = heard.file;
        finish(&mut file, (channels, sample_rate), heard.samples)?;
        Ok(super::Recorded {
            path: path.to_path_buf(),
            channels,
            sample_rate,
            samples: heard.samples,
            is_cut_short: heard.is_cut_short,
            has_input_error: heard.has_input_error,
            lost_samples: heard.lost_samples,
            is_unresponsive: false,
        })
    }

    /// Tell the caller waiting on `ready` why the recording could not start,
    /// and return the error the thread ends with; a failed send means the
    /// caller gave up.
    fn refuse(
        ready: &std::sync::mpsc::SyncSender<Result<(u16, u32), String>>,
        error: String,
    ) -> String {
        if ready.send(Err(error.clone())).is_ok() {
            error
        } else {
            "the recording was abandoned".to_owned()
        }
    }

    /// Open the default input, preferring the channel counts and sample
    /// rates speech needs.
    fn open_microphone() -> Result<rodio::microphone::Microphone, String> {
        rodio::microphone::MicrophoneBuilder::new()
            .default_device()
            .and_then(|builder| builder.default_config())
            .map(|builder| {
                builder
                    .prefer_channel_counts(
                        RECORDING_CHANNELS
                            .into_iter()
                            .filter_map(std::num::NonZero::new),
                    )
                    .prefer_sample_rates(
                        RECORDING_RATES
                            .into_iter()
                            .filter_map(std::num::NonZero::new),
                    )
            })
            .map_err(|error| format!("no microphone is available: {}", with_causes(&error)))
            .and_then(|builder| {
                builder.open_stream().map_err(|error| {
                    format!(
                        "the microphone could not be opened: {}",
                        with_causes(&error)
                    )
                })
            })
    }

    /// Create a recording's file with a header that declares no data yet.
    fn create_file(
        path: &std::path::Path,
        channels: u16,
        sample_rate: u32,
    ) -> Result<std::fs::File, String> {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .and_then(|mut file| {
                std::io::Write::write_all(&mut file, &super::wav_header(channels, sample_rate, 0))
                    .map(|()| file)
            })
            .map_err(|error| format!("cannot write {}: {error}", path.display()))
    }

    /// What a capture wrote to its file.
    struct Heard {
        file: std::fs::File,
        samples: u64,
        lost_samples: u64,
        is_cut_short: bool,
        has_input_error: bool,
    }

    /// One chunk read from the input: its PCM bytes, the interleaved samples
    /// they hold, and whether the input ended while it was read.
    struct InputChunk {
        bytes: Vec<u8>,
        count: u64,
        is_ended: bool,
    }

    fn no_channels() -> String {
        "the input declares no channels".to_owned()
    }

    /// Read up to one chunk of whole frames from the input.
    fn read_chunk<S: InputSource>(microphone: &mut S, channels: u16) -> Result<InputChunk, String> {
        let mut bytes = Vec::with_capacity(RECORDING_CHUNK_SAMPLES.saturating_mul(2));
        let mut count = 0_u64;
        let chunk_samples = RECORDING_CHUNK_SAMPLES
            - RECORDING_CHUNK_SAMPLES
                .checked_rem(usize::from(channels))
                .ok_or_else(no_channels)?;
        for _ in 0..chunk_samples {
            let Some(sample) = microphone.next() else {
                return Ok(InputChunk {
                    bytes,
                    count,
                    is_ended: true,
                });
            };
            bytes.extend_from_slice(&super::pcm(sample).to_le_bytes());
            count = count.saturating_add(1);
        }
        Ok(InputChunk {
            bytes,
            count,
            is_ended: false,
        })
    }

    /// Cut a chunk that would pass the recording's sample bound to the whole
    /// frames that still fit in `room` samples.
    fn clip(chunk: &mut InputChunk, room: u64, frame_samples: u64) -> Result<(), String> {
        let whole = room.saturating_sub(room.checked_rem(frame_samples).ok_or_else(no_channels)?);
        let byte_count = usize::try_from(whole)
            .ok()
            .and_then(|value| value.checked_mul(usize::from(super::PCM_BYTES)))
            .ok_or("the recording reached its sample bound")?;
        chunk.bytes.truncate(byte_count);
        chunk.count = whole;
        Ok(())
    }

    /// Offer a written chunk to a listening recognizer. A chunk it has no
    /// room for, or that it stopped listening for, is counted as lost to it.
    fn offer(stream: Option<&StreamSink>, chunk: super::Chunk, count: u64) {
        if let Some(sink) = stream {
            match sink.sender.try_send(chunk) {
                Ok(()) => {}
                Err(
                    std::sync::mpsc::TrySendError::Full(_)
                    | std::sync::mpsc::TrySendError::Disconnected(_),
                ) => {
                    sink.lost
                        .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }

    /// Hand what the input hears to a writer thread a chunk at a time, until
    /// asked to stop or the input ends. The input is drained however slow
    /// the disk is: a chunk the writer has no room for is counted as lost.
    fn capture<S: InputSource>(
        mut microphone: S,
        file: std::fs::File,
        (stop, written): (
            &std::sync::atomic::AtomicBool,
            &std::sync::atomic::AtomicU64,
        ),
        (channels, max_samples): (u16, u64),
        stream: Option<&StreamSink>,
    ) -> Result<Heard, String> {
        let (chunks, queue) =
            std::sync::mpsc::sync_channel::<std::sync::Arc<Vec<u8>>>(WRITE_QUEUE_CHUNKS);
        let writer = std::thread::Builder::new()
            .name("mneme-recording-writer".to_owned())
            .spawn(move || write_chunks(file, &queue))
            .map_err(|error| format!("the recording could not start its writer: {error}"))?;
        let (mut samples, mut lost_samples) = (0_u64, 0_u64);
        let frame_samples = u64::from(channels);
        let mut is_cut_short = false;
        let mut has_input_error = false;
        while !stop.load(std::sync::atomic::Ordering::Acquire)
            && !is_cut_short
            && samples < max_samples
        {
            let mut read = read_chunk(&mut microphone, channels)?;
            // Rodio's live input iterator ends only after a stream error.
            // A successfully closed WAV header does not establish continuity.
            has_input_error = read.is_ended;
            is_cut_short = has_input_error;
            if has_input_error {
                let available = read.count;
                clip(&mut read, available, frame_samples)?;
                if let Some(sink) = stream {
                    sink.interrupted
                        .store(true, std::sync::atomic::Ordering::Release);
                }
            }
            if samples.saturating_add(read.count) > max_samples {
                clip(
                    &mut read,
                    max_samples.saturating_sub(samples),
                    frame_samples,
                )?;
                is_cut_short = true;
            }
            let count = read.count;
            if count == 0 {
                break;
            }
            let chunk = std::sync::Arc::new(read.bytes);
            match chunks.try_send(chunk.clone()) {
                Ok(()) => {
                    let written_chunk = super::Chunk {
                        start_frame: samples.checked_div(frame_samples).ok_or_else(no_channels)?,
                        frames: count.checked_div(frame_samples).ok_or_else(no_channels)?,
                        bytes: chunk,
                    };
                    samples = samples.saturating_add(count);
                    written.store(samples, std::sync::atomic::Ordering::Relaxed);
                    if !has_input_error && !stop.load(std::sync::atomic::Ordering::Acquire) {
                        offer(stream, written_chunk, count);
                    }
                }
                Err(std::sync::mpsc::TrySendError::Full(_)) => {
                    lost_samples = lost_samples.saturating_add(count);
                    if let Some(sink) = stream {
                        sink.lost
                            .fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                        sink.interrupted
                            .store(true, std::sync::atomic::Ordering::Release);
                        // Never concatenate samples from after an unwritten
                        // block. Even a process crash leaves a true prefix of
                        // the original clock, not a compacted live recording.
                        is_cut_short = true;
                    }
                }
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
            }
        }
        // Closing the queue lets the writer finish what it holds.
        drop(chunks);
        let file = writer
            .join()
            .map_err(|_| "the recording's writer stopped unexpectedly".to_owned())??;
        Ok(Heard {
            file,
            samples,
            lost_samples,
            is_cut_short,
            has_input_error,
        })
    }

    /// Append each chunk to the recording file as it arrives.
    fn write_chunks(
        mut file: std::fs::File,
        queue: &std::sync::mpsc::Receiver<std::sync::Arc<Vec<u8>>>,
    ) -> Result<std::fs::File, String> {
        for chunk in queue {
            std::io::Write::write_all(&mut file, chunk.as_slice())
                .map_err(|error| format!("the recording could not be written: {error}"))?;
        }
        Ok(file)
    }

    /// Bound one recording by both the audio file byte cap and its maximum
    /// decoded duration, counting interleaved sample values.
    fn maximum_samples(channels: u16, sample_rate: u32) -> Result<u64, String> {
        let by_duration = u64::from(sample_rate)
            .saturating_mul(super::MAX_AUDIO_MS)
            .saturating_mul(u64::from(channels))
            / 1000;
        // Interleaved samples the audio file byte cap holds after its header.
        let by_file = super::MAX_AUDIO_BYTES
            .checked_sub(super::WAV_HEADER_BYTES)
            .and_then(|bytes| bytes.checked_div(usize::from(super::PCM_BYTES)))
            .and_then(|samples| u64::try_from(samples).ok())
            .ok_or("the audio byte bound holds no whole sample")?;
        Ok(by_file.min(by_duration))
    }

    /// Write the sizes into the header of a finished recording.
    fn finish(
        file: &mut std::fs::File,
        (channels, sample_rate): (u16, u32),
        samples: u64,
    ) -> Result<(), String> {
        let data_bytes = samples
            .checked_mul(u64::from(super::PCM_BYTES))
            .and_then(|bytes| u32::try_from(bytes).ok())
            .ok_or("the recording is too long for a WAV file")?;
        std::io::Seek::seek(file, std::io::SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
        std::io::Write::write_all(file, &super::wav_header(channels, sample_rate, data_bytes))
            .map_err(|error| error.to_string())?;
        std::io::Write::flush(file).map_err(|error| error.to_string())?;
        file.sync_all().map_err(|error| error.to_string())
    }

    /// The default output device, opened when first needed, and the
    /// interval playing on it.
    #[derive(Default)]
    pub(super) struct Player {
        device: Option<rodio::MixerDeviceSink>,
        current: Option<(super::Interval, rodio::Player)>,
    }

    impl Player {
        pub(super) fn play(
            &mut self,
            interval: super::Interval,
            bytes: Vec<u8>,
        ) -> Result<(), String> {
            self.stop();
            let start = duration(interval.start_seconds)?;
            let end = duration(interval.end_seconds)?;
            let source = passage(bytes, start, end)?;
            if self.device.is_none() {
                let device = rodio::DeviceSinkBuilder::open_default_sink()
                    .map_err(|error| format!("no audio output is available: {error}"))?;
                self.device = Some(device);
            }
            let Some(device) = self.device.as_ref() else {
                return Err("no audio output is available".to_owned());
            };
            let player = rodio::Player::connect_new(device.mixer());
            player.append(source);
            self.current = Some((interval, player));
            Ok(())
        }

        pub(super) fn stop(&mut self) {
            if let Some((_, player)) = self.current.take() {
                player.stop();
            }
        }

        pub(super) fn poll(&mut self) -> super::State {
            let Some((interval, player)) = self.current.as_ref() else {
                return super::State::Idle;
            };
            let position_seconds = interval.start_seconds.max(0.0) + player.get_pos().as_secs_f64();
            if player.empty() || position_seconds >= interval.end_seconds {
                self.stop();
                return super::State::Idle;
            }
            super::State::Playing {
                interval: *interval,
                position_seconds,
            }
        }
    }

    /// Position the decoder before enqueueing it: the mixer must never see the
    /// prefix or be required to acknowledge a seek on the UI thread.
    fn passage(
        bytes: Vec<u8>,
        start: std::time::Duration,
        end: std::time::Duration,
    ) -> Result<impl rodio::Source + Send, String> {
        let byte_len = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
        // For in-memory input the decoder cannot discover the length itself.
        let mut decoder = rodio::Decoder::builder()
            .with_data(std::io::Cursor::new(bytes))
            .with_byte_len(byte_len)
            .build()
            .map_err(|error| format!("the original cannot be decoded: {error}"))?;
        if !start.is_zero() {
            rodio::Source::try_seek(&mut decoder, start)
                .map_err(|error| format!("the original cannot be sought: {error}"))?;
        }
        Ok(rodio::Source::take_duration(
            decoder,
            end.saturating_sub(start),
        ))
    }

    /// `seconds` into the original as a duration, refusing a time no decoder
    /// can reach.
    fn duration(seconds: f64) -> Result<std::time::Duration, String> {
        std::time::Duration::try_from_secs_f64(seconds.max(0.0))
            .map_err(|error| format!("the interval is outside the original: {error}"))
    }

    #[cfg(test)]
    #[allow(clippy::expect_used)]
    mod tests {
        static TEST_INPUT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

        struct FakeMicrophone {
            channels: u16,
            sample_rate: u32,
            samples: std::vec::IntoIter<f32>,
            pulled: std::sync::Arc<std::sync::atomic::AtomicU64>,
            dropped: std::sync::Arc<std::sync::atomic::AtomicBool>,
        }

        impl Iterator for FakeMicrophone {
            type Item = f32;

            fn next(&mut self) -> Option<Self::Item> {
                self.pulled
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.samples.next()
            }
        }

        impl Drop for FakeMicrophone {
            fn drop(&mut self) {
                self.dropped
                    .store(true, std::sync::atomic::Ordering::Release);
            }
        }

        impl super::InputSource for FakeMicrophone {
            fn channels(&self) -> u16 {
                self.channels
            }

            fn sample_rate(&self) -> u32 {
                self.sample_rate
            }
        }

        #[test]
        fn a_detached_input_refuses_another_until_its_worker_releases_it() {
            let _serial = TEST_INPUT_LOCK.lock().expect("input test lock");
            let input = super::InputLease::acquire().expect("first input is available");
            let (finished, done) = std::sync::mpsc::sync_channel(1);
            let (entered, running) = std::sync::mpsc::sync_channel(0);
            let (release, resume) = std::sync::mpsc::sync_channel(0);
            let thread = super::spawn_recorder(input, finished, move || {
                entered.send(()).map_err(|error| error.to_string())?;
                resume.recv().map_err(|error| error.to_string())?;
                Err("fixture input closed".to_owned())
            })
            .expect("open first input");
            running.recv().expect("first input started");
            // A stop can give up on waiting without closing the actual input.
            drop(done);
            assert!(super::InputLease::acquire().is_err());

            release.send(()).expect("release first input");
            thread.join().expect("first input ended");
            let input = super::InputLease::acquire().expect("input is available again");
            let (finished, done) = std::sync::mpsc::sync_channel(1);
            let thread =
                super::spawn_recorder(input, finished, || Err("next input ran".to_owned()))
                    .expect("start next recorder");
            assert_eq!(
                done.recv().expect("second input outcome"),
                Err("next input ran".to_owned())
            );
            thread.join().expect("second input ended");
        }

        #[test]
        fn cancelling_before_open_completes_serializes_lease_and_drops_device_without_capture() {
            let _serial = TEST_INPUT_LOCK.lock().expect("input test lock");
            let temp = tempfile::tempdir().expect("tempdir");
            let wav_path = temp.path().join("cancelled-open.wav");
            let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let pulled = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (opening_tx, opening_rx) = std::sync::mpsc::sync_channel::<()>(0);
            let (release_tx, release_rx) = std::sync::mpsc::sync_channel::<()>(0);

            let input = super::InputLease::acquire().expect("first lease");
            let opener = {
                let wav_path = wav_path.clone();
                let cancel = cancel.clone();
                let pulled = pulled.clone();
                let dropped = dropped.clone();
                std::thread::spawn(move || {
                    super::start_with(input, wav_path, cancel, None, move || {
                        opening_tx.send(()).map_err(|error| error.to_string())?;
                        release_rx.recv().map_err(|error| error.to_string())?;
                        Ok(FakeMicrophone {
                            channels: 1,
                            sample_rate: 16_000,
                            samples: vec![0.25; 8192].into_iter(),
                            pulled,
                            dropped,
                        })
                    })
                })
            };

            opening_rx.recv().expect("entered open");
            // Cancel while the microphone handshake is blocked.
            cancel.store(true, std::sync::atomic::Ordering::Release);
            // A second microphone open MUST be refused until the blocked open releases.
            assert!(super::InputLease::acquire().is_err());

            // Release the blocked open; the late device must close immediately without
            // creating the WAV file or reading any samples.
            release_tx.send(()).expect("release blocked open");
            let outcome = opener.join().expect("opener finished");
            assert_eq!(
                outcome.err().as_deref(),
                Some(super::super::CANCELLED_OPEN_ERROR)
            );
            assert!(
                dropped.load(std::sync::atomic::Ordering::Acquire),
                "late opened microphone was not dropped"
            );
            assert_eq!(
                pulled.load(std::sync::atomic::Ordering::Relaxed),
                0,
                "cancelled opening read samples from the microphone"
            );
            assert!(
                !wav_path.exists(),
                "cancelled opening created a capture WAV file"
            );

            // Once the recorder thread finishes teardown, the lease is free again.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
            loop {
                if let Ok(lease) = super::InputLease::acquire() {
                    drop(lease);
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "input lease stayed stranded after cancelled open"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }

        #[test]
        fn simulated_disconnect_mid_stereo_frame_interrupts_stream_and_keeps_whole_frames() {
            let _serial = TEST_INPUT_LOCK.lock().expect("input test lock");
            let temp = tempfile::tempdir().expect("tempdir");
            let wav_path = temp.path().join("disconnect.wav");
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let pulled = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (sender, chunks) = std::sync::mpsc::sync_channel(super::STREAM_QUEUE_CHUNKS);
            let lost = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
            let interrupted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let stream = super::super::Stream {
                chunks,
                lost_samples: lost.clone(),
                interrupted: interrupted.clone(),
            };
            let sink = super::StreamSink {
                sender,
                lost,
                interrupted,
            };
            // One full 4096-sample chunk (2048 stereo frames) followed by an odd 5-sample
            // partial disconnect chunk (2 whole stereo frames + 1 orphan sample).
            let samples: Vec<f32> = vec![0.25; super::RECORDING_CHUNK_SAMPLES + 5];
            let input = super::InputLease::acquire().expect("lease");
            let recording =
                super::start_with(input, wav_path.clone(), stop, Some(sink), move || {
                    Ok(FakeMicrophone {
                        channels: 2,
                        sample_rate: 16_000,
                        samples: samples.into_iter(),
                        pulled,
                        dropped,
                    })
                })
                .expect("start streaming");

            // First full chunk arrives normally; the disconnected tail chunk must not be
            // offered to the live recognizer, and the stream must flag interruption.
            let first = stream
                .recv_timeout(std::time::Duration::from_secs(2))
                .expect("first whole chunk");
            assert_eq!(first.start_frame, 0);
            assert_eq!(first.frames, (super::RECORDING_CHUNK_SAMPLES / 2) as u64);
            assert!(
                matches!(
                    stream.recv_timeout(std::time::Duration::from_secs(2)),
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                ),
                "post-disconnect chunk leaked to streaming recognizer"
            );
            assert!(stream.is_interrupted());

            let recorded = recording.stop().expect("stop after disconnect");
            assert!(recorded.has_input_error);
            assert!(recorded.is_cut_short);
            assert_eq!(
                recorded.samples,
                (super::RECORDING_CHUNK_SAMPLES + 4) as u64,
                "half stereo frame was not clipped"
            );
            assert_eq!(recorded.check_clock(), Err("microphone was interrupted"));
            let bytes = std::fs::read(&wav_path).expect("finished wav");
            let probed = super::super::probe(&bytes).expect("valid whole-frame wav");
            assert_eq!((probed.channels, probed.sample_rate), (2, 16_000));
        }

        #[test]
        fn a_retained_slice_excludes_the_prefix_and_suffix() {
            // 16 kHz places samples two and three inside 125–282 µs.
            let samples = [0_i16, -8192, 8192, 16384, -16384, 0];
            let mut wav = super::super::wav_header(1, 16_000, 12);
            wav.extend(samples.into_iter().flat_map(i16::to_le_bytes));
            let start = std::time::Duration::from_micros(125);
            let end = std::time::Duration::from_micros(282);
            let rendered: Vec<f32> = super::passage(wav, start, end)
                .expect("seekable WAV")
                .collect();
            assert_eq!(rendered, [0.25, 0.5]);
        }
    }
}

#[cfg(target_os = "android")]
mod imp {
    /// Phone acquisition is the permission/lifecycle-bound NativeActivity
    /// port, not the desktop default-input API.
    pub(super) fn start_recording(_path: std::path::PathBuf) -> Result<super::Recording, String> {
        Err("on Android, use foreground Voice / Page capture in the phone shell".to_owned())
    }
    /// Android does not expose a bounded PCM stream yet.
    pub(super) fn start_streaming_cancellable(
        _path: std::path::PathBuf,
        _cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<(super::Recording, super::Stream), String> {
        Err("live dictation is not available on this device yet".to_owned())
    }

    /// The desktop player has no Android output; phone playback uses the
    /// exact-pin NativeActivity PCM port in shell::mobile::media.
    #[derive(Default)]
    pub(super) struct Player;

    impl Player {
        pub(super) fn play(
            &mut self,
            _interval: super::Interval,
            _bytes: Vec<u8>,
        ) -> Result<(), String> {
            Err("on Android, play the original through the phone Media review".to_owned())
        }

        pub(super) fn stop(&mut self) {}

        pub(super) const fn poll(&mut self) -> super::State {
            super::State::Idle
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    /// A recording as written before it was stopped: the header's sizes
    /// still zero, then `frames` stereo frames and `stray` bytes of a frame
    /// that was not finished.
    fn left_behind(frames: usize, stray: usize) -> Vec<u8> {
        let mut bytes = wav_header(2, 16_000, 0);
        for index in 0..frames {
            let sample = i16::try_from(index % 1000).expect("small");
            bytes.extend_from_slice(&sample.to_le_bytes());
            bytes.extend_from_slice(&(-sample).to_le_bytes());
        }
        bytes.extend(std::iter::repeat_n(0x7f, stray));
        bytes
    }

    /// Loudness in 10 ms frames: speech everywhere except the quiet frames.
    fn speech_with_quiet(duration_ms: u64, quiet_ms: &[(u64, u64)]) -> Vec<f32> {
        (0..duration_ms / PLAN_FRAME_MS)
            .map(|frame| {
                let ms = frame * PLAN_FRAME_MS;
                let is_quiet = quiet_ms.iter().any(|(from, to)| (*from..*to).contains(&ms));
                if is_quiet { 0.0 } else { 0.25 }
            })
            .collect()
    }

    #[test]
    fn loudness_frames_keep_their_time_at_any_sample_rate() {
        // Silence, then sound from 29.5 s: the first loud frame is the one at
        // 29.5 s, also where a 10 ms frame is not a whole number of samples.
        for rate in [16_000_u32, 22_050, 11_025] {
            let total = rate * 30;
            let start = rate * 59 / 2;
            let mut wav = wav_header(1, rate, total * 2);
            for index in 0..total {
                let sample: i16 = if index >= start { 8_000 } else { 0 };
                wav.extend_from_slice(&sample.to_le_bytes());
            }
            let loudness = pcm::loudness(wav, PLAN_FRAME_MS).expect("loudness");
            let first = loudness.iter().position(|level| *level > 0.0);
            assert_eq!(first, Some(2_950), "at {rate} Hz");
        }
    }

    #[test]
    fn units_end_in_the_pause_nearest_their_length() {
        // Pauses at 29.4 s and 30.8 s; the one nearer 30 s wins, and the next
        // unit is measured from it.
        let loudness = speech_with_quiet(
            70_000,
            &[(29_300, 29_500), (30_700, 30_900), (59_600, 59_700)],
        );
        assert_eq!(quiet_ends(&loudness, 70_000, 30_000), vec![29_420, 59_620]);
    }

    #[test]
    fn a_pause_up_to_half_a_unit_away_is_preferred_to_a_cut_in_speech() {
        // Speech runs through the 30 s mark; the nearest pause is at 27 s.
        let loudness = speech_with_quiet(60_000, &[(27_000, 27_300)]);
        assert_eq!(quiet_ends(&loudness, 60_000, 30_000), vec![27_220, 57_220]);
    }

    #[test]
    fn continuous_sound_ends_a_unit_at_its_length_and_no_unit_is_shorter_than_a_second() {
        let loudness = speech_with_quiet(61_500, &[]);
        // No pause: the end stays where the length puts it; the last 1.5 s
        // is a unit of its own, the last half second of 30.5 s would not be.
        assert_eq!(quiet_ends(&loudness, 61_500, 30_000), vec![30_000, 60_000]);
        assert_eq!(quiet_ends(&loudness, 30_500, 30_000), Vec::<u64>::new());
    }

    #[test]
    fn a_recording_left_behind_is_recovered_as_its_whole_frames() {
        let recovered = recovered_wav(left_behind(1600, 3)).expect("recovered");
        assert_eq!(recovered.len(), WAV_HEADER_BYTES + 1600 * 4);
        let riff = u32::from_le_bytes(recovered[4..8].try_into().expect("riff size"));
        let data = u32::from_le_bytes(recovered[40..44].try_into().expect("data size"));
        assert_eq!((riff, data), (36 + 6400, 6400));
        let probe = probe(&recovered).expect("decodes");
        assert_eq!(
            (probe.channels, probe.sample_rate, probe.duration_ms),
            (2, 16_000, 100)
        );
    }

    #[test]
    fn a_recording_without_a_whole_frame_is_not_recovered() {
        assert_eq!(recovered_wav(left_behind(0, 3)), None);
        assert_eq!(recovered_wav(left_behind(0, 0)), None);
        assert_eq!(recovered_wav(b"RIFF".to_vec()), None);
    }

    #[test]
    fn formats_are_told_apart_by_their_first_bytes() {
        assert_eq!(sniff(&wav_header(1, 8000, 0)), Some("audio/wav"));
        assert_eq!(sniff(b"fLaC\0\0\0\x22"), Some("audio/flac"));
        assert_eq!(sniff(b"OggS\0\x02"), Some("audio/ogg"));
        assert_eq!(sniff(b"ID3\x04\0"), Some("audio/mpeg"));
        assert_eq!(sniff(&[0xff, 0xfb, 0x90, 0x64]), Some("audio/mpeg"));
        assert_eq!(sniff(b"RIFF\0\0\0\0AVI "), None);
        assert_eq!(sniff(b"%PDF-1.7"), None);
    }
}
