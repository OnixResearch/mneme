//! Voice notes: importing audio originals, transcribing them with the
//! configured recognizer, and the whisper.cpp worker recognition jobs run.

mod whisper;

/// Most bytes the worker reads from stdin: a header line and the capture.
const MAX_INPUT_BYTES: u64 = 256 * 1024 * 1024 + 64 * 1024;
/// Most bytes of whisper's diagnostics quoted when it fails.
const MAX_QUOTED_DIAGNOSTIC_BYTES: usize = 2048;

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
    /// Answer one unit of an audio capture with whisper.cpp. A recognition
    /// job runs this with the unit's header and the capture on stdin.
    Whisper(whisper::Args),
}

/// An audio original and the recognizer that transcribes it.
#[derive(clap::Args)]
pub(crate) struct Transcription {
    root: std::path::PathBuf,
    /// The original, as `mneme-audio:SOURCE/REVISION` or `SOURCE/REVISION`.
    capture: String,
    #[arg(long)]
    scope: String,
    #[arg(long, default_value = "cli")]
    actor: String,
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

/// Transcribe a capture, or only report its job when `is_running` is false.
fn transcribe(
    transcription: &Transcription,
    is_running: bool,
) -> Result<std::process::ExitCode, crate::CliError> {
    let message = |error: &dyn std::fmt::Display| crate::CliError::Message(error.to_string());
    let settings = recognizer_settings(transcription.recognizer.as_deref())?;
    let target = if transcription.capture.starts_with("mneme-audio:") {
        transcription.capture.clone()
    } else {
        format!("mneme-audio:{}", transcription.capture)
    };
    let reference = mneme_notes::linking::media::parse_target(&target).ok_or_else(|| {
        crate::CliError::Message(format!("{} names no audio original", transcription.capture))
    })?;
    let capture = mneme_core::SourcePin::new(reference.source, reference.revision);
    let vault = mneme_desktop::notes::Vault::open(
        &transcription.root,
        transcription.actor.as_str(),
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
    let (header, media) = whisper::read_input(&input).map_err(crate::CliError::Message)?;
    let answer = match unit_of(&header) {
        Some(unit) => transcribe_unit(args, header.unit, media, unit)?,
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

/// Transcribe one unit: an original that cannot be decoded is unsupported.
fn transcribe_unit(
    args: &whisper::Args,
    unit_index: u64,
    media: &[u8],
    unit: Unit,
) -> Result<whisper::Answer, crate::CliError> {
    let Some(slice) = whisper::slice_ms(unit.ms, args.margin_ms) else {
        return Ok(whisper::unsupported());
    };
    let Ok(wav) = whisper::wav_slice(media, slice) else {
        return Ok(whisper::unsupported());
    };
    let scratch = Scratch::create(unit_index)?;
    let json = run_whisper(args, &wav, &scratch)?;
    let heard = whisper::heard(&json).map_err(crate::CliError::Message)?;
    Ok(whisper::located(
        &heard,
        whisper::Window {
            ticks: unit.ticks,
            time_base: unit.time_base,
            slice_start_ms: slice.0,
        },
    ))
}

/// Run `whisper-cli` on the WAV bytes and read its JSON output.
fn run_whisper(
    args: &whisper::Args,
    wav: &[u8],
    scratch: &Scratch,
) -> Result<Vec<u8>, crate::CliError> {
    let output_base = scratch.path.join("segments");
    let mut command = std::process::Command::new(&args.whisper_cli);
    command
        .arg("--model")
        .arg(&args.model)
        .arg("--file")
        .arg("-")
        .arg("--output-json")
        .arg("--output-file")
        .arg(&output_base)
        .arg("--no-prints")
        .arg("--max-len")
        .arg("1")
        .arg("--split-on-word")
        .arg("--language")
        .arg(&args.language)
        .arg("--threads")
        .arg(args.threads.to_string());
    if let Some(vad_model) = &args.vad_model {
        command.arg("--vad").arg("--vad-model").arg(vad_model);
    }
    if let Some(prompt) = &args.prompt {
        command.arg("--prompt").arg(prompt);
    }
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| crate::CliError::Message(format!("cannot start whisper-cli: {error}")))?;
    // The audio is written while whisper's diagnostics are read, so neither
    // pipe can fill and stall the other.
    let stdin = child.stdin.take();
    let audio = wav.to_vec();
    let feeder = std::thread::spawn(move || {
        stdin.is_some_and(|mut stdin| std::io::Write::write_all(&mut stdin, &audio).is_ok())
    });
    let output = child.wait_with_output().map_err(|error| {
        crate::CliError::Message(format!("whisper-cli did not finish: {error}"))
    })?;
    let is_fed = feeder.join().unwrap_or(false);
    if !output.status.success() || !is_fed {
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        let tail_start = diagnostics
            .len()
            .saturating_sub(MAX_QUOTED_DIAGNOSTIC_BYTES);
        let tail = diagnostics.get(tail_start..).unwrap_or_default().trim();
        return Err(crate::CliError::Message(format!(
            "whisper-cli failed ({}): {tail}",
            output.status
        )));
    }
    std::fs::read(output_base.with_extension("json"))
        .map_err(|error| crate::CliError::Message(format!("whisper-cli wrote no output: {error}")))
}

/// A private directory for whisper's output, removed when dropped.
struct Scratch {
    path: std::path::PathBuf,
}

impl Scratch {
    #[allow(unknown_lints, ambient_env)] // whisper writes its output beside the system's temporary files
    fn create(unit_index: u64) -> Result<Self, crate::CliError> {
        let path =
            std::env::temp_dir().join(format!("mneme-whisper-{}-{unit_index}", std::process::id()));
        std::fs::create_dir(&path).map_err(|error| {
            crate::CliError::Message(format!("cannot create {}: {error}", path.display()))
        })?;
        Ok(Self { path })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.path) {
            eprintln!("could not remove {}: {error}", self.path.display());
        }
    }
}
