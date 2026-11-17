//! The whisper.cpp recognition worker.
//!
//! A recognition job runs this command once per unit of an audio capture
//! (`mneme.recognition/1`): it reads a JSON header line and the capture's
//! bytes from stdin, and answers with the unit's text and where each
//! segment lies on the capture.
//!
//! A unit is an exact span of the capture whose ends were planned in pauses,
//! so no word is heard by two units. The worker decodes the span to 16-bit
//! mono at the original's rate, finds its speech with Silero VAD
//! (`whisper-vad-speech-segments`), merges speech separated by less than a
//! second into regions and hands each region to `whisper-cli`, which
//! resamples it and reports each word's time within the region. Words are
//! located by their region's offset, and grouped into passages that end at a
//! sentence, at the region's end or after 15 s. A unit without speech never
//! reaches the recognizer and answers with no text, which publishes no
//! transcript. Bracketed non-speech markers such as `[BLANK_AUDIO]` are
//! dropped.

const PROTOCOL: &str = "mneme.recognition/1";
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_MEDIA_BYTES: u64 = 256 * 1024 * 1024;
/// Longest unit this worker decodes.
const MAX_UNIT_MS: u64 = 60 * 60 * 1000;
const MS_PER_SECOND: u128 = 1000;
const WAV_HEADER_BYTES: usize = 44;
const PCM_BITS: u16 = 16;
const PCM_BYTES: usize = 2;
/// Speech separated by less than this is one region and may be one passage.
pub(crate) const MAX_WORD_GAP_MS: u64 = 1000;
/// Audio kept around each region, so its first and last words are whole.
pub(crate) const REGION_PAD_MS: u64 = 200;
/// Longest passage.
const MAX_PASSAGE_MS: u64 = 15_000;
/// Milliseconds in the unit `whisper-vad-speech-segments` reports times in.
const VAD_TIME_UNIT_MS: u64 = 10;
/// Longest region: whisper decodes up to 30 s at once, and its timestamps
/// fail more often when it must seek through longer audio.
const MAX_REGION_MS: u64 = 28_000;
/// Fastest a passage of several words may have been said: faster, whisper
/// could not place its words on the audio, and it is not published.
const MIN_MS_PER_WORD: u64 = 50;

/// Run one recognition unit through whisper.cpp.
#[derive(clap::Args, Debug)]
pub(crate) struct Args {
    /// Absolute path of whisper.cpp's `whisper-cli`.
    #[arg(long)]
    pub whisper_cli: std::path::PathBuf,
    /// Absolute path of whisper.cpp's `whisper-vad-speech-segments`.
    #[arg(long)]
    pub whisper_vad: std::path::PathBuf,
    /// The ggml model file.
    #[arg(long)]
    pub model: std::path::PathBuf,
    /// The Silero VAD model (ggml) that finds speech.
    #[arg(long)]
    pub vad_model: std::path::PathBuf,
    /// The spoken language, such as `en`.
    #[arg(long, default_value = "en")]
    pub language: String,
    /// Words to expect, passed as whisper's initial prompt.
    #[arg(long)]
    pub prompt: Option<String>,
    /// Decoding threads.
    #[arg(long, default_value_t = 4)]
    pub threads: u32,
}

/// The header a job writes before the capture's bytes.
#[derive(serde::Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct Header {
    pub protocol: String,
    /// The unit's position among the job's units.
    pub unit: u64,
    pub media_type: Option<String>,
    pub media_bytes: u64,
    pub selector: Selector,
    /// Seconds per tick as numerator and denominator.
    pub time_base: Option<(u64, u64)>,
}

/// The part of the capture one unit covers.
#[derive(serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "kebab-case"
)]
pub(crate) enum Selector {
    Whole,
    Page {
        page: u32,
    },
    /// The half-open tick interval `[start_tick, end_tick)`.
    Audio {
        start_tick: u64,
        end_tick: u64,
    },
}

/// The worker's answer for one unit.
#[derive(serde::Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct Answer {
    pub status: Status,
    pub text: String,
    pub segments: Vec<AnswerSegment>,
}

#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Status {
    Complete,
    Unsupported,
}

/// One located segment: inclusive byte offsets into the answer's text.
#[derive(serde::Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub(crate) struct AnswerSegment {
    pub start: u64,
    pub end: u64,
    pub location: AnswerLocation,
}

#[derive(serde::Serialize, Debug, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "kebab-case"
)]
pub(crate) enum AnswerLocation {
    /// Channel 0 names the mix of every channel, which is what is heard.
    Audio {
        start_tick: u64,
        end_tick: u64,
        channel: u32,
    },
}

/// One word as whisper reports it, in milliseconds from its region's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heard {
    pub from_ms: u64,
    pub to_ms: u64,
    pub text: String,
}

/// A stretch of speech in a unit, in milliseconds from the unit's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Region {
    pub from_ms: u64,
    pub to_ms: u64,
}

/// Where a unit lies on the capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    /// The unit's first and end tick, half-open.
    pub ticks: (u64, u64),
    /// Seconds per tick.
    pub time_base: (u64, u64),
    /// Where the unit starts on the capture, in milliseconds.
    pub start_ms: u64,
}

/// An answer that says the unit cannot be recognized by this worker.
pub(crate) const fn unsupported() -> Answer {
    Answer {
        status: Status::Unsupported,
        text: String::new(),
        segments: Vec::new(),
    }
}

/// A unit in which no speech was heard: no text, no transcript.
pub(crate) const fn silent() -> Answer {
    Answer {
        status: Status::Complete,
        text: String::new(),
        segments: Vec::new(),
    }
}

/// Read the header from stdin's bytes, and where the capture starts in them.
pub(crate) fn read_input(input: &[u8]) -> Result<(Header, usize), String> {
    let line_end = input
        .iter()
        .take(MAX_HEADER_BYTES)
        .position(|byte| *byte == b'\n')
        .ok_or("the input has no header line")?;
    let header: Header = serde_json::from_slice(input.get(..line_end).unwrap_or_default())
        .map_err(|error| format!("the header is not a recognition header: {error}"))?;
    if header.protocol != PROTOCOL {
        return Err(format!("the header names protocol {}", header.protocol));
    }
    if header.media_bytes > MAX_MEDIA_BYTES {
        return Err("the capture is larger than this worker reads".to_owned());
    }
    let media_start = line_end.saturating_add(1);
    let media_length = input.len().saturating_sub(media_start);
    if u64::try_from(media_length).ok() != Some(header.media_bytes) {
        return Err("the capture's length does not match its header".to_owned());
    }
    Ok((header, media_start))
}

/// A tick in milliseconds, rounded down.
pub(crate) fn tick_ms(tick: u64, (numerator, denominator): (u64, u64)) -> Option<u64> {
    let ms = u128::from(tick)
        .checked_mul(u128::from(numerator))?
        .checked_mul(MS_PER_SECOND)?
        .checked_div(u128::from(denominator))?;
    u64::try_from(ms).ok()
}

/// The tick at a millisecond, rounded down, or up when `is_rounded_up`.
pub(crate) fn ms_tick(
    ms: u64,
    (numerator, denominator): (u64, u64),
    is_rounded_up: bool,
) -> Option<u64> {
    let scaled = u128::from(ms).checked_mul(u128::from(denominator))?;
    let per_tick = u128::from(numerator).checked_mul(MS_PER_SECOND)?;
    let tick = if is_rounded_up {
        scaled
            .checked_add(per_tick.checked_sub(1)?)?
            .checked_div(per_tick)?
    } else {
        scaled.checked_div(per_tick)?
    };
    u64::try_from(tick).ok()
}

/// The unit's speech regions from `whisper-vad-speech-segments`' report:
/// segments closer than [`MAX_WORD_GAP_MS`] joined while the region stays
/// within [`MAX_REGION_MS`], each widened by [`REGION_PAD_MS`] and kept
/// within the unit.
pub(crate) fn speech_regions(report: &str, unit_ms: u64) -> Vec<Region> {
    let mut regions: Vec<Region> = Vec::with_capacity(report.lines().count());
    for line in report.lines() {
        let Some((from_ms, to_ms)) = vad_segment(line) else {
            continue;
        };
        let from_ms = from_ms.saturating_sub(REGION_PAD_MS);
        let to_ms = to_ms.saturating_add(REGION_PAD_MS).min(unit_ms);
        if from_ms >= to_ms {
            continue;
        }
        match regions.last_mut() {
            Some(last)
                if from_ms <= last.to_ms.saturating_add(MAX_WORD_GAP_MS)
                    && to_ms.saturating_sub(last.from_ms) <= MAX_REGION_MS =>
            {
                last.to_ms = last.to_ms.max(to_ms);
            }
            Some(last) => {
                // Regions never overlap, even where their padding would.
                let from_ms = from_ms.max(last.to_ms);
                if from_ms < to_ms {
                    regions.push(Region { from_ms, to_ms });
                }
            }
            None => regions.push(Region { from_ms, to_ms }),
        }
    }
    regions
}

/// One `Speech segment N: start = A, end = B` line, in milliseconds.
fn vad_segment(line: &str) -> Option<(u64, u64)> {
    let (_, times) = line
        .trim()
        .strip_prefix("Speech segment")?
        .split_once(':')?;
    let (start, end) = times.split_once(',')?;
    let time = |field: &str, name: &str| -> Option<u64> {
        let value = field.trim().strip_prefix(name)?.trim().strip_prefix('=')?;
        let units = value.trim().parse::<f64>().ok()?;
        let is_time = units.is_finite() && units >= 0.0;
        #[allow(unknown_lints, lossy_cast)] // a nonnegative time in hundredths of a second
        let whole = units.round() as u64;
        is_time.then(|| whole.saturating_mul(VAD_TIME_UNIT_MS))
    };
    let from_ms = time(start, "start")?;
    let to_ms = time(end, "end")?;
    (from_ms < to_ms).then_some((from_ms, to_ms))
}

/// A spoken word of the unit, located on the capture in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Word {
    from_ms: u64,
    to_ms: u64,
    /// The word as whisper wrote it, with its leading space.
    text: String,
}

/// Whether a word ends a sentence.
fn is_sentence_end(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', ')'])
        .ends_with(['.', '?', '!', '…'])
}

/// The unit's answer from each speech region and whisper's words in it,
/// grouped into passages, one per line.
pub(crate) fn located(regions: &[(Region, Vec<Heard>)], window: Window) -> Answer {
    let mut answer = silent();
    for (region, heard) in regions {
        for passage in passages(&words(heard, *region, window)) {
            if is_placed(passage) {
                append(&mut answer, passage, window);
            }
        }
    }
    answer
}

/// Whether whisper placed a passage's words on the audio: several words in
/// less time than anyone speaks them were not heard there.
fn is_placed(passage: &[Word]) -> bool {
    let (Some(first), Some(last)) = (passage.first(), passage.last()) else {
        return false;
    };
    let needed = u64::try_from(passage.len())
        .ok()
        .and_then(|count| count.checked_mul(MIN_MS_PER_WORD));
    passage.len() < 2
        || needed.is_some_and(|needed| last.to_ms.saturating_sub(first.from_ms) >= needed)
}

/// Whisper's words in one region, on the capture's clock and within the
/// region, with non-speech markers removed. Punctuation whisper reports
/// apart joins the word before it.
fn words(heard: &[Heard], region: Region, window: Window) -> Vec<Word> {
    let region_start = window.start_ms.saturating_add(region.from_ms);
    let region_end = window.start_ms.saturating_add(region.to_ms);
    let mut words: Vec<Word> = Vec::with_capacity(heard.len());
    let mut is_in_marker = false;
    for token in heard {
        let trimmed = token.text.trim();
        if is_in_marker {
            is_in_marker = !trimmed.ends_with(']');
            continue;
        }
        if trimmed.starts_with('[') {
            is_in_marker = !trimmed.ends_with(']');
            continue;
        }
        // A parenthesis in one token names a sound; longer ones are speech.
        let is_sound = trimmed.starts_with('(') && trimmed.ends_with(')');
        if is_sound || !trimmed.chars().any(char::is_alphanumeric) {
            if let Some(last) = words
                .last_mut()
                .filter(|_| !is_sound && is_sentence_end(trimmed))
            {
                last.text.push_str(trimmed);
            }
            continue;
        }
        let from_ms = region_start
            .saturating_add(token.from_ms)
            .min(region_end.saturating_sub(1));
        let to_ms = region_start.saturating_add(token.to_ms).min(region_end);
        words.push(Word {
            from_ms,
            to_ms: to_ms.max(from_ms),
            text: token.text.clone(),
        });
    }
    words
}

/// Consecutive words grouped into passages, breaking after a sentence, at a
/// pause and before a passage grows past its bound.
fn passages(words: &[Word]) -> Vec<&[Word]> {
    let mut passages = Vec::with_capacity(words.len());
    let mut start = 0_usize;
    for (index, pair) in words.windows(2).enumerate() {
        let [previous, next] = pair else {
            continue;
        };
        let first_ms = words
            .get(start)
            .map_or(previous.from_ms, |word| word.from_ms);
        let is_break = is_sentence_end(&previous.text)
            || next.from_ms.saturating_sub(previous.to_ms) > MAX_WORD_GAP_MS
            || next.to_ms.saturating_sub(first_ms) > MAX_PASSAGE_MS;
        if is_break {
            let end = index.saturating_add(1);
            passages.extend(words.get(start..end));
            start = end;
        }
    }
    passages.extend(words.get(start..).filter(|rest| !rest.is_empty()));
    passages
}

/// Add one passage to the answer as a line of text located on the capture.
/// A passage whisper gave no length keeps one tick.
fn append(answer: &mut Answer, passage: &[Word], window: Window) {
    let (Some(first), Some(last)) = (passage.first(), passage.last()) else {
        return;
    };
    let (first_tick, end_tick) = window.ticks;
    let start_tick =
        ms_tick(first.from_ms, window.time_base, false).map(|tick| tick.max(first_tick));
    let stop_tick = ms_tick(last.to_ms, window.time_base, true).map(|tick| tick.min(end_tick));
    let (Some(start_tick), Some(stop_tick)) = (start_tick, stop_tick) else {
        return;
    };
    let stop_tick = stop_tick.max(start_tick.saturating_add(1)).min(end_tick);
    let words: String = passage.iter().map(|word| word.text.as_str()).collect();
    let words = words.trim();
    if start_tick >= stop_tick || words.is_empty() {
        return;
    }
    if !answer.text.is_empty() {
        answer.text.push('\n');
    }
    let start = answer.text.len();
    answer.text.push_str(words);
    let (Ok(start), Ok(end)) = (
        u64::try_from(start),
        u64::try_from(answer.text.len().saturating_sub(1)),
    ) else {
        return;
    };
    answer.segments.push(AnswerSegment {
        start,
        end,
        location: AnswerLocation::Audio {
            start_tick,
            end_tick: stop_tick,
            channel: 0,
        },
    });
}

/// The capture's bytes after the header, read in place by the decoder.
pub(crate) struct Capture {
    input: std::sync::Arc<Vec<u8>>,
    start: usize,
    position: usize,
}

impl Capture {
    pub(crate) const fn new(input: std::sync::Arc<Vec<u8>>, start: usize) -> Self {
        Capture {
            input,
            start,
            position: 0,
        }
    }

    fn media(&self) -> &[u8] {
        self.input.get(self.start..).unwrap_or_default()
    }
}

impl std::io::Read for Capture {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let rest = self.media().get(self.position..).unwrap_or_default();
        let count = rest.len().min(buffer.len());
        if let (Some(target), Some(source)) = (buffer.get_mut(..count), rest.get(..count)) {
            target.copy_from_slice(source);
        }
        self.position = self.position.saturating_add(count);
        Ok(count)
    }
}

impl std::io::Seek for Capture {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        let invalid = |reason: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, reason);
        let length = i128::try_from(self.media().len()).map_err(|_| invalid("too long"))?;
        let position = i128::try_from(self.position).map_err(|_| invalid("too far"))?;
        let target = match to {
            std::io::SeekFrom::Start(offset) => i128::from(offset),
            std::io::SeekFrom::End(offset) => length.saturating_add(i128::from(offset)),
            std::io::SeekFrom::Current(offset) => position.saturating_add(i128::from(offset)),
        };
        self.position = usize::try_from(target).map_err(|_| invalid("seek before the start"))?;
        u64::try_from(self.position).map_err(|_| invalid("too far"))
    }
}

/// A unit decoded to 16-bit mono at the original's rate.
pub(crate) struct Mono {
    pub samples: Vec<i16>,
    pub rate: u32,
}

impl Mono {
    /// `[from_ms, to_ms)` of the unit as a 16-bit mono WAV file.
    pub(crate) fn wav(&self, (from_ms, to_ms): (u64, u64)) -> Result<Vec<u8>, String> {
        let from = samples_in(from_ms, self.rate).ok_or("the region is too long")?;
        let to = samples_in(to_ms, self.rate).ok_or("the region is too long")?;
        let samples = self
            .samples
            .get(from.min(self.samples.len())..to.min(self.samples.len()))
            .unwrap_or_default();
        wav_bytes(samples, self.rate)
    }

    /// The unit's length in milliseconds, unless its rate is zero.
    pub(crate) fn duration_ms(&self) -> Option<u64> {
        let frames = u128::try_from(self.samples.len()).ok()?;
        let ms = frames
            .checked_mul(MS_PER_SECOND)?
            .checked_div(u128::from(self.rate))?;
        u64::try_from(ms).ok()
    }
}

/// Decode `[from_ms, to_ms)` of the capture as 16-bit mono at its own rate:
/// the channels are mixed, as the recognizer hears them.
pub(crate) fn mono_unit(capture: Capture, (from_ms, to_ms): (u64, u64)) -> Result<Mono, String> {
    if to_ms <= from_ms || to_ms.saturating_sub(from_ms) > MAX_UNIT_MS {
        return Err("the unit is empty or too long".to_owned());
    }
    let mut decoder = rodio::Decoder::new(capture)
        .map_err(|error| format!("the original cannot be decoded: {error}"))?;
    let rate = rodio::Source::sample_rate(&decoder).get();
    let channels = usize::from(rodio::Source::channels(&decoder).get());
    let is_sought =
        rodio::Source::try_seek(&mut decoder, std::time::Duration::from_millis(from_ms)).is_ok();
    let skipped = if is_sought {
        0
    } else {
        samples_in(from_ms, rate)
            .and_then(|frames| frames.checked_mul(channels))
            .ok_or("the unit is outside the original")?
    };
    let frames = samples_in(to_ms.saturating_sub(from_ms), rate).ok_or("the unit is too long")?;
    let mut samples = Vec::with_capacity(frames);
    let mut decoded = decoder.skip(skipped);
    while samples.len() < frames {
        let mut sum = 0.0_f32;
        let mut count = 0_u16;
        for sample in decoded.by_ref().take(channels) {
            sum += sample;
            count = count.saturating_add(1);
        }
        if count == 0 {
            break;
        }
        samples.push(pcm(sum / f32::from(count)));
    }
    Ok(Mono { samples, rate })
}

/// Samples per channel in `ms` milliseconds at `rate`.
fn samples_in(ms: u64, rate: u32) -> Option<usize> {
    let samples = u128::from(ms)
        .checked_mul(u128::from(rate))?
        .checked_div(MS_PER_SECOND)?;
    usize::try_from(samples).ok()
}

/// A 16-bit PCM mono WAV file.
fn wav_bytes(samples: &[i16], rate: u32) -> Result<Vec<u8>, String> {
    let data_bytes = samples
        .len()
        .checked_mul(PCM_BYTES)
        .and_then(|bytes| u32::try_from(bytes).ok())
        .ok_or("the region is too long for a WAV file")?;
    let frame_bytes = PCM_BITS / 8;
    let byte_rate = rate
        .checked_mul(u32::from(frame_bytes))
        .ok_or("the sample rate is too high")?;
    let mut bytes = Vec::with_capacity(
        WAV_HEADER_BYTES.saturating_add(samples.len().saturating_mul(PCM_BYTES)),
    );
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&frame_bytes.to_le_bytes());
    bytes.extend_from_slice(&PCM_BITS.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(bytes)
}

/// One sample as signed 16-bit PCM.
fn pcm(sample: f32) -> i16 {
    let scaled = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round();
    #[allow(unknown_lints, lossy_cast)] // clamped to the i16 range above
    let value = scaled as i16;
    value
}

/// Whisper's words from its `-oj` JSON output.
pub(crate) fn heard(json: &[u8]) -> Result<Vec<Heard>, String> {
    let value: serde_json::Value = serde_json::from_slice(json)
        .map_err(|error| format!("whisper's output is not JSON: {error}"))?;
    let transcription = value
        .get("transcription")
        .and_then(serde_json::Value::as_array)
        .ok_or("whisper's output has no transcription")?;
    transcription
        .iter()
        .map(|segment| {
            let offset = |edge: &str| {
                segment
                    .get("offsets")
                    .and_then(|offsets| offsets.get(edge))
                    .and_then(serde_json::Value::as_u64)
                    .ok_or_else(|| format!("a segment has no {edge} offset"))
            };
            Ok(Heard {
                from_ms: offset("from")?,
                to_ms: offset("to")?,
                text: segment
                    .get("text")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn segment(from_ms: u64, to_ms: u64, text: &str) -> Heard {
        Heard {
            from_ms,
            to_ms,
            text: text.to_owned(),
        }
    }

    const MS: (u64, u64) = (1, 1000);

    fn whole(regions: &[(Region, Vec<Heard>)], ticks: (u64, u64)) -> Answer {
        located(
            regions,
            Window {
                ticks,
                time_base: MS,
                start_ms: ticks.0,
            },
        )
    }

    fn region(from_ms: u64, to_ms: u64) -> Region {
        Region { from_ms, to_ms }
    }

    #[test]
    fn a_header_and_where_its_bytes_start_are_read_exactly() {
        let mut input = br#"{"protocol":"mneme.recognition/1","unit":0,"units":2,"media-type":"audio/wav","media-bytes":3,"selector":{"kind":"audio","start-tick":0,"end-tick":30000},"time-base":[1,1000],"channels":1}"#.to_vec();
        input.push(b'\n');
        let header_length = input.len();
        input.extend_from_slice(b"abc");
        let (header, start) = read_input(&input).expect("input");
        assert_eq!(start, header_length);
        assert_eq!(header.time_base, Some(MS));
        assert_eq!(
            header.selector,
            Selector::Audio {
                start_tick: 0,
                end_tick: 30000
            }
        );
        input.push(b'd');
        assert!(
            read_input(&input).is_err(),
            "a byte the header does not count"
        );
        let other =
            br#"{"protocol":"other/1","unit":0,"media-bytes":0,"selector":{"kind":"whole"}}"#;
        let mut other = other.to_vec();
        other.push(b'\n');
        assert!(read_input(&other).is_err());
    }

    #[test]
    fn ticks_and_milliseconds_convert_exactly_in_both_directions() {
        let samples = (1, 48_000);
        assert_eq!(tick_ms(48_000, samples), Some(1000));
        assert_eq!(ms_tick(1000, samples, false), Some(48_000));
        assert_eq!(ms_tick(1, (1, 3), false), Some(0));
        assert_eq!(ms_tick(1, (1, 3), true), Some(1));
        assert_eq!(tick_ms(u64::MAX, (u64::MAX, 1)), None);
    }

    #[test]
    fn speech_closer_than_a_second_is_one_region_within_the_unit() {
        let report = "Detected 4 speech segments:\n\
            Speech segment 0: start = 29.00, end = 221.00\n\
            Speech segment 1: start = 330.00, end = 377.00\n\
            Speech segment 2: start = 600.00, end = 700.00\n\
            Speech segment 3: start = 800.00, end = 1100.00\n\
            not a segment\n";
        assert_eq!(
            speech_regions(report, 10_000),
            vec![region(90, 3970), region(5800, 10_000)]
        );
        assert!(speech_regions("Detected 0 speech segments:\n", 10_000).is_empty());
        // Speech without a second's pause still becomes regions whisper can
        // decode at once.
        let report: String = (0..40)
            .map(|index| {
                format!(
                    "Speech segment {index}: start = {}.00, end = {}.00\n",
                    index * 100,
                    index * 100 + 90
                )
            })
            .collect();
        let regions = speech_regions(&report, 40_000);
        assert_eq!(regions.len(), 2, "{regions:?}");
        assert!(
            regions
                .iter()
                .all(|region| region.to_ms - region.from_ms <= MAX_REGION_MS)
        );
        assert!(regions[0].to_ms <= regions[1].from_ms, "{regions:?}");
    }

    #[test]
    fn words_that_cannot_be_placed_on_the_audio_are_not_published() {
        // A sentence reported at one instant, as whisper does for words it
        // invents past the audio it heard, beside a short real reply.
        let collapsed: Vec<Heard> = ["And", "so", "my", "fellow", "Americans."]
            .iter()
            .map(|word| segment(3000, 3000, &format!(" {word}")))
            .collect();
        let answer = whole(
            &[
                (region(0, 2000), vec![segment(200, 600, " Yes.")]),
                (region(2500, 4000), collapsed),
            ],
            (0, 5000),
        );
        assert_eq!(answer.text, "Yes.");
    }

    #[test]
    fn words_are_placed_by_their_region_on_the_capture() {
        // A unit at 30 s: its second region starts 12 s in.
        let answer = located(
            &[
                (region(0, 3000), vec![segment(100, 600, " First.")]),
                (
                    region(12_000, 14_000),
                    vec![segment(200, 700, " Second"), segment(700, 9_999, " words.")],
                ),
            ],
            Window {
                ticks: (30_000, 60_000),
                time_base: MS,
                start_ms: 30_000,
            },
        );
        assert_eq!(answer.text, "First.\nSecond words.");
        let located: Vec<(u64, u64)> = answer
            .segments
            .iter()
            .map(|segment| match segment.location {
                AnswerLocation::Audio {
                    start_tick,
                    end_tick,
                    ..
                } => (start_tick, end_tick),
            })
            .collect();
        // A word whisper stretches past its region ends with the region.
        assert_eq!(located, vec![(30_100, 30_600), (42_200, 44_000)]);
    }

    #[test]
    fn a_word_without_length_keeps_one_tick() {
        let answer = whole(
            &[(region(0, 5000), vec![segment(800, 800, " Yes.")])],
            (0, 5000),
        );
        assert_eq!(
            answer.segments,
            vec![AnswerSegment {
                start: 0,
                end: 3,
                location: AnswerLocation::Audio {
                    start_tick: 800,
                    end_tick: 801,
                    channel: 0
                }
            }]
        );
    }

    #[test]
    fn pauses_and_length_split_passages() {
        let pause = whole(
            &[(
                region(0, 3000),
                vec![segment(0, 500, " one"), segment(2000, 2500, " two")],
            )],
            (0, 60_000),
        );
        assert_eq!(pause.text, "one\ntwo");
        let long: Vec<Heard> = (0..20)
            .map(|index| segment(index * 1000, index * 1000 + 900, " word"))
            .collect();
        let answer = whole(&[(region(0, 20_000), long)], (0, 60_000));
        assert_eq!(answer.segments.len(), 2, "{answer:?}");
    }

    #[test]
    fn markers_are_dropped_and_parenthesised_speech_is_kept() {
        let answer = whole(
            &[(
                region(0, 30_000),
                vec![
                    segment(0, 2000, " [BLANK_AUDIO]"),
                    segment(2000, 2500, " ["),
                    segment(2500, 3000, "Music"),
                    segment(3000, 3500, "]"),
                    segment(3500, 4000, " (music)"),
                    segment(4500, 5000, " ♪"),
                    segment(5000, 5400, " We"),
                    segment(5400, 5800, " chose"),
                    segment(5800, 6200, " (the"),
                    segment(6200, 6600, " database"),
                    segment(6600, 7000, " we"),
                    segment(7000, 7400, " know)."),
                ],
            )],
            (0, 30_000),
        );
        assert_eq!(answer.text, "We chose (the database we know).");
        let unclosed = whole(
            &[(
                region(0, 5000),
                vec![
                    segment(0, 400, " Use"),
                    segment(400, 800, " (or"),
                    segment(800, 1200, " not."),
                    segment(1200, 1600, " Next"),
                    segment(1600, 2000, " sentence."),
                ],
            )],
            (0, 5000),
        );
        assert_eq!(unclosed.text, "Use (or not.\nNext sentence.");
    }

    #[test]
    fn multibyte_text_spans_end_on_its_last_byte() {
        let answer = whole(
            &[(
                region(0, 3000),
                vec![segment(0, 1000, " café."), segment(1000, 2000, " naïve")],
            )],
            (0, 10_000),
        );
        assert_eq!(answer.text, "café.\nnaïve");
        let spans: Vec<(u64, u64)> = answer
            .segments
            .iter()
            .map(|segment| (segment.start, segment.end))
            .collect();
        assert_eq!(spans, vec![(0, 5), (7, 12)]);
        for (start, end) in spans {
            let text = answer
                .text
                .get(usize::try_from(start).expect("start")..=usize::try_from(end).expect("end"));
            assert!(
                text.is_some(),
                "{start}..={end} lies on character boundaries"
            );
        }
    }

    /// A stereo WAV whose left channel is silent for a second, then loud.
    fn stereo(rate: u32) -> Vec<u8> {
        let mut bytes = wav_bytes(&[], rate).expect("header");
        bytes[22] = 2;
        let byte_rate = rate * 4;
        bytes[28..32].copy_from_slice(&byte_rate.to_le_bytes());
        bytes[32] = 4;
        let frames = rate * 2;
        let data = frames * 4;
        bytes[4..8].copy_from_slice(&(36 + data).to_le_bytes());
        bytes[40..44].copy_from_slice(&data.to_le_bytes());
        for frame in 0..frames {
            let left: i16 = if frame < rate { 0 } else { 20_000 };
            bytes.extend_from_slice(&left.to_le_bytes());
            bytes.extend_from_slice(&0_i16.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn a_unit_is_mixed_to_mono_at_the_original_rate() {
        let rate = 8000_u32;
        let mut input = b"header\n".to_vec();
        let start = input.len();
        input.extend_from_slice(&stereo(rate));
        let mono = mono_unit(
            Capture::new(std::sync::Arc::new(input), start),
            (1000, 1500),
        )
        .expect("mono");
        assert_eq!(mono.rate, rate);
        assert_eq!(mono.samples.len(), 4000, "half a second at 8 kHz");
        assert_eq!(mono.duration_ms(), Some(500));
        let first = mono.samples[0];
        assert!(
            (9_000..11_000).contains(&first),
            "the loud left channel mixed with the silent right: {first}"
        );
        let wav = mono.wav((0, 250)).expect("wav");
        assert_eq!(wav.get(22..24), Some(&1_u16.to_le_bytes()[..]));
        assert_eq!(wav.len(), WAV_HEADER_BYTES + 2000 * PCM_BYTES);
    }

    #[test]
    fn whispers_json_words_are_read_by_offset() {
        let json = br#"{"transcription":[{"timestamps":{"from":"00:00:00,000","to":"00:00:01,500"},"offsets":{"from":0,"to":1500},"text":" Hello."}]}"#;
        assert_eq!(
            heard(json).expect("segments"),
            vec![segment(0, 1500, " Hello.")]
        );
        assert!(heard(br#"{"result":{}}"#).is_err());
    }
}
