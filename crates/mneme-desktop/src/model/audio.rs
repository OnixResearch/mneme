//! Audio originals: what an imported or recorded original holds, and
//! playback of one interval of a retained original.
//!
//! An original is admitted only when it decodes completely as WAV, FLAC, MP3
//! or Ogg Vorbis within the bounds below; its duration is what decoded, not
//! what a header claims. A player plays one interval of one original at a
//! time, so a transcript segment can be heard where it was recognized, and
//! stops at the interval's end. A machine without an audio output reports
//! that instead of playing.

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
    let (channels, sample_rate, samples) = imp::decode(bytes)?;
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
}

/// A recording in progress, written to its file as it is heard.
pub struct Recording {
    path: std::path::PathBuf,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    samples: std::sync::Arc<std::sync::atomic::AtomicU64>,
    rate: (u16, u32),
    worker: std::thread::JoinHandle<Result<Recorded, String>>,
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
    /// Record the default input into a new WAV file at `path`.
    pub fn start(path: std::path::PathBuf) -> Result<Recording, String> {
        imp::start_recording(path)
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

    /// Stop recording and finish the file.
    pub fn stop(self) -> Result<Recorded, String> {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.worker
            .join()
            .map_err(|_| "the recording stopped unexpectedly".to_owned())?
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
    /// Channel counts a recording asks the input for, in order: speech needs one.
    const RECORDING_CHANNELS: [u16; 2] = [1, 2];
    /// Sample rates a recording asks the input for, in order: 16 kHz is the
    /// recognizer's own rate and keeps an hour of 16-bit mono to 115 MB; the
    /// input's own configuration is kept when it supports none of them.
    const RECORDING_RATES: [u32; 3] = [16_000, 48_000, 44_100];

    /// Open the default input, then write what it hears to `path` until
    /// asked to stop.
    pub(super) fn start_recording(path: std::path::PathBuf) -> Result<super::Recording, String> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let samples = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let (ready, opened) = std::sync::mpsc::sync_channel::<Result<(u16, u32), String>>(1);
        let worker = {
            let (path, stop, samples) = (path.clone(), stop.clone(), samples.clone());
            std::thread::spawn(move || record(&path, (&stop, &samples), &ready))
        };
        let rate = opened
            .recv()
            .map_err(|_| "the recording could not start".to_owned())??;
        Ok(super::Recording {
            path,
            stop,
            samples,
            rate,
            worker,
        })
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
    /// on the thread that opened it.
    fn record(
        path: &std::path::Path,
        (stop, written): (
            &std::sync::atomic::AtomicBool,
            &std::sync::atomic::AtomicU64,
        ),
        ready: &std::sync::mpsc::SyncSender<Result<(u16, u32), String>>,
    ) -> Result<super::Recorded, String> {
        let opened = rodio::microphone::MicrophoneBuilder::new()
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
            });
        let microphone = match opened {
            Ok(microphone) => microphone,
            Err(error) => {
                // The caller waits on this channel; a failed send means it gave up.
                let is_sent = ready.send(Err(error.clone())).is_ok();
                return Err(if is_sent {
                    error
                } else {
                    "the recording was abandoned".to_owned()
                });
            }
        };
        let channels = rodio::Source::channels(&microphone).get();
        let sample_rate = rodio::Source::sample_rate(&microphone).get();
        let mut file = std::fs::File::create(path)
            .map_err(|error| format!("cannot create {}: {error}", path.display()))?;
        std::io::Write::write_all(&mut file, &super::wav_header(channels, sample_rate, 0))
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        if ready.send(Ok((channels, sample_rate))).is_err() {
            return Err("the recording was abandoned".to_owned());
        }
        let (samples, is_cut_short) = capture(microphone, &mut file, (stop, written))?;
        finish(&mut file, (channels, sample_rate), samples)?;
        Ok(super::Recorded {
            path: path.to_path_buf(),
            channels,
            sample_rate,
            samples,
            is_cut_short,
        })
    }

    /// Append what the input hears, a chunk at a time, until asked to stop
    /// or the input ends.
    fn capture(
        mut microphone: rodio::microphone::Microphone,
        file: &mut std::fs::File,
        (stop, written): (
            &std::sync::atomic::AtomicBool,
            &std::sync::atomic::AtomicU64,
        ),
    ) -> Result<(u64, bool), String> {
        let mut chunk: Vec<u8> = Vec::with_capacity(RECORDING_CHUNK_SAMPLES.saturating_mul(2));
        let mut samples = 0_u64;
        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
            chunk.clear();
            for _ in 0..RECORDING_CHUNK_SAMPLES {
                let Some(sample) = microphone.next() else {
                    std::io::Write::write_all(file, &chunk).map_err(|error| error.to_string())?;
                    return Ok((samples, true));
                };
                chunk.extend_from_slice(&super::pcm(sample).to_le_bytes());
                samples = samples.saturating_add(1);
            }
            std::io::Write::write_all(file, &chunk).map_err(|error| error.to_string())?;
            std::io::Write::flush(file).map_err(|error| error.to_string())?;
            written.store(samples, std::sync::atomic::Ordering::Relaxed);
        }
        Ok((samples, false))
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
        std::io::Write::flush(file).map_err(|error| error.to_string())
    }

    /// Decode every sample of an original: its channels, sample rate and
    /// interleaved sample count, never more than the duration bound holds.
    pub(super) fn decode(bytes: &[u8]) -> Result<(u16, u32, u64), String> {
        let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes.to_vec()))
            .map_err(|error| format!("the audio cannot be decoded: {error}"))?;
        let channels = rodio::Source::channels(&decoder).get();
        let sample_rate = rodio::Source::sample_rate(&decoder).get();
        let bound = u128::from(super::MAX_AUDIO_MS)
            .saturating_mul(u128::from(sample_rate))
            .saturating_mul(u128::from(channels))
            .checked_div(super::MS_PER_SECOND)
            .and_then(|samples| usize::try_from(samples).ok())
            .ok_or("the audio declares no sample rate")?;
        let samples = decoder.take(bound.saturating_add(1)).count();
        if samples > bound {
            return Err("the audio is longer than four hours".to_owned());
        }
        let samples = u64::try_from(samples).map_err(|error| error.to_string())?;
        Ok((channels, sample_rate, samples))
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
            if self.device.is_none() {
                let device = rodio::DeviceSinkBuilder::open_default_sink()
                    .map_err(|error| format!("no audio output is available: {error}"))?;
                self.device = Some(device);
            }
            let Some(device) = self.device.as_ref() else {
                return Err("no audio output is available".to_owned());
            };
            let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes))
                .map_err(|error| format!("the original cannot be decoded: {error}"))?;
            let start = duration(interval.start_seconds)?;
            // The source ends at the interval's end, so nothing after it
            // plays while the next poll is pending.
            let end = duration(interval.end_seconds)?.max(start);
            let player = rodio::Player::connect_new(device.mixer());
            player.append(rodio::Source::take_duration(decoder, end));
            player
                .try_seek(start)
                .map_err(|error| format!("the original cannot be sought: {error}"))?;
            player.play();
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
            let position_seconds = player.get_pos().as_secs_f64();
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

    /// `seconds` into the original as a duration, refusing a time no decoder
    /// can reach.
    fn duration(seconds: f64) -> Result<std::time::Duration, String> {
        std::time::Duration::try_from_secs_f64(seconds.max(0.0))
            .map_err(|error| format!("the interval is outside the original: {error}"))
    }
}

#[cfg(target_os = "android")]
mod imp {
    /// Android does not record audio yet.
    pub(super) fn start_recording(_path: std::path::PathBuf) -> Result<super::Recording, String> {
        Err("recording is not available on this device yet".to_owned())
    }

    /// Android does not decode audio yet.
    pub(super) fn decode(_bytes: &[u8]) -> Result<(u16, u32, u64), String> {
        Err("audio import is not available on this device yet".to_owned())
    }

    /// Android plays no audio yet.
    #[derive(Default)]
    pub(super) struct Player;

    impl Player {
        pub(super) fn play(
            &mut self,
            _interval: super::Interval,
            _bytes: Vec<u8>,
        ) -> Result<(), String> {
            Err("audio playback is not available on this device yet".to_owned())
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
    fn audio_formats_are_told_apart_by_their_first_bytes() {
        assert_eq!(sniff(&wav_header(1, 8000, 0)), Some("audio/wav"));
        assert_eq!(sniff(b"fLaC\0\0\0\x22"), Some("audio/flac"));
        assert_eq!(sniff(b"OggS\0\x02"), Some("audio/ogg"));
        assert_eq!(sniff(b"ID3\x04\0"), Some("audio/mpeg"));
        assert_eq!(sniff(&[0xff, 0xfb, 0x90, 0x64]), Some("audio/mpeg"));
        assert_eq!(sniff(b"RIFF\0\0\0\0AVI "), None);
        assert_eq!(sniff(b"%PDF-1.7"), None);
    }
}
