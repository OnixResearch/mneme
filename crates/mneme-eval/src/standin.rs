//! Stand-ins for whisper.cpp's `whisper-cli` and `whisper-vad-speech-segments`
//! that hear tones instead of speech, so the voice notes suite exercises the
//! real worker deterministically.
//!
//! Both read the 16-bit mono WAV files the worker writes. A burst of tone is
//! one word: its pitch names it (440 Hz `alpha`, 550 Hz `bravo`, 660 Hz
//! `charlie`, 770 Hz `delta`, 880 Hz `echo.`, which ends a sentence) and its
//! edges are the word's times. The speech finder reports bursts as speech
//! segments, as Silero VAD would; the recognizer writes whisper's JSON beside
//! each input. Because the words come from the audio it is handed, a unit
//! that loses or repeats audio loses or repeats words.
//!
//! whisper's `--prompt` chooses a behaviour, kept beside the model file:
//! `fail` fails, `flaky` fails its first call, `slow` marks that it started
//! and waits for a `release` file, and `command` hears `delete this note.`.

/// Milliseconds one loudness measure covers.
const FRAME_MS: u64 = 10;
/// Root-mean-square level above which a frame is tone.
const TONE_LEVEL: f64 = 0.05;
/// Quiet frames that end a burst.
const QUIET_FRAMES_IN_BURST: u64 = 3;
/// Bursts closer than this are one speech segment, as Silero splits them.
const SEGMENT_GAP_MS: u64 = 100;
/// Audio a speech segment is widened by, as Silero pads it.
const SEGMENT_PAD_MS: u64 = 30;
/// Words of tones, by pitch.
const WORDS: [(f64, &str); 5] = [
    (440.0, "alpha"),
    (550.0, "bravo"),
    (660.0, "charlie"),
    (770.0, "delta"),
    (880.0, "echo."),
];
/// What the `command` behaviour hears, burst by burst.
const COMMAND: [&str; 3] = ["delete", "this", "note."];
/// The most bursts one file is heard as.
const MAX_BURSTS: usize = 100_000;
/// How long `slow` waits to be released.
const SLOW_WAIT: std::time::Duration = std::time::Duration::from_secs(60);
const SLOW_POLL: std::time::Duration = std::time::Duration::from_millis(50);

/// A tone burst in milliseconds from the file's start, and its pitch.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Burst {
    from_ms: u64,
    to_ms: u64,
    hertz: f64,
}

/// Run `whisper-vad-speech-segments`' stand-in: print the speech segments of
/// `--file`.
pub fn speech_segments(arguments: &[String]) -> Result<String, String> {
    let file = value(arguments, "--file").ok_or("--file is required")?;
    let bursts = bursts(&read_wav(std::path::Path::new(file))?)?;
    let mut segments: Vec<(u64, u64)> = Vec::with_capacity(bursts.len());
    for burst in bursts {
        let from_ms = burst.from_ms.saturating_sub(SEGMENT_PAD_MS);
        let to_ms = burst.to_ms.saturating_add(SEGMENT_PAD_MS);
        match segments.last_mut() {
            Some(last) if from_ms <= last.1.saturating_add(SEGMENT_GAP_MS) => last.1 = to_ms,
            Some(_) | None => segments.push((from_ms, to_ms)),
        }
    }
    let mut report = format!("Detected {} speech segments:\n", segments.len());
    for (index, (from_ms, to_ms)) in segments.iter().enumerate() {
        report.push_str(&format!(
            "Speech segment {index}: start = {}.00, end = {}.00\n",
            from_ms / FRAME_MS,
            to_ms / FRAME_MS
        ));
    }
    Ok(report)
}

/// Run `whisper-cli`'s stand-in: write `<file>.json` with the words of each
/// `--file`.
pub fn recognize(arguments: &[String]) -> Result<(), String> {
    let model = std::path::Path::new(value(arguments, "--model").ok_or("--model is required")?);
    let place = model.parent().ok_or("the model has no directory")?;
    let behaviour = value(arguments, "--prompt").unwrap_or("words");
    let behaviour = match behaviour {
        "flaky" if !place.join("failed-once").exists() => {
            std::fs::write(place.join("failed-once"), b"").map_err(|error| error.to_string())?;
            "fail"
        }
        "slow" => {
            std::fs::write(place.join("started"), b"").map_err(|error| error.to_string())?;
            wait_for(&place.join("release"))?;
            "words"
        }
        other => other,
    };
    if behaviour == "fail" {
        return Err("the stand-in recognizer failed".to_owned());
    }
    for file in values(arguments, "--file") {
        let path = std::path::Path::new(file);
        let audio = read_wav(path)?;
        let heard = bursts(&audio)?;
        // Like whisper, which hears "You" in silence: a file without a tone
        // is not a file without words.
        if heard.is_empty() {
            let length_ms = u64::try_from(audio.0.len())
                .ok()
                .and_then(|samples| samples.checked_mul(1000))
                .and_then(|scaled| scaled.checked_div(u64::from(audio.1)))
                .ok_or("the WAV has no rate")?;
            let output = serde_json::json!({"transcription": [{
                "offsets": {"from": 0, "to": length_ms},
                "text": " You",
            }]});
            write_answer(path, &output)?;
            continue;
        }
        let words: Vec<serde_json::Value> = heard
            .iter()
            .zip(COMMAND.iter().cycle())
            .map(|(burst, command)| {
                let word = if behaviour == "command" {
                    command
                } else {
                    word_of(burst.hertz)
                };
                serde_json::json!({
                    "offsets": {"from": burst.from_ms, "to": burst.to_ms},
                    "text": format!(" {word}"),
                })
            })
            .collect();
        write_answer(path, &serde_json::json!({"transcription": words}))?;
    }
    Ok(())
}

/// Write `whisper-cli`'s answer for one file beside it, as `<file>.json`.
fn write_answer(path: &std::path::Path, answer: &serde_json::Value) -> Result<(), String> {
    let mut name = path.as_os_str().to_owned();
    name.push(".json");
    std::fs::write(std::path::PathBuf::from(name), answer.to_string())
        .map_err(|error| error.to_string())
}

#[allow(unknown_lints, ambient_clock)] // the stand-in waits a bounded time to be released
fn wait_for(release: &std::path::Path) -> Result<(), String> {
    let started = std::time::Instant::now();
    while !release.exists() {
        if started.elapsed() > SLOW_WAIT {
            return Err("the stand-in recognizer was never released".to_owned());
        }
        std::thread::sleep(SLOW_POLL);
    }
    Ok(())
}

/// The value after the last `name` in the arguments.
fn value<'a>(arguments: &'a [String], name: &str) -> Option<&'a str> {
    values(arguments, name).last().copied()
}

/// The value after each `name` in the arguments.
fn values<'a>(arguments: &'a [String], name: &str) -> Vec<&'a str> {
    arguments
        .windows(2)
        .filter(|pair| pair.first().is_some_and(|flag| flag == name))
        .filter_map(|pair| pair.get(1).map(String::as_str))
        .collect()
}

/// The word a pitch names: the nearest of [`WORDS`].
fn word_of(hertz: f64) -> &'static str {
    WORDS
        .iter()
        .min_by(|(left, _), (right, _)| (left - hertz).abs().total_cmp(&(right - hertz).abs()))
        .map_or("", |(_, word)| word)
}

/// A 16-bit mono WAV file's samples, scaled to [-1, 1], and its rate.
fn read_wav(path: &std::path::Path) -> Result<(Vec<f64>, u32), String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let field = |at: usize, length: usize| bytes.get(at..at.saturating_add(length));
    let is_mono_pcm = field(0, 4) == Some(b"RIFF".as_slice())
        && field(20, 4) == Some([1, 0, 1, 0].as_slice())
        && field(34, 2) == Some([16, 0].as_slice());
    if !is_mono_pcm {
        return Err(format!("{} is not 16-bit mono PCM WAV", path.display()));
    }
    let rate = field(24, 4)
        .and_then(|rate| <[u8; 4]>::try_from(rate).ok())
        .map(u32::from_le_bytes)
        .ok_or("the WAV has no sample rate")?;
    let samples = bytes
        .get(44..)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f64::from(i16::from_le_bytes(*pair)) / f64::from(i16::MAX))
        .collect();
    Ok((samples, rate))
}

/// The tone bursts of a recording.
fn bursts((samples, rate): &(Vec<f64>, u32)) -> Result<Vec<Burst>, String> {
    if *rate < 100 {
        return Err("the WAV has no rate".to_owned());
    }
    // Frame `k` holds the samples from `k` × 10 ms, also where 10 ms is not a
    // whole number of samples.
    let frame_start = |index: u64| {
        index
            .checked_mul(u64::from(*rate))
            .and_then(|scaled| scaled.checked_div(100))
            .and_then(|start| usize::try_from(start).ok())
            .map(|start| start.min(samples.len()))
            .ok_or("the recording is too long")
    };
    let mut found = Vec::new();
    let mut current: Option<(u64, u64)> = None;
    let mut quiet = 0_u64;
    let mut at_ms = 0_u64;
    let mut index = 0_u64;
    loop {
        let (start, end) = (frame_start(index)?, frame_start(index.saturating_add(1))?);
        let Some(chunk) = samples.get(start..end).filter(|chunk| !chunk.is_empty()) else {
            break;
        };
        index = index.saturating_add(1);
        if found.len() >= MAX_BURSTS {
            return Err("the recording holds too many bursts".to_owned());
        }
        let (sum, count) = chunk
            .iter()
            .fold((0.0_f64, 0.0_f64), |(sum, count), sample| {
                (sample.mul_add(*sample, sum), count + 1.0)
            });
        if (sum / count.max(1.0)).sqrt() > TONE_LEVEL {
            quiet = 0;
            current = Some(current.map_or((at_ms, at_ms), |(from, _)| (from, at_ms)));
        } else if let Some(open) = current {
            quiet = quiet.saturating_add(1);
            if quiet >= QUIET_FRAMES_IN_BURST {
                found.push(open);
                current = None;
            }
        }
        at_ms = at_ms.saturating_add(FRAME_MS);
    }
    found.extend(current);
    Ok(found
        .into_iter()
        .map(|(from_ms, last_ms)| {
            let to_ms = last_ms.saturating_add(FRAME_MS);
            Burst {
                from_ms,
                to_ms,
                hertz: pitch(samples, *rate, (from_ms, to_ms)).unwrap_or(0.0),
            }
        })
        .collect())
}

/// A burst's frequency from its zero crossings.
fn pitch(samples: &[f64], rate: u32, (from_ms, to_ms): (u64, u64)) -> Option<f64> {
    let at = |ms: u64| {
        ms.checked_mul(u64::from(rate))?
            .checked_div(1000)
            .and_then(|index| usize::try_from(index).ok())
    };
    let span = samples.get(at(from_ms)?.min(samples.len())..at(to_ms)?.min(samples.len()))?;
    let (crossings, count) =
        span.windows(2)
            .fold((0.0_f64, 1.0_f64), |(crossings, count), pair| {
                let is_crossing = pair
                    .first()
                    .zip(pair.get(1))
                    .is_some_and(|(left, right)| (*left < 0.0) != (*right < 0.0));
                (crossings + if is_crossing { 1.0 } else { 0.0 }, count + 1.0)
            });
    let seconds = count / f64::from(rate);
    Some(crossings / 2.0 / seconds.max(f64::MIN_POSITIVE))
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    fn tone(rate: u32, (from_ms, to_ms): (u64, u64), hertz: f64, total_ms: u64) -> Vec<f64> {
        let total = u64::from(rate)
            .checked_mul(total_ms)
            .and_then(|samples| samples.checked_div(1000))
            .expect("length");
        (0..u32::try_from(total).expect("length"))
            .map(|index| {
                let ms = u64::from(index)
                    .checked_mul(1000)
                    .and_then(|scaled| scaled.checked_div(u64::from(rate)))
                    .expect("ms");
                if (from_ms..to_ms).contains(&ms) {
                    0.5 * (f64::from(index) * hertz * std::f64::consts::TAU / f64::from(rate)).sin()
                } else {
                    0.0
                }
            })
            .collect()
    }

    #[test]
    fn a_burst_is_a_word_named_by_its_pitch_at_its_times() {
        let samples = tone(16_000, (300, 600), 660.0, 1000);
        let found = bursts(&(samples, 16_000)).expect("bursts");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].from_ms, found[0].to_ms), (300, 600));
        assert_eq!(word_of(found[0].hertz), "charlie");
    }
}
