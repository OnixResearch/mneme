//! Voice notes: importing audio originals, transcribing them with the
//! configured recognizer, and the whisper.cpp worker recognition jobs run.

mod whisper;

/// Most bytes the worker reads from stdin: a header line and the capture.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024 + 64 * 1024;
/// Most bytes of whisper's diagnostics quoted when it fails.
const MAX_QUOTED_DIAGNOSTIC_BYTES: usize = 2048;
/// Name prefix of a unit's scratch directory.
/// The private directory, in the system's temporary directory, that holds
/// the workers' scratch and nothing else.
const SCRATCH_PARENT: &str = "mneme-whisper";
/// How a worker's scratch directory's name begins.
const SCRATCH_PREFIX: &str = "unit-";
/// Age past which a scratch directory belongs to no running worker: longer
/// than any unit may run.
const STALE_SCRATCH: std::time::Duration = std::time::Duration::from_secs(60 * 60);
/// Silero VAD settings, stated so they are part of what was run: speech
/// probability 0.5, speech of at least 250 ms, silences of 100 ms split
/// segments, 30 ms of padding.
const VAD_SETTINGS: [&str; 8] = [
    "--vad-threshold",
    "0.5",
    "--vad-min-speech-duration-ms",
    "250",
    "--vad-min-silence-duration-ms",
    "100",
    "--vad-speech-pad-ms",
    "30",
];

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Import a WAV, FLAC, MP3 or Ogg Vorbis file as an audio original with a
    /// note that embeds it. The original is retained before any
    /// transcription.
    Import {
        root: std::path::PathBuf,
        file: std::path::PathBuf,
        #[arg(long)]
        scope: String,
        #[arg(long, default_value = "cli")]
        actor: String,
        /// The note's title; the file's name by default.
        #[arg(long)]
        title: Option<String>,
    },
    /// Transcribe an audio original with the configured recognizer, resuming
    /// its job and retrying units that ended retryably.
    Transcribe(Transcription),
    /// Report where an audio original's transcription stands without running
    /// it.
    Status(Transcription),
    /// Print an audio original's selected transcript: each passage with its
    /// interval and whether a person corrected it.
    Transcript {
        root: std::path::PathBuf,
        /// The original, as `mneme-audio:SOURCE/REVISION` or `SOURCE/REVISION`.
        capture: String,
        #[arg(long)]
        scope: String,
    },
    /// Answer one unit of an audio capture with whisper.cpp. A recognition
    /// job runs this with the unit's header and the capture on stdin.
    Whisper(whisper::Args),
}

/// An audio original and the recognizer that transcribes it. A transcription
/// runs as the same actor from the CLI and the desktop, so both name the same
/// job.
#[derive(clap::Args)]
pub(crate) struct Transcription {
    root: std::path::PathBuf,
    /// The original, as `mneme-audio:SOURCE/REVISION` or `SOURCE/REVISION`.
    capture: String,
    #[arg(long)]
    scope: String,
    /// A recognizer configuration file; by default `recognizer.json` in
    /// Mneme's configuration directory.
    #[arg(long)]
    recognizer: Option<std::path::PathBuf>,
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Import {
            root,
            file,
            scope,
            actor,
            title,
        } => import(&root, &file, (&scope, &actor), title.as_deref()),
        Command::Transcribe(transcription) => transcribe(&transcription, true),
        Command::Status(transcription) => transcribe(&transcription, false),
        Command::Transcript {
            root,
            capture,
            scope,
        } => transcript(&root, &capture, &scope),
        Command::Whisper(args) => answer_unit(&args),
    }
}

/// Import one audio file and print the original and its note.
fn import(
    root: &std::path::Path,
    file: &std::path::Path,
    (scope, actor): (&str, &str),
    title: Option<&str>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let message = |error: &dyn std::fmt::Display| crate::CliError::Message(error.to_string());
    let length = std::fs::metadata(file)
        .map_err(|error| message(&error))?
        .len();
    let bound = mneme_desktop::model::audio::MAX_AUDIO_FILE_BYTES;
    if length > bound {
        return Err(crate::CliError::Message(format!(
            "{} is larger than the {bound}-byte audio bound",
            file.display()
        )));
    }
    let bytes = std::fs::read(file).map_err(|error| message(&error))?;
    let name = file
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = title.map_or_else(
        || {
            file.file_stem()
                .map_or_else(|| name.clone(), |stem| stem.to_string_lossy().into_owned())
        },
        str::to_owned,
    );
    let vault = mneme_desktop::notes::Vault::open(root, actor, crate::parse_scope_id(scope)?);
    let imported = vault
        .import_audio(
            &bytes,
            &title,
            &mneme_desktop::model::media::intake::AudioOrigin::File { name },
        )
        .map_err(|error| message(&error))?;
    crate::print_json(&serde_json::json!({
        "document": imported.document.to_hex(),
        "title": imported.title,
        "capture": mneme_notes::linking::media::target(
            mneme_notes::linking::media::Medium::Audio,
            imported.capture,
        ),
        "media-type": imported.probe.media_type,
        "duration-ms": imported.probe.duration_ms,
        "channels": imported.probe.channels,
        "sample-rate": imported.probe.sample_rate,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// An audio original named as `mneme-audio:SOURCE/REVISION` or
/// `SOURCE/REVISION`.
fn audio_capture(named: &str) -> Result<mneme_core::SourcePin, crate::CliError> {
    let target = if named.starts_with("mneme-audio:") {
        named.to_owned()
    } else {
        format!("mneme-audio:{named}")
    };
    let reference = mneme_notes::linking::media::parse_target(&target)
        .ok_or_else(|| crate::CliError::Message(format!("{named} names no audio original")))?;
    Ok(mneme_core::SourcePin::new(
        reference.source,
        reference.revision,
    ))
}

/// Print an original's selected passages in the order they were spoken.
fn transcript(
    root: &std::path::Path,
    named: &str,
    scope: &str,
) -> Result<std::process::ExitCode, crate::CliError> {
    let capture = audio_capture(named)?;
    let vault = mneme_desktop::notes::Vault::open(root, "cli", crate::parse_scope_id(scope)?);
    let medium = vault
        .capture_review(capture)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let mut passages: Vec<(f64, serde_json::Value)> = medium
        .selected
        .iter()
        .flat_map(|text| text.segments.iter().map(move |segment| (text, segment)))
        .filter_map(|(text, segment)| {
            let interval = mneme_desktop::model::audio::Interval::of_location(
                capture,
                segment.location.as_ref()?,
            )?;
            Some((
                interval.start_seconds,
                serde_json::json!({
                    "start-seconds": interval.start_seconds,
                    "end-seconds": interval.end_seconds,
                    "text": segment.text,
                    "corrected": text.is_corrected,
                    "model": text.model,
                }),
            ))
        })
        .collect();
    passages.sort_by(|(left, _), (right, _)| left.total_cmp(right));
    let original = match &medium.original {
        mneme_desktop::model::media::Original::Retained => "retained".to_owned(),
        mneme_desktop::model::media::Original::Unavailable(reason) => reason.clone(),
    };
    crate::print_json(&serde_json::json!({
        "original": original,
        "passages": passages.into_iter().map(|(_, passage)| passage).collect::<Vec<_>>(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Transcribe a capture, or only report its job when `is_running` is false.
fn transcribe(
    transcription: &Transcription,
    is_running: bool,
) -> Result<std::process::ExitCode, crate::CliError> {
    let message = |error: &dyn std::fmt::Display| crate::CliError::Message(error.to_string());
    let settings = recognizer_settings(transcription.recognizer.as_deref())?;
    let capture = audio_capture(&transcription.capture)?;
    let vault = mneme_desktop::notes::Vault::open(
        &transcription.root,
        mneme_desktop::notes::workers::recognizer::RECOGNITION_ACTOR,
        crate::parse_scope_id(&transcription.scope)?,
    );
    let report = if is_running {
        let control = crate::modelconfig::interruptible_control()?;
        Some(
            vault
                .transcribe(&settings, capture, &control)
                .map_err(|error| message(&error))?,
        )
    } else {
        vault
            .transcription_status(&settings, capture)
            .map_err(|error| message(&error))?
    };
    crate::print_json(
        &report
            .as_ref()
            .map_or(serde_json::json!({"state": "not-queued"}), report_json),
    )?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// The recognizer from an explicit file or the configuration directory.
fn recognizer_settings(
    file: Option<&std::path::Path>,
) -> Result<mneme_desktop::notes::workers::recognizer::Settings, crate::CliError> {
    if let Some(file) = file {
        let json = std::fs::read_to_string(file).map_err(|error| {
            crate::CliError::Message(format!("cannot read {}: {error}", file.display()))
        })?;
        return mneme_desktop::notes::workers::recognizer::Settings::from_json(&json)
            .map_err(crate::CliError::Message);
    }
    let directory = mneme_desktop::notes::prefs::Store::directory();
    mneme_desktop::notes::workers::recognizer::Settings::load(directory.as_deref())
        .map_err(crate::CliError::Message)?
        .ok_or_else(|| {
            crate::CliError::Message(
                "no recognizer is configured: write recognizer.json in Mneme's configuration directory or pass --recognizer".to_owned(),
            )
        })
}

/// A job's report as JSON.
fn report_json(report: &mneme_consolidation::recognition::Report) -> serde_json::Value {
    let units: Vec<serde_json::Value> = report
        .units
        .iter()
        .map(|unit| {
            let interval = match unit.selector {
                mneme_consolidation::recognition::UnitSelector::Audio {
                    start_tick,
                    end_tick,
                } => serde_json::json!([start_tick, end_tick]),
                mneme_consolidation::recognition::UnitSelector::Whole
                | mneme_consolidation::recognition::UnitSelector::Page { .. } => {
                    serde_json::Value::Null
                }
            };
            serde_json::json!({
                "ticks": interval,
                "state": format!("{:?}", unit.state).to_lowercase(),
                "attempts": unit.attempts,
                "run": unit.run.map(|run| run.to_hex()),
                "detail": unit.detail,
            })
        })
        .collect();
    serde_json::json!({
        "state": format!("{:?}", report.state).to_lowercase(),
        "published": report.published,
        "total": report.total,
        "elapsed-ms": report.charged.elapsed_ms,
        "units": units,
    })
}

/// Read one unit from stdin, transcribe it and print the answer on stdout.
fn answer_unit(args: &whisper::Args) -> Result<std::process::ExitCode, crate::CliError> {
    let mut input = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(std::io::stdin().lock(), MAX_INPUT_BYTES),
        &mut input,
    )
    .map_err(|error| crate::CliError::Message(format!("cannot read the unit: {error}")))?;
    let (header, media_start) = whisper::read_input(&input).map_err(crate::CliError::Message)?;
    let answer = match unit_of(&header) {
        Some(unit) => transcribe_unit(
            args,
            whisper::Capture::new(std::sync::Arc::new(input), media_start),
            unit,
        )?,
        None => whisper::unsupported(),
    };
    let rendered = serde_json::to_string(&answer)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    crate::write_stdout(&format!("{rendered}\n"))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// One audio unit: its tick interval, its time base and its interval in
/// milliseconds.
struct Unit {
    ticks: (u64, u64),
    time_base: (u64, u64),
    ms: (u64, u64),
}

/// The audio unit a header names; any other unit is not this worker's.
fn unit_of(header: &whisper::Header) -> Option<Unit> {
    let whisper::Selector::Audio {
        start_tick,
        end_tick,
    } = header.selector
    else {
        return None;
    };
    let time_base = header.time_base?;
    let ms = (
        whisper::tick_ms(start_tick, time_base)?,
        whisper::tick_ms(end_tick, time_base)?,
    );
    Some(Unit {
        ticks: (start_tick, end_tick),
        time_base,
        ms,
    })
}

/// Transcribe one unit: an original that cannot be decoded is unsupported,
/// and a unit without speech never reaches the recognizer.
fn transcribe_unit(
    args: &whisper::Args,
    capture: whisper::Capture,
    unit: Unit,
) -> Result<whisper::Answer, crate::CliError> {
    let Ok(mono) = whisper::mono_unit(capture, unit.ms) else {
        return Ok(whisper::unsupported());
    };
    let Some(unit_ms) = mono.duration_ms() else {
        return Ok(whisper::unsupported());
    };
    let scratch = scratch_directory()?;
    let unit_wav = scratch.path().join("unit.wav");
    write_wav(&unit_wav, &mono, (0, unit_ms))?;
    let report = run_vad(args, &unit_wav)?;
    let regions = whisper::speech_regions(&report, unit_ms);
    if regions.is_empty() {
        return Ok(whisper::silent());
    }
    let files = regions
        .iter()
        .enumerate()
        .map(|(index, region)| {
            let path = scratch.path().join(format!("region-{index}.wav"));
            write_wav(&path, &mono, (region.from_ms, region.to_ms)).map(|()| path)
        })
        .collect::<Result<Vec<_>, _>>()?;
    run_whisper(args, &files)?;
    let heard = files
        .iter()
        .zip(&regions)
        .map(|(path, region)| {
            let json = std::fs::read(path.with_extension("wav.json")).map_err(|error| {
                crate::CliError::Message(format!("whisper-cli wrote no output: {error}"))
            })?;
            let words = whisper::heard(&json).map_err(crate::CliError::Message)?;
            Ok((*region, words))
        })
        .collect::<Result<Vec<_>, crate::CliError>>()?;
    Ok(whisper::located(
        &heard,
        whisper::Window {
            ticks: unit.ticks,
            time_base: unit.time_base,
            start_ms: unit.ms.0,
        },
    ))
}

fn write_wav(
    path: &std::path::Path,
    mono: &whisper::Mono,
    range_ms: (u64, u64),
) -> Result<(), crate::CliError> {
    let wav = mono.wav(range_ms).map_err(crate::CliError::Message)?;
    std::fs::write(path, wav).map_err(|error| {
        crate::CliError::Message(format!("cannot write {}: {error}", path.display()))
    })
}

/// Find the unit's speech with whisper.cpp's Silero VAD.
fn run_vad(args: &whisper::Args, unit_wav: &std::path::Path) -> Result<String, crate::CliError> {
    let output = std::process::Command::new(&args.whisper_vad)
        .arg("--file")
        .arg(unit_wav)
        .arg("--vad-model")
        .arg(&args.vad_model)
        .arg("--threads")
        .arg(args.threads.to_string())
        .args(VAD_SETTINGS)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| {
            crate::CliError::Message(format!("cannot start whisper-vad-speech-segments: {error}"))
        })?;
    if !output.status.success() {
        return Err(crate::CliError::Message(format!(
            "whisper-vad-speech-segments failed ({}): {}",
            output.status,
            diagnostic_tail(&output.stderr)
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Run `whisper-cli` once over every region's WAV file; it writes each
/// one's words beside it as `<file>.json`.
fn run_whisper(args: &whisper::Args, files: &[std::path::PathBuf]) -> Result<(), crate::CliError> {
    let mut command = std::process::Command::new(&args.whisper_cli);
    command
        .arg("--model")
        .arg(&args.model)
        .arg("--output-json")
        .arg("--no-prints")
        .arg("--max-len")
        .arg("1")
        .arg("--split-on-word")
        .arg("--language")
        .arg(&args.language)
        .arg("--threads")
        .arg(args.threads.to_string());
    for file in files {
        command.arg("--file").arg(file);
    }
    if let Some(prompt) = &args.prompt {
        command.arg("--prompt").arg(prompt);
    }
    let output = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .output()
        .map_err(|error| crate::CliError::Message(format!("cannot start whisper-cli: {error}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(crate::CliError::Message(format!(
            "whisper-cli failed ({}): {}",
            output.status,
            diagnostic_tail(&output.stderr)
        )))
    }
}

/// The end of a tool's diagnostics, quoted in an error.
fn diagnostic_tail(stderr: &[u8]) -> String {
    let diagnostics = String::from_utf8_lossy(stderr);
    let tail_start = diagnostics
        .len()
        .saturating_sub(MAX_QUOTED_DIAGNOSTIC_BYTES);
    let tail_start = (tail_start..diagnostics.len())
        .find(|index| diagnostics.is_char_boundary(*index))
        .unwrap_or(diagnostics.len());
    diagnostics
        .get(tail_start..)
        .unwrap_or_default()
        .trim()
        .to_owned()
}

/// A private directory for the unit's audio and whisper's output, removed
/// when dropped. Directories that workers killed mid-unit left behind are
/// removed once they are older than any unit may run; only the workers'
/// own parent directory is ever swept.
fn scratch_directory() -> Result<tempfile::TempDir, crate::CliError> {
    let parent = scratch_parent()?;
    sweep_scratch(&parent);
    tempfile::Builder::new()
        .prefix(SCRATCH_PREFIX)
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
        .tempdir_in(&parent)
        .map_err(|error| {
            crate::CliError::Message(format!("cannot create a scratch directory: {error}"))
        })
}

/// The workers' scratch parent, created private when absent. An existing one
/// that is not a directory only its owner can enter is refused: another user
/// could otherwise read the audio.
fn scratch_parent() -> Result<std::path::PathBuf, crate::CliError> {
    let parent = temporary_directory().join(SCRATCH_PARENT);
    let created = std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
        .create(&parent);
    if let Err(error) = created
        && error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(crate::CliError::Message(format!(
            "cannot create {}: {error}",
            parent.display()
        )));
    }
    let metadata = std::fs::symlink_metadata(&parent).map_err(|error| {
        crate::CliError::Message(format!("cannot inspect {}: {error}", parent.display()))
    })?;
    let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions());
    if !metadata.file_type().is_dir() || mode & 0o077 != 0 {
        return Err(crate::CliError::Message(format!(
            "{} is not a private directory",
            parent.display()
        )));
    }
    Ok(parent)
}

#[allow(unknown_lints, ambient_env)] // the worker's scratch space is the system's temporary directory
fn temporary_directory() -> std::path::PathBuf {
    std::env::temp_dir()
}

#[allow(unknown_lints, ambient_clock)] // a scratch directory's age decides whether it is abandoned
fn sweep_scratch(parent: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let is_scratch = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(SCRATCH_PREFIX));
        let is_stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age > STALE_SCRATCH);
        if is_scratch
            && is_stale
            && let Err(error) = std::fs::remove_dir_all(entry.path())
        {
            eprintln!("could not remove {}: {error}", entry.path().display());
        }
    }
}
