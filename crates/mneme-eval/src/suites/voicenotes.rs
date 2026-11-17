//! Acceptance cases for voice notes: audio imported and retained before any
//! transcription, transcribed later through durable recognition jobs run by
//! the real `mneme audio whisper` worker, and searched, corrected,
//! reprocessed, cancelled and forgotten truthfully.
//!
//! The worker drives a stand-in for `whisper-cli`: a shell script that
//! consumes the audio it is given and writes fixed word timings, chosen by
//! the recognizer's prompt, so every case is deterministic. Decoding, unit
//! slicing, word assignment, passage grouping and publication are the
//! production code.

use serde::Deserialize;

/// Samples per second of the synthetic recordings.
const SAMPLE_RATE: u32 = 8000;
/// Seconds of audio per recognition unit.
const CHUNK_SECONDS: u32 = 5;
/// The stand-in recognizer: `--prompt` chooses what it hears; `flaky`
/// fails its first call and then hears words; `slow` marks that it started
/// and waits to be released (or stopped) before hearing words; `command`
/// hears an instruction.
const STAND_IN: &str = r#"#!/bin/sh
out=""
mode="words"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --output-file) out="$2"; shift ;;
    --prompt) mode="$2"; shift ;;
  esac
  shift
done
while IFS= read -r line || [ -n "$line" ]; do :; done
if [ "$mode" = "slow" ]; then
  : > "${0%/*}/started"
  i=0
  while [ ! -e "${0%/*}/release" ] && [ "$i" -lt 5000000 ]; do i=$((i+1)); done
  mode="words"
fi
if [ "$mode" = "flaky" ]; then
  if [ -e "${0%/*}/failed-once" ]; then mode="words"; else : > "${0%/*}/failed-once"; mode="fail"; fi
fi
case "$mode" in
  fail) echo "the stand-in recognizer failed" >&2; exit 3 ;;
  silence) printf '%s' '{"transcription":[{"offsets":{"from":0,"to":1000},"text":" [BLANK_AUDIO]"}]}' > "$out.json" ;;
  again) printf '%s' '{"transcription":[{"offsets":{"from":1100,"to":1500},"text":" charlie"},{"offsets":{"from":1500,"to":2000},"text":" delta."}]}' > "$out.json" ;;
  command) printf '%s' '{"transcription":[{"offsets":{"from":1100,"to":1400},"text":" delete"},{"offsets":{"from":1400,"to":1700},"text":" this"},{"offsets":{"from":1700,"to":2000},"text":" note."}]}' > "$out.json" ;;
  *) printf '%s' '{"transcription":[{"offsets":{"from":300,"to":700},"text":" lead"},{"offsets":{"from":1100,"to":1500},"text":" alpha"},{"offsets":{"from":1500,"to":2000},"text":" bravo."}]}' > "$out.json" ;;
esac
"#;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MemoCase {
    title: String,
    /// Seconds of audio.
    seconds: u32,
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let memo: MemoCase = super::ui::decode(case)?;
    match case.id.as_str() {
        "an-imported-file-is-retained-before-transcription" => retained_case(&memo),
        "a-capture-made-without-a-recognizer-is-transcribed-later" => later_case(&memo),
        "chunked-passages-keep-their-original-time-and-repeat-no-words" => chunked_case(&memo),
        "silence-failure-and-malformed-input-make-no-transcript" => silence_case(&memo),
        "corrections-survive-reprocessing-and-a-new-session" => correction_case(&memo),
        "cancellation-forgetting-and-scope-are-reported-truthfully" => truthful_case(&memo),
        other => Err(format!("unknown voice note acceptance case {other}")),
    }
}

/// Run voice note cases over the desktop vault, recognition jobs and the
/// whisper.cpp worker.
pub fn execute(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/voice-notes", "voice-notes", run_case)
}

fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// A fresh vault and the stand-in recognizer beside it.
struct Space {
    temp: tempfile::TempDir,
    vault: mneme_desktop::notes::Vault,
}

impl Space {
    fn new() -> Result<Self, String> {
        let (temp, _root, vault) = super::ui::fresh_vault()?;
        let stand_in = temp.path().join("whisper-cli");
        std::fs::write(&stand_in, STAND_IN).map_err(err)?;
        std::fs::set_permissions(
            &stand_in,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .map_err(err)?;
        std::fs::write(temp.path().join("model.bin"), b"stand-in model").map_err(err)?;
        Ok(Space { temp, vault })
    }

    /// A recognizer that hears what `mode` names.
    fn recognizer(
        &self,
        mode: &str,
    ) -> Result<mneme_desktop::notes::workers::recognizer::Settings, String> {
        let json = serde_json::json!({
            "whisper-cli": self.temp.path().join("whisper-cli"),
            "model": self.temp.path().join("model.bin"),
            "chunk-seconds": CHUNK_SECONDS,
            "prompt": mode,
        });
        mneme_desktop::notes::workers::recognizer::Settings::from_json(&json.to_string())
    }

    fn import(
        &self,
        memo: &MemoCase,
    ) -> Result<mneme_desktop::model::media::intake::ImportedAudio, String> {
        self.vault
            .import_audio(
                &wav(memo.seconds)?,
                &memo.title,
                &mneme_desktop::model::media::intake::AudioOrigin::File {
                    name: "memo.wav".to_owned(),
                },
            )
            .map_err(err)
    }

    fn transcribe(
        &self,
        mode: &str,
        capture: mneme_core::SourcePin,
    ) -> Result<mneme_consolidation::recognition::Report, String> {
        self.vault
            .transcribe(
                &self.recognizer(mode)?,
                capture,
                &mneme_recall::inference::InvocationControl::new(),
            )
            .map_err(err)
    }

    fn search(&self, query: &str) -> Result<mneme_notes::search::Report, String> {
        let index = self.vault.index().map_err(err)?;
        mneme_notes::search::run(&index, query, 50).map_err(mneme_notes::search::Refusal::reason)
    }

    /// The located passages a search finds, as millisecond intervals.
    fn passages(&self, query: &str) -> Result<Vec<(u64, u64)>, String> {
        let report = self.search(query)?;
        Ok(report
            .hits
            .iter()
            .flat_map(|hit| &hit.passages)
            .filter_map(|passage| {
                passage
                    .location
                    .as_ref()
                    .and_then(mneme_notes::ports::Location::media)
            })
            .filter_map(|location| match location {
                mneme_core::MediaLocation::Audio {
                    start_tick,
                    end_tick,
                    ..
                } => Some((start_tick, end_tick)),
                mneme_core::MediaLocation::PageRegion { .. }
                | mneme_core::MediaLocation::InkStrokes { .. } => None,
            })
            .collect())
    }
}

/// `seconds` of a 16-bit mono 440 Hz tone as a WAV file.
fn wav(seconds: u32) -> Result<Vec<u8>, String> {
    let samples = SAMPLE_RATE.checked_mul(seconds).ok_or("too long")?;
    let data_bytes = samples.checked_mul(2).ok_or("too long")?;
    let mut bytes =
        Vec::with_capacity(usize::try_from(data_bytes).map_err(err)?.saturating_add(44));
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&SAMPLE_RATE.saturating_mul(2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for index in 0..samples {
        let phase = f64::from(index) * 440.0 * std::f64::consts::TAU / f64::from(SAMPLE_RATE);
        #[allow(unknown_lints, lossy_cast)] // a bounded synthetic sample
        let sample = (phase.sin() * 8000.0) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(bytes)
}

fn retained_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let original = wav(memo.seconds)?;
    let imported = space.import(memo)?;
    if space.vault.medium_bytes(imported.capture).map_err(err)? != original {
        return Err("the imported original was not retained byte for byte".to_owned());
    }
    let review = space.vault.media_review(imported.document).map_err(err)?;
    let medium = review
        .medium(imported.capture)
        .ok_or("the note does not embed its audio")?;
    let expected_ms = u64::from(memo.seconds).saturating_mul(1000);
    let has_extent = matches!(
        medium.extent,
        Some(mneme_core::MediaExtent::Audio { duration_ticks, channels: 1, .. }) if duration_ticks == expected_ms
    );
    if !has_extent || !medium.selected.is_empty() {
        return Err("the original's decoded extent or its untranscribed state is wrong".to_owned());
    }
    let status = space
        .vault
        .transcription_status(&space.recognizer("words")?, imported.capture)
        .map_err(err)?;
    if status.is_some() {
        return Err("an import queued a transcription".to_owned());
    }
    // Recordings are titled to the minute: a second one is a second note.
    let second = space.import(memo)?;
    let expected_title = format!("{} 2", memo.title);
    if second.title != expected_title || second.document == imported.document {
        return Err(format!(
            "a second memo with the same title became {:?}",
            second.title
        ));
    }
    Ok(())
}

fn later_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    // With no recognizer configured the original is kept and waits.
    let unconfigured =
        mneme_desktop::notes::workers::recognizer::Settings::load(Some(space.temp.path()))?;
    if unconfigured.is_some() {
        return Err("a recognizer was configured without recognizer.json".to_owned());
    }
    let imported = space.import(memo)?;
    if !space.search("alpha")?.hits.is_empty() {
        return Err("an untranscribed memo was found by its words".to_owned());
    }
    let report = space.transcribe("words", imported.capture)?;
    let units = u32::try_from(report.total).map_err(err)?;
    let is_complete = report.state == mneme_consolidation::recognition::JobState::Complete
        && report.published == report.total
        && units == memo.seconds.div_ceil(CHUNK_SECONDS);
    if !is_complete {
        return Err(format!(
            "the later transcription did not complete: {report:?}"
        ));
    }
    let found = space.search("alpha")?;
    let [hit] = found.hits.as_slice() else {
        return Err("the transcript is not searched".to_owned());
    };
    if hit.note.document != imported.document {
        return Err("the transcript was found on another note".to_owned());
    }
    // Speech that states an instruction is text, never an action.
    let spoken = space.import(memo)?;
    let notes_before = space.vault.notes().map_err(err)?.notes.len();
    space.transcribe("command", spoken.capture)?;
    let found = space.search("delete")?;
    let is_text = found
        .hits
        .iter()
        .any(|hit| hit.note.document == spoken.document);
    let notes_after = space.vault.notes().map_err(err)?.notes.len();
    if !is_text || notes_after != notes_before {
        return Err("a spoken instruction was not kept as text, or changed the vault".to_owned());
    }
    Ok(())
}

fn chunked_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let imported = space.import(memo)?;
    // The first call fails; the unit is retried by the next run.
    let first = space.transcribe("flaky", imported.capture)?;
    if first.state != mneme_consolidation::recognition::JobState::Partial {
        return Err(format!(
            "one failed unit should leave the job partial: {first:?}"
        ));
    }
    let retried = space.transcribe("flaky", imported.capture)?;
    if retried.state != mneme_consolidation::recognition::JobState::Complete {
        return Err(format!("the retry did not complete the job: {retried:?}"));
    }
    // "lead" lies in the second unit's margin: only the first unit says it.
    if space.passages("lead")? != vec![(300, 2000)] {
        return Err(format!(
            "a margin word was repeated or misplaced: {:?}",
            space.passages("lead")?
        ));
    }
    let mut bravo = space.passages("bravo")?;
    bravo.sort_unstable();
    if bravo != vec![(300, 2000), (5100, 6000)] {
        return Err(format!("passages lost their original time: {bravo:?}"));
    }
    let interval = mneme_desktop::model::audio::Interval::of_location(
        imported.capture,
        &mneme_core::MediaLocation::Audio {
            start_tick: 5100,
            end_tick: 6000,
            time_base: mneme_core::TimeBase::new(1, 1000).map_err(err)?,
            channel: 0,
        },
    )
    .ok_or("the passage cannot be played")?;
    let is_interval =
        (interval.start_seconds - 5.1).abs() < 1e-9 && (interval.end_seconds - 6.0).abs() < 1e-9;
    if !is_interval {
        return Err(format!("the passage plays {interval:?}"));
    }
    Ok(())
}

fn silence_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let quiet = space.import(memo)?;
    let silence = space.transcribe("silence", quiet.capture)?;
    let has_runs = silence.units.iter().any(|unit| unit.run.is_some());
    if has_runs || !space.search("blank")?.hits.is_empty() {
        return Err("silence produced a transcript".to_owned());
    }
    let failing = space.import(memo)?;
    let failed = space.transcribe("fail", failing.capture)?;
    let review = space.vault.media_review(failing.document).map_err(err)?;
    let has_text = review
        .medium(failing.capture)
        .is_some_and(|medium| !medium.selected.is_empty());
    if failed.state != mneme_consolidation::recognition::JobState::Failed || has_text {
        return Err(format!(
            "a failing recognizer left a transcript: {failed:?}"
        ));
    }
    let malformed = space.vault.import_audio(
        b"RIFF\0\0\0\0WAVEnot audio",
        "Broken",
        &mneme_desktop::model::media::intake::AudioOrigin::File {
            name: "broken.wav".to_owned(),
        },
    );
    if malformed.is_ok() || !space.search("broken")?.hits.is_empty() {
        return Err("a malformed file was admitted".to_owned());
    }
    Ok(())
}

fn correction_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let imported = space.import(memo)?;
    space.transcribe("words", imported.capture)?;
    let review = space.vault.media_review(imported.document).map_err(err)?;
    let first = review
        .medium(imported.capture)
        .and_then(|medium| {
            medium.selected.iter().find(|text| {
                text.segments
                    .first()
                    .is_some_and(|segment| segment.text.starts_with("lead"))
            })
        })
        .ok_or("the first unit's text is not shown")?;
    let segment = first.segments.first().ok_or("the text has no passage")?;
    space
        .vault
        .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
            capture: imported.capture,
            text: first.pin,
            segment: 0,
            span: segment.span,
            replacement: "lead alpha bravo, corrected.".to_owned(),
        })
        .map_err(err)?;
    // Reprocessing with another configuration is a new job and new texts.
    space.transcribe("again", imported.capture)?;
    // A new session reads the same selection from the workspace.
    let restarted = mneme_desktop::notes::Vault::open(
        space.vault.root(),
        "ui-eval",
        space.vault.scope().clone(),
    );
    let index = restarted.index().map_err(err)?;
    let found = |query: &str| {
        mneme_notes::search::run(&index, query, 50)
            .map(|report| report.hits.len())
            .map_err(mneme_notes::search::Refusal::reason)
    };
    if found("corrected")? != 1 {
        return Err("the correction did not survive reprocessing and a new session".to_owned());
    }
    if found("delta")? != 1 {
        return Err("the reprocessed text of the uncorrected part is not searched".to_owned());
    }
    Ok(())
}

fn truthful_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let imported = space.import(memo)?;
    let slow = space.recognizer("slow")?;
    // A run stopped before it began leaves the job queued, with nothing done.
    let before = mneme_recall::inference::InvocationControl::new();
    before.cancel();
    let unstarted = space
        .vault
        .transcribe(&slow, imported.capture, &before)
        .map_err(err)?;
    if unstarted.state != mneme_consolidation::recognition::JobState::Queued
        || unstarted.published != 0
    {
        return Err(format!(
            "a run stopped before it began claims progress: {unstarted:?}"
        ));
    }
    let interrupted = stopped_while_recognizing(&space, &slow, imported.capture)?;
    if interrupted.state != mneme_consolidation::recognition::JobState::Cancelled
        || interrupted.published != 0
    {
        return Err(format!(
            "a stopped run is not reported as stopped: {interrupted:?}"
        ));
    }
    std::fs::write(space.temp.path().join("release"), b"").map_err(err)?;
    let resumed = space.transcribe("slow", imported.capture)?;
    if resumed.state != mneme_consolidation::recognition::JobState::Complete {
        return Err(format!("a stopped job did not continue: {resumed:?}"));
    }
    // A forgotten original is never transcribed.
    let forgotten = space.import(memo)?;
    let mut workspace = space.vault.open_workspace_handle().map_err(err)?;
    super::recognition::retain(
        &mut workspace,
        space.vault.scope(),
        forgotten.capture,
        mneme_retention::OperationKind::Forget,
    )?;
    let after = space.transcribe("again", forgotten.capture);
    if after.as_ref().is_ok_and(|report| report.published > 0)
        || !space.search("charlie")?.hits.is_empty()
    {
        return Err(format!("a forgotten original was transcribed: {after:?}"));
    }
    // Another scope's original is refused.
    let elsewhere = mneme_desktop::notes::Vault::open(
        space.vault.root(),
        "ui-eval",
        mneme_core::ScopeId::new(
            mneme_core::ScopeClass::parse("project").ok_or("no project scope class")?,
            "elsewhere",
        )
        .map_err(err)?,
    );
    let denied = elsewhere.transcription_status(&space.recognizer("words")?, imported.capture);
    if !matches!(denied, Err(mneme_desktop::model::UiError::Denied)) {
        return Err(format!(
            "another scope's original was not denied: {denied:?}"
        ));
    }
    Ok(())
}

/// The report of a run stopped once the stand-in has begun recognizing.
fn stopped_while_recognizing(
    space: &Space,
    slow: &mneme_desktop::notes::workers::recognizer::Settings,
    capture: mneme_core::SourcePin,
) -> Result<mneme_consolidation::recognition::Report, String> {
    let control = mneme_recall::inference::InvocationControl::new();
    let canceller = control.clone();
    let started = space.temp.path().join("started");
    let watcher = std::thread::spawn(move || {
        // Up to a minute for the worker to start recognizing.
        for _ in 0..1200 {
            if started.exists() {
                canceller.cancel();
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    });
    let report = space.vault.transcribe(slow, capture, &control).map_err(err);
    let has_stopped = watcher
        .join()
        .map_err(|_| "the watcher did not finish".to_owned())?;
    if !has_stopped {
        return Err("the stand-in recognizer never started".to_owned());
    }
    report
}
