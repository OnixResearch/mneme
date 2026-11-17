//! Acceptance cases for voice notes: audio imported and retained before any
//! transcription, planned into units that end in pauses, transcribed by the
//! real `mneme audio whisper` worker, and searched, corrected, reprocessed,
//! cancelled and forgotten truthfully.
//!
//! The worker drives stand-ins for whisper.cpp's tools
//! (`mneme eval stand-in`), which hear tone bursts as words named by their
//! pitch, so every case is deterministic while what is heard still comes
//! from the audio each unit is handed: a unit that cut, lost or repeated
//! audio would cut, lose or repeat words. Planning, decoding, speech regions,
//! word placement, passage grouping and publication are the production
//! code.

use serde::Deserialize;

/// Samples per second of the synthetic recordings.
const SAMPLE_RATE: u32 = 16_000;
/// Seconds of audio per recognition unit.
const CHUNK_SECONDS: u32 = 5;
/// Passages with their intervals in milliseconds, in the order spoken.
pub(super) type Passages = Vec<(String, (u64, u64))>;
/// The words of the stand-in's tones, by pitch.
const WORDS: [(f64, &str); 5] = [
    (440.0, "alpha"),
    (550.0, "bravo"),
    (660.0, "charlie"),
    (770.0, "delta"),
    (880.0, "echo."),
];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MemoCase {
    title: String,
    /// Seconds of audio: tone words every 600 ms from 150 ms, 300 ms each.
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

pub(super) fn err(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The running `mneme`, whose stand-ins the tool wrappers start.
#[allow(unknown_lints, ambient_env)] // the suite's stand-in tools are the running program
pub(super) fn running_program() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(err)
}

/// A fresh vault and the stand-in tools beside it.
pub(super) struct Space {
    pub(super) temp: tempfile::TempDir,
    pub(super) vault: mneme_desktop::notes::Vault,
}

impl Space {
    pub(super) fn new() -> Result<Self, String> {
        let (temp, _root, vault) = super::ui::fresh_vault()?;
        let program = running_program()?;
        for (tool, role) in [
            ("whisper-cli", "recognize"),
            ("whisper-vad-speech-segments", "speech-segments"),
        ] {
            let path = temp.path().join(tool);
            let script = format!(
                "#!/bin/sh\nexec '{}' eval stand-in {role} \"$@\"\n",
                program.display()
            );
            std::fs::write(&path, script).map_err(err)?;
            std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .map_err(err)?;
        }
        std::fs::write(temp.path().join("model.bin"), b"stand-in model").map_err(err)?;
        std::fs::write(temp.path().join("silero.bin"), b"stand-in vad").map_err(err)?;
        Ok(Space { temp, vault })
    }

    /// A recognizer whose prompt chooses how the stand-in behaves.
    fn recognizer(
        &self,
        behaviour: &str,
    ) -> Result<mneme_desktop::notes::workers::recognizer::Settings, String> {
        let json = serde_json::json!({
            "whisper-cli": self.temp.path().join("whisper-cli"),
            "model": self.temp.path().join("model.bin"),
            "vad-model": self.temp.path().join("silero.bin"),
            "chunk-seconds": CHUNK_SECONDS,
            "prompt": behaviour,
        });
        mneme_desktop::notes::workers::recognizer::Settings::from_json(&json.to_string())
    }

    pub(super) fn import_wav(
        &self,
        wav: &[u8],
        title: &str,
    ) -> Result<mneme_desktop::model::media::intake::ImportedAudio, String> {
        self.vault
            .import_audio(
                wav,
                title,
                &mneme_desktop::model::media::intake::AudioOrigin::File {
                    name: "memo.wav".to_owned(),
                },
            )
            .map_err(err)
    }

    fn import(
        &self,
        memo: &MemoCase,
    ) -> Result<mneme_desktop::model::media::intake::ImportedAudio, String> {
        self.import_wav(&wav(&spoken(memo.seconds), memo.seconds)?, &memo.title)
    }

    pub(super) fn transcribe(
        &self,
        behaviour: &str,
        capture: mneme_core::SourcePin,
    ) -> Result<mneme_consolidation::recognition::Report, String> {
        self.vault
            .transcribe(
                &self.recognizer(behaviour)?,
                capture,
                &mneme_recall::inference::InvocationControl::new(),
            )
            .map_err(err)
    }

    fn search(&self, query: &str) -> Result<mneme_notes::search::Report, String> {
        let index = self.vault.index().map_err(err)?;
        mneme_notes::search::run(&index, query, 50).map_err(mneme_notes::search::Refusal::reason)
    }

    /// The selected passages of a note's original, in the order they were
    /// spoken, with their intervals in milliseconds.
    fn passages(
        &self,
        imported: &mneme_desktop::model::media::intake::ImportedAudio,
    ) -> Result<Passages, String> {
        passages_in(&self.vault, imported.document, imported.capture)
    }
}

/// The selected passages of `capture` as `document` embeds it in `vault`,
/// in the order they were spoken, with their intervals in milliseconds.
pub(super) fn passages_in(
    vault: &mneme_desktop::notes::Vault,
    document: mneme_core::RecordId,
    capture: mneme_core::SourcePin,
) -> Result<Passages, String> {
    let review = vault.media_review(document).map_err(err)?;
    let medium = review
        .medium(capture)
        .ok_or("the note does not embed its audio")?;
    let mut passages: Passages = medium
        .selected
        .iter()
        .flat_map(|text| &text.segments)
        .filter_map(|segment| match segment.location.as_ref()? {
            mneme_core::MediaLocation::Audio {
                start_tick,
                end_tick,
                ..
            } => Some((segment.text.clone(), (*start_tick, *end_tick))),
            mneme_core::MediaLocation::PageRegion { .. }
            | mneme_core::MediaLocation::InkStrokes { .. } => None,
        })
        .collect();
    passages.sort_by_key(|(_, interval)| *interval);
    Ok(passages)
}

/// The tone words of `seconds` of audio: `(from_ms, to_ms, hertz)`.
pub(super) fn spoken(seconds: u32) -> Vec<(u64, u64, f64)> {
    let end_ms = u64::from(seconds).saturating_mul(1000);
    (0_u64..)
        .map(|index| index.saturating_mul(600).saturating_add(150))
        .take_while(|from_ms| from_ms.saturating_add(300) <= end_ms.saturating_sub(150))
        .zip(WORDS.iter().cycle())
        .map(|(from_ms, (hertz, _))| (from_ms, from_ms.saturating_add(300), *hertz))
        .collect()
}

/// The words the tones of `seconds` of audio say, in order.
fn said(seconds: u32) -> Vec<&'static str> {
    WORDS
        .iter()
        .cycle()
        .take(spoken(seconds).len())
        .map(|(_, word)| *word)
        .collect()
}

/// A 16-bit mono WAV of silence with tone `bursts`, `seconds` long.
pub(super) fn wav(bursts: &[(u64, u64, f64)], seconds: u32) -> Result<Vec<u8>, String> {
    wav_at(SAMPLE_RATE, bursts, seconds)
}

/// [`wav`] at `rate` samples a second.
fn wav_at(rate: u32, bursts: &[(u64, u64, f64)], seconds: u32) -> Result<Vec<u8>, String> {
    let samples = rate.checked_mul(seconds).ok_or("too long")?;
    let data_bytes = samples.checked_mul(2).ok_or("too long")?;
    let mut bytes =
        Vec::with_capacity(usize::try_from(data_bytes).map_err(err)?.saturating_add(44));
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&data_bytes.saturating_add(36).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&rate.to_le_bytes());
    bytes.extend_from_slice(&rate.saturating_mul(2).to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_bytes.to_le_bytes());
    for index in 0..samples {
        let ms = u64::from(index)
            .checked_mul(1000)
            .and_then(|scaled| scaled.checked_div(u64::from(rate)))
            .ok_or("no sample rate")?;
        let hertz = bursts
            .iter()
            .find(|(from_ms, to_ms, _)| (*from_ms..*to_ms).contains(&ms))
            .map(|(_, _, hertz)| *hertz);
        let sample = hertz.map_or(0.0, |hertz| {
            (f64::from(index) * hertz * std::f64::consts::TAU / f64::from(rate)).sin() * 16_000.0
        });
        #[allow(unknown_lints, lossy_cast)] // a bounded synthetic sample
        let pcm = sample as i16;
        bytes.extend_from_slice(&pcm.to_le_bytes());
    }
    Ok(bytes)
}

/// The words of passages, in order.
fn words_of(passages: &[(String, (u64, u64))]) -> Vec<String> {
    passages
        .iter()
        .flat_map(|(text, _)| text.split_whitespace().map(str::to_owned))
        .collect()
}

fn retained_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let original = wav(&spoken(memo.seconds), memo.seconds)?;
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
    if report.state != mneme_consolidation::recognition::JobState::Complete {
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
    let spoken_command = space.import(memo)?;
    let notes_before = space.vault.notes().map_err(err)?.notes.len();
    space.transcribe("command", spoken_command.capture)?;
    let found = space.search("delete")?;
    let is_text = found
        .hits
        .iter()
        .any(|hit| hit.note.document == spoken_command.document);
    let notes_after = space.vault.notes().map_err(err)?.notes.len();
    if !is_text || notes_after != notes_before {
        return Err("a spoken instruction was not kept as text, or changed the vault".to_owned());
    }
    Ok(())
}

fn chunked_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let imported = space.import(memo)?;
    // The first call fails; its unit is retried by the next run.
    let first = space.transcribe("flaky", imported.capture)?;
    if first.state != mneme_consolidation::recognition::JobState::Partial {
        return Err(format!(
            "one failed unit should leave the job partial: {first:?}"
        ));
    }
    let retried = space.transcribe("flaky", imported.capture)?;
    if retried.state != mneme_consolidation::recognition::JobState::Complete || retried.total < 2 {
        return Err(format!(
            "the retry did not complete a chunked job: {retried:?}"
        ));
    }
    // A tone word lies across the 5 s mark: the unit ends in the pause before
    // it, so every word is heard once, whole, in order.
    let passages = space.passages(&imported)?;
    let heard = words_of(&passages);
    if heard != said(memo.seconds) {
        return Err(format!("words were lost, repeated or garbled: {heard:?}"));
    }
    let across = passages
        .iter()
        .find(|(text, _)| text.starts_with("delta"))
        .ok_or("the second unit's first passage is missing")?;
    if across.1 != (4950, 5850) {
        return Err(format!("a passage lost its original time: {across:?}"));
    }
    let interval = mneme_desktop::model::audio::Interval::of_location(
        imported.capture,
        &mneme_core::MediaLocation::Audio {
            start_tick: across.1.0,
            end_tick: across.1.1,
            time_base: mneme_core::TimeBase::new(1, 1000).map_err(err)?,
            channel: 0,
        },
    )
    .ok_or("the passage cannot be played")?;
    let is_interval =
        (interval.start_seconds - 4.95).abs() < 1e-9 && (interval.end_seconds - 5.85).abs() < 1e-9;
    if !is_interval {
        return Err(format!("the passage plays {interval:?}"));
    }
    same_at_another_rate(&space, memo)
}

/// The memo at 22.05 kHz, where 10 ms is not a whole number of samples, is
/// planned, heard and placed exactly as at 16 kHz.
fn same_at_another_rate(space: &Space, memo: &MemoCase) -> Result<(), String> {
    let imported = space.import_wav(
        &wav_at(22_050, &spoken(memo.seconds), memo.seconds)?,
        &format!("{} at 22 kHz", memo.title),
    )?;
    let report = space.transcribe("words", imported.capture)?;
    if report.state != mneme_consolidation::recognition::JobState::Complete {
        return Err(format!(
            "the 22.05 kHz memo was not transcribed: {report:?}"
        ));
    }
    let passages = space.passages(&imported)?;
    let heard = words_of(&passages);
    if heard != said(memo.seconds) {
        return Err(format!(
            "at 22.05 kHz words were lost or repeated: {heard:?}"
        ));
    }
    let is_placed = passages
        .iter()
        .any(|(text, interval)| text.starts_with("delta") && *interval == (4950, 5850));
    if !is_placed {
        return Err(format!("at 22.05 kHz a passage moved: {passages:?}"));
    }
    Ok(())
}

fn silence_case(memo: &MemoCase) -> Result<(), String> {
    let space = Space::new()?;
    let quiet = space.import_wav(&wav(&[], memo.seconds)?, &memo.title)?;
    let silence = space.transcribe("words", quiet.capture)?;
    let has_runs = silence.units.iter().any(|unit| unit.run.is_some());
    if silence.state != mneme_consolidation::recognition::JobState::Complete || has_runs {
        return Err(format!("silence produced a transcript: {silence:?}"));
    }
    let failing = space.import(memo)?;
    let failed = space.transcribe("fail", failing.capture)?;
    let review = space.vault.media_review(failing.document).map_err(err)?;
    let has_text = review
        .medium(failing.capture)
        .is_some_and(|medium| !medium.selected.is_empty());
    let is_explained = failed.units.iter().any(|unit| {
        unit.detail
            .as_deref()
            .is_some_and(|detail| detail.contains("the stand-in recognizer failed"))
    });
    if failed.state != mneme_consolidation::recognition::JobState::Failed
        || has_text
        || !is_explained
    {
        return Err(format!(
            "a failing recognizer left a transcript or no reason: {failed:?}"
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
    let medium = review
        .medium(imported.capture)
        .ok_or("the note does not embed its audio")?;
    let first = medium
        .selected
        .iter()
        .find(|text| {
            text.segments
                .first()
                .is_some_and(|segment| segment.text.starts_with("alpha"))
        })
        .ok_or("the first passage is not shown")?;
    let segment = first.segments.first().ok_or("the text has no passage")?;
    space
        .vault
        .correct_recognized_segment(&mneme_desktop::model::media::SegmentEdit {
            capture: imported.capture,
            text: first.pin,
            segment: 0,
            span: segment.span,
            replacement: "alpha bravo, corrected.".to_owned(),
        })
        .map_err(err)?;
    let before: Vec<mneme_core::SourcePin> = medium.selected.iter().map(|text| text.pin).collect();
    // Reprocessing with another configuration is a new job and new texts.
    let again = space.transcribe("again", imported.capture)?;
    if again.state != mneme_consolidation::recognition::JobState::Complete {
        return Err(format!("reprocessing did not complete: {again:?}"));
    }
    // A new session reads the same selection from the workspace.
    let restarted = mneme_desktop::notes::Vault::open(
        space.vault.root(),
        "ui-eval",
        space.vault.scope().clone(),
    );
    let index = restarted.index().map_err(err)?;
    let found = mneme_notes::search::run(&index, "corrected", 50)
        .map_err(mneme_notes::search::Refusal::reason)?;
    if found.hits.len() != 1 {
        return Err("the correction did not survive reprocessing and a new session".to_owned());
    }
    let review = restarted.media_review(imported.document).map_err(err)?;
    let after: Vec<mneme_core::SourcePin> = review
        .medium(imported.capture)
        .map(|medium| medium.selected.iter().map(|text| text.pin).collect())
        .unwrap_or_default();
    let is_newer = after
        .iter()
        .filter(|pin| pin.source() != first.pin.source())
        .all(|pin| !before.contains(pin));
    if after.len() != before.len() || !is_newer {
        return Err("the parts not corrected do not show the reprocessed text".to_owned());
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
    if after.as_ref().is_ok_and(|report| report.published > 0) {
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
