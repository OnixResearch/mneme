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
