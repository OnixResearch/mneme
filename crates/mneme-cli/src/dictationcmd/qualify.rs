//! A paced, actual-backend lane. No fixture recognizer, no repeated file
//! transcription and no reference text in the inference request/configuration.

use std::io::Write;

#[cfg(not(target_os = "android"))]
mod timing;

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(long)]
    config: std::path::PathBuf,
    /// Canonical PCM16 mono 16 kHz WAV, paced against a monotonic clock.
    #[arg(long)]
    audio: std::path::PathBuf,
    #[arg(long)]
    audio_sha256: String,
    /// Independent truth: not opened until the inference connection has ended.
    #[arg(long)]
    reference: std::path::PathBuf,
    #[arg(long)]
    reference_sha256: String,
    /// Optional independent speech-end frame labels, withheld until inference ends.
    #[arg(long, requires = "speech_ends_sha256")]
    speech_ends: Option<std::path::PathBuf>,
    #[arg(long, requires = "speech_ends")]
    speech_ends_sha256: Option<String>,
    /// Frozen before the run; not adjusted from its measured accuracy.
    #[arg(long)]
    max_wer: f64,
    #[arg(long)]
    max_first_provisional_ms: u64,
    #[arg(long)]
    max_stable_utterance_ms: u64,
    #[arg(long, default_value_t = 2)]
    minimum_final_utterances: usize,
    #[arg(long)]
    report: std::path::PathBuf,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
struct Resources {
    cpu_ticks: Option<u64>,
    rss_bytes: Option<u64>,
    lifetime_peak_rss_bytes: Option<u64>,
}

fn resources(pid: u32) -> Resources {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok();
    let kb = |name: &str| -> Option<u64> {
        status.as_ref()?.lines().find_map(|line| {
            line.strip_prefix(name)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        })
    };
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok();
    let cpu_ticks = stat.as_ref().and_then(|s| {
        let after = s.rsplit_once(')')?.1;
        let fields: Vec<&str> = after.split_whitespace().collect();
        // First field here is field 3; utime/stime are fields 14 and 15.
        fields
            .get(11)?
            .parse::<u64>()
            .ok()?
            .checked_add(fields.get(12)?.parse::<u64>().ok()?)
    });
    Resources {
        cpu_ticks,
        rss_bytes: kb("VmRSS:"),
        lifetime_peak_rss_bytes: kb("VmHWM:"),
    }
}

pub(crate) fn run(args: &Args) -> Result<std::process::ExitCode, crate::CliError> {
    if !args.max_wer.is_finite() || args.max_wer < 0.0 || args.max_wer > 10.0 {
        return Err(crate::dictationcmd::cli(
            "--max-wer must be fixed in [0,10] before qualification",
        ));
    }
    // Reserve a unique report before attempting inference. Reruns cannot erase
    // an earlier failure or quietly improve a previous denominator.
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args.report)
        .map_err(crate::dictationcmd::cli)?;
    let mut report = serde_json::json!({
        "format":"mneme.streaming-dictation-qualification", "version":2,
        "lane":"actual-streaming-backend", "attempts":1, "disposition":"refused",
        "audio-sha256":args.audio_sha256, "reference-sha256":args.reference_sha256,
        "speech-ends-sha256":args.speech_ends_sha256, "endpoint-timing":null,
        "pacing-origin-elapsed-ms":null,
        "max-wer":args.max_wer, "backend":null, "events":[], "final-transcript":null,
        "max-first-provisional-ms":args.max_first_provisional_ms,
        "max-stable-utterance-ms":args.max_stable_utterance_ms,
        "minimum-final-utterances":args.minimum_final_utterances,
        "first-provisional-ms":null, "stable-utterances":[], "final-wer":null,
        "qualified":false, "resource-before":null, "resource-after":null,
        "server-cpu-ticks-delta":null, "cpu-clock-ticks-per-second":null,
        "gpu-memory-bytes":null, "gpu-utilization":null,
        "client-resource-before":null, "client-resource-after":null,
        "resource-notes":"RSS is observed at snapshots; peak RSS is process-lifetime, not run-isolated. CPU ticks are raw host ticks. GPU resources and physical microphone/device latency are unmeasured.",
        "time-origin":"client streaming connection ready before paced first PCM send; includes protocol tail and response delivery, not chunk duration",
        "source-interval-semantics":"server segment start through audio sent when its endpoint response arrives; not word timestamps",
        "error":null
    });
    let result = execute(args, &mut report);
    if let Err(error) = &result {
        report["error"] = serde_json::json!(error);
    }
    serde_json::to_writer_pretty(&mut file, &report).map_err(crate::dictationcmd::cli)?;
    file.write_all(b"\n").map_err(crate::dictationcmd::cli)?;
    file.sync_all().map_err(crate::dictationcmd::cli)?;
    crate::print_json(&report)?;
    if result.is_ok() && report["qualified"] == true {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::FAILURE)
    }
}

#[cfg(not(target_os = "android"))]
fn execute(args: &Args, report: &mut serde_json::Value) -> Result<(), String> {
    let settings = super::settings(&args.config)?;
    let audio = required_audio(args)?;
    let pcm = wav_pcm(&audio)?;
    let frames = pcm.len() as u64 / 2;
    if frames > u64::from(settings.sample_rate) * u64::from(settings.max_session_seconds) {
        return Err("qualification audio exceeds the configured session duration".to_owned());
    }
    report["disposition"] = serde_json::json!("unavailable");
    let (mut connection, identity) =
        mneme_desktop::model::dictation::streaming::Connection::connect(&settings)?;
    let before = resources(settings.server_pid);
    let client_before = resources(std::process::id());
    report["backend"] = serde_json::json!(identity);
    report["disposition"] = serde_json::json!("failed");
    report["resource-before"] = serde_json::to_value(&before).map_err(|e| e.to_string())?;
    report["client-resource-before"] =
        serde_json::to_value(&client_before).map_err(|e| e.to_string())?;
    let mut journal = qualification_journal()?;
    let result = paced_stream(&mut connection, &mut journal, report, pcm, frames);
    let stats = connection.stats();
    // Drop the connection before loading hidden truth: no reference content
    // can reach this inference stream, even on an error path.
    drop(connection);
    let after = resources(settings.server_pid);
    report["resource-after"] = serde_json::to_value(&after).map_err(|e| e.to_string())?;
    report["client-resource-after"] =
        serde_json::to_value(resources(std::process::id())).map_err(|e| e.to_string())?;
    report["server-cpu-ticks-delta"] = serde_json::json!(
        after
            .cpu_ticks
            .zip(before.cpu_ticks)
            .and_then(|(a, b)| a.checked_sub(b))
    );
    report["stream-accounting"] = serde_json::to_value(stats).map_err(|e| e.to_string())?;
    report["first-provisional-ms"] = serde_json::json!(journal.first_provisional_ms);
    report["stable-utterances"] = stable_utterances(&journal);
    let transcript = journal_transcript(&journal);
    report["final-transcript"] = serde_json::json!(transcript);
    result?;
    score_transcript(args, report, &journal, &transcript, frames)
}

/// Read the exact frozen qualification audio and verify its declared digest.
#[cfg(not(target_os = "android"))]
fn required_audio(args: &Args) -> Result<Vec<u8>, String> {
    let audio = mneme_desktop::model::dictation::files::bounded_file(
        &args.audio,
        mneme_desktop::model::audio::MAX_AUDIO_BYTES as u64,
    )?;
    if mneme_desktop::model::dictation::streaming::sha256_bytes(&audio) != args.audio_sha256 {
        return Err("qualification audio differs from the frozen digest".to_owned());
    }
    Ok(audio)
}

/// A non-retained qualification journal that accepts incremental revisions.
#[cfg(not(target_os = "android"))]
fn qualification_journal() -> Result<mneme_desktop::model::dictation::Journal, String> {
    let session = mneme_store::payload::random_hex(16).map_err(|e| e.to_string())?;
    let mut journal =
        mneme_desktop::model::dictation::Journal::new(mneme_desktop::model::dictation::Start {
            session_id: session.clone(),
            target_document: "qualification-only".to_owned(),
            target_scope: "user:qualification".to_owned(),
            retention: mneme_desktop::model::dictation::Retention::NonRetained,
            anchor: mneme_desktop::model::dictation::anchor_marker(&session),
            selection: String::new(),
            audio_path: String::new(),
            sample_rate: 16_000,
            channels: 1,
        })?;
    journal.lifecycle = mneme_desktop::model::dictation::Lifecycle::Listening;
    Ok(journal)
}

/// Pace the frozen PCM at real-time speed and collect every incremental event.
#[cfg(not(target_os = "android"))]
#[allow(unknown_lints, ambient_clock)] // qualification paces input and measures latency on the wall clock
fn paced_stream(
    connection: &mut mneme_desktop::model::dictation::streaming::Connection,
    journal: &mut mneme_desktop::model::dictation::Journal,
    report: &mut serde_json::Value,
    pcm: &[u8],
    frames: u64,
) -> Result<(), String> {
    let origin = std::time::Instant::now();
    report["pacing-origin-elapsed-ms"] = serde_json::json!(connection.elapsed_ms());
    let mut event_bytes = 0usize;
    // A 100 ms PCM block is one new part of a single continuous stream.
    // While waiting for the next part, keep reading revisions and finals.
    for (index, block) in pcm.chunks(3200).enumerate() {
        let due = std::time::Duration::from_millis(index as u64 * 100);
        while origin.elapsed() < due {
            receive(connection, journal, report, &mut event_bytes)?;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        connection.send_pcm(block, 1, 16_000)?;
        receive(connection, journal, report, &mut event_bytes)?;
    }
    // Do not make tail silence arrive before the WAV's final frame time.
    let input_end = std::time::Duration::from_secs_f64(frames as f64 / 16_000.0);
    while origin.elapsed() < input_end {
        receive(connection, journal, report, &mut event_bytes)?;
    }
    connection.input_finished()?;
    let tail = std::time::Instant::now();
    while !connection.is_finished() {
        if tail.elapsed() > std::time::Duration::from_secs(30) {
            return Err(
                "sherpa did not acknowledge the incremental input's end within 30 seconds"
                    .to_owned(),
            );
        }
        receive(connection, journal, report, &mut event_bytes)?;
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
fn stable_utterances(journal: &mneme_desktop::model::dictation::Journal) -> serde_json::Value {
    serde_json::json!(journal.finalized.iter().zip(&journal.stable_latencies_ms)
        .map(|(u,latency)| serde_json::json!({"id":u.id,"sequence":u.sequence,"start-frame":u.start_frame,
            "source-start-frame":u.source_start_frame,
            "end-frame":u.end_frame,"stable-from-segment-start-ms":latency,"text":u.text})).collect::<Vec<_>>())
}

#[cfg(not(target_os = "android"))]
fn journal_transcript(journal: &mneme_desktop::model::dictation::Journal) -> String {
    journal
        .finalized
        .iter()
        .map(|u| u.text.as_str())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Score the transcript against hidden truth stored only after inference ended.
#[cfg(not(target_os = "android"))]
fn score_transcript(
    args: &Args,
    report: &mut serde_json::Value,
    journal: &mneme_desktop::model::dictation::Journal,
    transcript: &str,
    frames: u64,
) -> Result<(), String> {
    let reference =
        mneme_desktop::model::dictation::files::bounded_file(&args.reference, 256 * 1024)?;
    if mneme_desktop::model::dictation::streaming::sha256_bytes(&reference) != args.reference_sha256
    {
        return Err("independent reference differs from the frozen digest".to_owned());
    }
    let reference = std::str::from_utf8(&reference).map_err(|e| e.to_string())?;
    let score = wer(reference, transcript)?;
    report["final-wer"] = serde_json::json!(score);
    // Silence has no first provisional; that is null, never a zero latency.
    let is_speech_expected = !words(reference).is_empty();
    let has_requested_timing = timing::record(args, report, journal, is_speech_expected, frames)?;
    let duration_ms = frames * 1000 / 16_000;
    let is_incremental = !is_speech_expected
        || journal
            .first_provisional_ms
            .is_some_and(|ms| ms < duration_ms);
    let final_count = journal.finalized.len();
    let has_enough_finals = !is_speech_expected || final_count >= args.minimum_final_utterances;
    let is_latency_admitted = !is_speech_expected
        || journal
            .first_provisional_ms
            .is_some_and(|ms| ms <= args.max_first_provisional_ms)
            && journal
                .stable_latencies_ms
                .iter()
                .all(|ms| *ms <= args.max_stable_utterance_ms);
    report["incremental-provisional-observed"] = serde_json::json!(is_incremental);
    report["latency-admitted"] = serde_json::json!(is_latency_admitted);
    report["final-utterance-count"] = serde_json::json!(final_count);
    report["disposition"] = serde_json::json!("complete");
    report["qualified"] = serde_json::json!(
        score <= args.max_wer
            && is_incremental
            && has_enough_finals
            && is_latency_admitted
            && has_requested_timing
    );
    Ok(())
}

#[cfg(target_os = "android")]
fn execute(_args: &Args, report: &mut serde_json::Value) -> Result<(), String> {
    report["disposition"] = serde_json::json!("unavailable");
    Err(
        "actual streaming qualification requires the supported Linux server attribution path"
            .to_owned(),
    )
}

#[cfg(not(target_os = "android"))]
fn receive(
    connection: &mut mneme_desktop::model::dictation::streaming::Connection,
    journal: &mut mneme_desktop::model::dictation::Journal,
    report: &mut serde_json::Value,
    event_bytes: &mut usize,
) -> Result<(), String> {
    let Some(hypothesis) = connection.read()? else {
        return Ok(());
    };
    *event_bytes = event_bytes
        .checked_add(hypothesis.text.len())
        .ok_or("qualification event byte overflow")?;
    let events = report["events"]
        .as_array_mut()
        .ok_or("qualification event array is invalid")?;
    if events.len() >= 16_384 || *event_bytes > 8 * 1024 * 1024 {
        return Err("qualification event log reached its bound".to_owned());
    }
    events.push(serde_json::to_value(&hypothesis).map_err(|e| e.to_string())?);
    if hypothesis.is_final {
        let latency = hypothesis
            .elapsed_ms
            .saturating_sub(hypothesis.start_frame * 1000 / 16_000);
        journal.finalize(
            hypothesis.sequence,
            hypothesis.text,
            hypothesis.start_frame,
            hypothesis.end_frame,
            latency,
        )?;
    } else {
        journal.revise(
            hypothesis.sequence,
            hypothesis.text,
            hypothesis.start_frame,
            hypothesis.end_frame,
            hypothesis.elapsed_ms,
        )?;
    }
    Ok(())
}

fn wav_pcm(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() < 46
        || bytes.get(..4) != Some(b"RIFF")
        || bytes.get(8..16) != Some(b"WAVEfmt ")
        || bytes.get(16..24) != Some(&[16, 0, 0, 0, 1, 0, 1, 0])
        || bytes.get(24..28) != Some(&16_000_u32.to_le_bytes())
        || bytes.get(28..32) != Some(&32_000_u32.to_le_bytes())
        || bytes.get(32..36) != Some(&[2, 0, 16, 0])
        || bytes.get(36..40) != Some(b"data")
    {
        return Err("qualification requires a canonical PCM16 mono 16 kHz WAV, not an assumed decoder format".to_owned());
    }
    let length = |field: &[u8], missing: &str| -> Result<usize, String> {
        let value = u32::from_le_bytes(field.try_into().map_err(|_| missing.to_owned())?);
        usize::try_from(value).map_err(|error| error.to_string())
    };
    let declared = length(&bytes[40..44], "WAV length missing")?;
    let riff = length(&bytes[4..8], "RIFF length missing")?;
    if declared != bytes.len() - 44 || !declared.is_multiple_of(2) || riff != bytes.len() - 8 {
        return Err("qualification WAV lengths are inconsistent".to_owned());
    }
    Ok(&bytes[44..])
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'')
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn wer(reference: &str, hypothesis: &str) -> Result<f64, String> {
    let reference = words(reference);
    let hypothesis = words(hypothesis);
    if reference.len() > 4096 || hypothesis.len() > 4096 {
        return Err("WER comparison exceeds 4096 words".to_owned());
    }
    if reference.is_empty() {
        return Ok(if hypothesis.is_empty() {
            0.0
        } else {
            hypothesis.len() as f64
        });
    }
    let mut row: Vec<usize> = (0..=hypothesis.len()).collect();
    for (index, expected) in reference.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = index + 1;
        for (column, actual) in hypothesis.iter().enumerate() {
            let old = row[column + 1];
            row[column + 1] = (diagonal + usize::from(expected != actual))
                .min(old + 1)
                .min(row[column] + 1);
            diagonal = old;
        }
    }
    Ok(row[hypothesis.len()] as f64 / reference.len() as f64)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    #[test]
    fn finalized_accuracy_counts_insertions_deletions_and_substitutions() {
        assert_eq!(
            wer("Alice recorded 16 samples", "Alice recorded 60 samples").expect("substitution"),
            0.25
        );
        assert_eq!(wer("one two", "one extra two").expect("insertion"), 0.5);
        assert_eq!(wer("one two", "two").expect("deletion"), 0.5);
        assert_eq!(wer("", "hallucinated words").expect("silence"), 2.0);
    }
}
