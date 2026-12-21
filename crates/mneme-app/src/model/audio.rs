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
mod imp;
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
mod tests;
