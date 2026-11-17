//! The whisper.cpp recognition worker.
//!
//! A recognition job runs this command once per unit of an audio capture
//! (`mneme.recognition/1`): it reads a JSON header line and the capture's
//! bytes from stdin, and answers with the unit's text and where each
//! segment lies on the capture.
//!
//! The worker decodes the original and hands `whisper-cli` the unit with a
//! margin of audio on each side, as 16-bit PCM WAV at the original's rate and
//! channel count; whisper resamples it, optionally keeps only speech (Silero
//! VAD) and reports each word with its time. A word belongs to the unit its
//! middle falls in, so the margins never yield the same words twice, and the
//! unit's words are regrouped into passages at sentence ends, pauses and a
//! length bound. Bracketed non-speech markers such as `[BLANK_AUDIO]` are
//! dropped. A unit with no speech answers with no text, which publishes no
//! transcript.

const PROTOCOL: &str = "mneme.recognition/1";
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_MEDIA_BYTES: u64 = 256 * 1024 * 1024;
/// Longest stretch of audio, margins included, one unit hands the model.
const MAX_SLICE_MS: u64 = 60 * 60 * 1000;
const MS_PER_SECOND: u128 = 1000;
const WAV_HEADER_BYTES: usize = 44;
const PCM_BITS: u16 = 16;
const PCM_BYTES: usize = 2;
/// Most silence between two words of one passage.
const MAX_WORD_GAP_MS: u64 = 1000;
/// Longest passage.
const MAX_PASSAGE_MS: u64 = 15_000;

/// Run one recognition unit through whisper.cpp.
#[derive(clap::Args, Debug)]
pub(crate) struct Args {
    /// Absolute path of whisper.cpp's `whisper-cli`.
    #[arg(long)]
    pub whisper_cli: std::path::PathBuf,
    /// The ggml model file.
    #[arg(long)]
    pub model: std::path::PathBuf,
    /// A Silero VAD model (ggml); without it every unit is transcribed whole.
    #[arg(long)]
    pub vad_model: Option<std::path::PathBuf>,
    /// The spoken language, such as `en`.
    #[arg(long, default_value = "en")]
    pub language: String,
    /// Words to expect, passed as whisper's initial prompt.
    #[arg(long)]
    pub prompt: Option<String>,
    /// Decoding threads.
    #[arg(long, default_value_t = 4)]
    pub threads: u32,
    /// Audio before and after each unit the model also hears, in milliseconds.
    #[arg(long, default_value_t = 1000)]
    pub margin_ms: u64,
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
    Audio {
        start_tick: u64,
        end_tick: u64,
        channel: u32,
    },
}

/// One segment as whisper reports it, in milliseconds from the slice start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Heard {
    pub from_ms: u64,
    pub to_ms: u64,
    pub text: String,
}

/// Where a unit lies on the capture and how its slice was cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Window {
    /// The unit's first and end tick, half-open.
    pub ticks: (u64, u64),
    /// Seconds per tick.
    pub time_base: (u64, u64),
    /// Where the slice starts on the capture, in milliseconds.
    pub slice_start_ms: u64,
}

/// An answer that says the unit cannot be recognized by this worker.
pub(crate) const fn unsupported() -> Answer {
    Answer {
        status: Status::Unsupported,
        text: String::new(),
        segments: Vec::new(),
    }
}

/// Split stdin into its header and the capture's bytes.
pub(crate) fn read_input(input: &[u8]) -> Result<(Header, &[u8]), String> {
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
    let media = input
        .get(line_end.saturating_add(1)..)
        .ok_or("the input ends after its header")?;
    if u64::try_from(media.len()).ok() != Some(header.media_bytes) {
        return Err("the capture's length does not match its header".to_owned());
    }
    Ok((header, media))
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

/// A spoken word of the unit, located on the capture in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Word {
    from_ms: u64,
    to_ms: u64,
    /// The word as whisper wrote it, with its leading space.
    text: String,
}

/// The closing bracket of a non-speech marker that `token` opens.
fn marker_close(token: &str) -> Option<char> {
    match token.chars().next() {
        Some('[') => Some(']'),
        Some('(') => Some(')'),
        Some(_) | None => None,
    }
}

/// Whether a word ends a sentence.
fn is_sentence_end(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', ')'])
        .ends_with(['.', '?', '!', '…'])
}

/// The unit's answer from whisper's words of its slice: the words whose
/// middle lies in the unit, grouped into passages, one per line.
pub(crate) fn located(heard: &[Heard], window: Window) -> Answer {
    let mut answer = Answer {
        status: Status::Complete,
        text: String::new(),
        segments: Vec::new(),
    };
    for passage in passages(&words(heard, window)) {
        append(&mut answer, passage, window);
    }
    answer
}

/// Whisper's words with non-speech markers removed, keeping those whose
/// middle lies in the unit. Punctuation whisper reports apart joins the word
/// before it.
fn words(heard: &[Heard], window: Window) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::with_capacity(heard.len());
    let mut open_marker: Option<char> = None;
    for token in heard {
        let trimmed = token.text.trim();
        if let Some(close) = open_marker {
            if trimmed.ends_with(close) {
                open_marker = None;
            }
            continue;
        }
        if let Some(close) = marker_close(trimmed) {
            if !trimmed.ends_with(close) {
                open_marker = Some(close);
            }
            continue;
        }
        if !trimmed.chars().any(char::is_alphanumeric) {
            if let Some(last) = words.last_mut().filter(|_| is_sentence_end(trimmed)) {
                last.text.push_str(trimmed);
            }
            continue;
        }
        let (Some(from_ms), Some(to_ms)) = (
            window.slice_start_ms.checked_add(token.from_ms),
            window
                .slice_start_ms
                .checked_add(token.to_ms.max(token.from_ms)),
        ) else {
            continue;
        };
        if is_in_unit(from_ms, to_ms, window) {
            words.push(Word {
                from_ms,
                to_ms,
                text: token.text.clone(),
            });
        }
    }
    words
}

/// Whether a word's middle lies in the unit.
fn is_in_unit(from_ms: u64, to_ms: u64, window: Window) -> bool {
    let middle_ms = from_ms.saturating_add(to_ms.saturating_sub(from_ms) / 2);
    let (first_tick, end_tick) = window.ticks;
    ms_tick(middle_ms, window.time_base, false)
        .is_some_and(|middle| first_tick <= middle && middle < end_tick)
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

/// The slice of the original to hand the model, in milliseconds: the unit
/// widened by `margin_ms` on each side, never before the capture's start.
pub(crate) fn slice_ms(window_ms: (u64, u64), margin_ms: u64) -> Option<(u64, u64)> {
    let (start, end) = window_ms;
    let from = start.saturating_sub(margin_ms);
    let to = end.checked_add(margin_ms)?;
    (to > from && to.saturating_sub(from) <= MAX_SLICE_MS).then_some((from, to))
}

/// Decode the original and keep `[from_ms, to_ms)` as 16-bit PCM WAV bytes,
/// at the original's rate and channel count.
pub(crate) fn wav_slice(media: &[u8], (from_ms, to_ms): (u64, u64)) -> Result<Vec<u8>, String> {
    let mut decoder = rodio::Decoder::new(std::io::Cursor::new(media.to_vec()))
        .map_err(|error| format!("the original cannot be decoded: {error}"))?;
    let rate = rodio::Source::sample_rate(&decoder).get();
    let channels = rodio::Source::channels(&decoder).get();
    let skipped =
        if rodio::Source::try_seek(&mut decoder, std::time::Duration::from_millis(from_ms)).is_ok()
        {
            0
        } else {
            samples_in(from_ms, rate, channels).ok_or("the slice is outside the original")?
        };
    let wanted =
        samples_in(to_ms.saturating_sub(from_ms), rate, channels).ok_or("the slice is too long")?;
    let samples: Vec<f32> = decoder.skip(skipped).take(wanted).collect();
    wav_bytes(&samples, rate, channels)
}

/// Interleaved samples in `ms` milliseconds of audio.
fn samples_in(ms: u64, rate: u32, channels: u16) -> Option<usize> {
    let samples = u128::from(ms)
        .checked_mul(u128::from(rate))?
        .checked_mul(u128::from(channels))?
        .checked_div(MS_PER_SECOND)?;
    usize::try_from(samples).ok()
}

/// A 16-bit PCM WAV file of interleaved samples.
fn wav_bytes(samples: &[f32], rate: u32, channels: u16) -> Result<Vec<u8>, String> {
    let data_bytes = samples
        .len()
        .checked_mul(PCM_BYTES)
        .and_then(|bytes| u32::try_from(bytes).ok())
        .ok_or("the slice is too long for a WAV file")?;
    let frame_bytes = channels
        .checked_mul(PCM_BITS / 8)
        .ok_or("too many channels")?;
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
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&frame_bytes.to_le_bytes());
    bytes.extend_from_slice(&PCM_BITS.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for sample in samples {
        bytes.extend_from_slice(&pcm(*sample).to_le_bytes());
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

/// Whisper's segments from its `-oj` JSON output.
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

    #[test]
    fn a_header_and_its_bytes_are_read_exactly() {
        let mut input = br#"{"protocol":"mneme.recognition/1","unit":0,"units":2,"media-type":"audio/wav","media-bytes":3,"selector":{"kind":"audio","start-tick":0,"end-tick":30000},"time-base":[1,1000],"channels":1}"#.to_vec();
        input.push(b'\n');
        input.extend_from_slice(b"abc");
        let (header, media) = read_input(&input).expect("input");
        assert_eq!(media, b"abc");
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
    fn a_word_belongs_to_the_unit_its_middle_falls_in() {
        // The slice starts a second before the unit [5 s, 10 s).
        let window = Window {
            ticks: (5000, 10_000),
            time_base: MS,
            slice_start_ms: 4000,
        };
        let answer = located(
            &[
                segment(200, 900, " before"),
                segment(900, 1400, " crossing"),
                segment(1400, 2000, " inside."),
                segment(3000, 3400, " Next"),
                segment(3400, 3900, " one."),
                segment(5800, 6400, " after"),
            ],
            window,
        );
        assert_eq!(answer.text, "crossing inside.\nNext one.");
        assert_eq!(
            answer.segments,
            vec![
                AnswerSegment {
                    start: 0,
                    end: 15,
                    location: AnswerLocation::Audio {
                        start_tick: 5000,
                        end_tick: 6000,
                        channel: 0
                    }
                },
                AnswerSegment {
                    start: 17,
                    end: 25,
                    location: AnswerLocation::Audio {
                        start_tick: 7000,
                        end_tick: 7900,
                        channel: 0
                    }
                },
            ]
        );
    }

    #[test]
    fn neighbouring_units_share_no_words() {
        let tokens = [
            segment(0, 400, " we"),
            segment(400, 900, " picked"),
            segment(900, 1600, " postgres"),
            segment(1600, 2100, " today"),
        ];
        let first = located(
            &tokens,
            Window {
                ticks: (0, 1200),
                time_base: MS,
                slice_start_ms: 0,
            },
        );
        let second = located(
            &tokens,
            Window {
                ticks: (1200, 2400),
                time_base: MS,
                slice_start_ms: 0,
            },
        );
        // "postgres" ends past the boundary: its middle, 1250 ms, is in the
        // second unit.
        assert_eq!(first.text, "we picked");
        assert_eq!(second.text, "postgres today");
    }

    #[test]
    fn pauses_and_length_split_passages() {
        let window = Window {
            ticks: (0, 60_000),
            time_base: MS,
            slice_start_ms: 0,
        };
        let pause = located(
            &[segment(0, 500, " one"), segment(2000, 2500, " two")],
            window,
        );
        assert_eq!(pause.text, "one\ntwo");
        let long: Vec<Heard> = (0..20)
            .map(|index| segment(index * 1000, index * 1000 + 900, " word"))
            .collect();
        let answer = located(&long, window);
        assert_eq!(answer.segments.len(), 2, "{answer:?}");
    }

    #[test]
    fn non_speech_markers_and_silence_yield_no_transcript() {
        let window = Window {
            ticks: (0, 30_000),
            time_base: MS,
            slice_start_ms: 0,
        };
        let answer = located(
            &[
                segment(0, 2000, " [BLANK_AUDIO]"),
                segment(2000, 2500, " ["),
                segment(2500, 3000, "Music"),
                segment(3000, 3500, "]"),
                segment(3500, 4000, " (upbeat"),
                segment(4000, 4500, " music)"),
                segment(4500, 5000, " ♪"),
                segment(5000, 6000, "   "),
            ],
            window,
        );
        assert_eq!(answer.status, Status::Complete);
        assert!(answer.text.is_empty(), "{answer:?}");
        assert!(answer.segments.is_empty());
    }

    #[test]
    fn multibyte_text_spans_end_on_its_last_byte() {
        let window = Window {
            ticks: (0, 10_000),
            time_base: MS,
            slice_start_ms: 0,
        };
        let answer = located(
            &[segment(0, 1000, " café."), segment(1000, 2000, " naïve")],
            window,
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

    #[test]
    fn a_slice_widens_the_unit_but_never_before_the_start() {
        assert_eq!(slice_ms((0, 30_000), 1000), Some((0, 31_000)));
        assert_eq!(slice_ms((30_000, 60_000), 1000), Some((29_000, 61_000)));
        assert_eq!(slice_ms((0, MAX_SLICE_MS.saturating_add(1)), 0), None);
    }

    #[test]
    fn a_wav_slice_keeps_the_rate_and_channels_of_the_original() {
        let rate = 8000_u32;
        let tone: Vec<f32> = (0..rate * 2)
            .map(|index| if index < rate { 0.0 } else { 0.5 })
            .collect();
        let original = wav_bytes(&tone, rate, 1).expect("original");
        let slice = wav_slice(&original, (1000, 1500)).expect("slice");
        assert_eq!(slice.get(22..24), Some(&1_u16.to_le_bytes()[..]));
        assert_eq!(slice.get(24..28), Some(&rate.to_le_bytes()[..]));
        let data = slice.get(WAV_HEADER_BYTES..).expect("data");
        assert_eq!(data.len(), 4000 * PCM_BYTES, "half a second at 8 kHz");
        let first = i16::from_le_bytes([data[0], data[1]]);
        assert!(
            first > 16_000,
            "the slice starts in the loud second: {first}"
        );
    }

    #[test]
    fn whispers_json_segments_are_read_by_offset() {
        let json = br#"{"transcription":[{"timestamps":{"from":"00:00:00,000","to":"00:00:01,500"},"offsets":{"from":0,"to":1500},"text":" Hello."}]}"#;
        assert_eq!(heard(json).expect("segments"), vec![heard_segment()]);
        assert!(heard(br#"{"result":{}}"#).is_err());
    }

    fn heard_segment() -> Heard {
        segment(0, 1500, " Hello.")
    }
}
