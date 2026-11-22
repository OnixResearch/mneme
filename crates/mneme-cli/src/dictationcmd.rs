//! CLI dictation shares the native session, draft and original-publication
//! contracts. Recognition output is content, never an action dispatcher.

mod qualify;

use std::io::Read;

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Dictate from the default microphone into a recoverable draft. Ctrl-C
    /// stops input; use the native Save action to commit the draft normally.
    Listen(ListenArgs),
    /// Inspect this note's durable sessions without reconnecting a microphone.
    Status {
        root: std::path::PathBuf,
        document: String,
        #[arg(long)]
        scope: String,
    },
    /// Recover durable, unacknowledged finals against their exact original
    /// draft, and retry original/recognition publication without reinference.
    Recover {
        root: std::path::PathBuf,
        document: String,
        session: String,
        #[arg(long)]
        scope: String,
    },
    /// Feed a pinned WAV at real-time speed to the actual incremental backend.
    /// Truth is read only after inference; every attempt writes a report.
    Qualify(qualify::Args),
    /// Internal durable-job worker: publish frozen endpoint finals, not a
    /// second recognition pass over a file.
    PublishWorker {
        #[arg(long)]
        journal: std::path::PathBuf,
        #[arg(long)]
        sha256: String,
    },
}

fn cli(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Listen(args) => listen(&args),
        Command::Status {
            root,
            document,
            scope,
        } => {
            let vault = vault(&root, &scope)?;
            let found =
                mneme_desktop::model::dictation::files::discover(&vault, record(&document)?)
                    .map_err(cli)?;
            crate::print_json(
                &serde_json::json!({"sessions":found.into_iter().map(|s| s.journal).collect::<Vec<_>>() }),
            )?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        Command::Recover {
            root,
            document,
            session,
            scope,
        } => recover(&root, &document, &session, &scope),
        Command::Qualify(args) => qualify::run(&args),
        Command::PublishWorker { journal, sha256 } => publish_worker(&journal, &sha256),
    }
}

fn record(id: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    mneme_core::RecordId::from_hex(id).map_err(cli)
}

fn vault(
    root: &std::path::Path,
    scope: &str,
) -> Result<mneme_desktop::notes::Vault, crate::CliError> {
    Ok(mneme_desktop::notes::Vault::open(
        root,
        "mneme-live-dictation",
        crate::parse_scope_id(scope)?,
    ))
}

fn settings(
    path: &std::path::Path,
) -> Result<mneme_desktop::model::dictation::streaming::Settings, String> {
    let bytes = mneme_desktop::model::dictation::files::bounded_file(path, 64 * 1024)?;
    mneme_desktop::model::dictation::streaming::Settings::from_json(
        std::str::from_utf8(&bytes).map_err(|e| e.to_string())?,
    )
}

#[derive(clap::Args)]
pub(crate) struct ListenArgs {
    root: std::path::PathBuf,
    document: String,
    #[arg(long)]
    scope: String,
    /// Exact UTF-8 byte boundary in the original draft, never a guessed match.
    #[arg(long)]
    offset: usize,
    #[arg(long)]
    config: std::path::PathBuf,
    #[arg(long, default_value_t = 300)]
    seconds: u32,
    #[arg(long)]
    non_retained: bool,
}

/// Journal, audio store and target draft of one live dictation session.
#[cfg(not(target_os = "android"))]
struct Live {
    store: mneme_desktop::model::dictation::files::Store,
    journal: mneme_desktop::model::dictation::Journal,
    controller: mneme_desktop::model::WorkspaceController,
    is_non_retained: bool,
}

#[cfg(not(target_os = "android"))]
impl Live {
    /// Record how the capture window ended before its audio is closed.
    fn fence(&mut self, is_complete: bool, result: &Result<(), String>) {
        self.journal.fence(
            if is_complete {
                mneme_desktop::model::dictation::Lifecycle::Complete
            } else {
                mneme_desktop::model::dictation::Lifecycle::Interrupted
            },
            result
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "stopped; provisional text discarded".to_owned()),
        );
    }
}

/// One live desktop dictation session: the open capture, its journal and runner.
#[cfg(not(target_os = "android"))]
struct Session {
    live: Live,
    runner: mneme_desktop::model::dictation::streaming::Runner,
    recording: mneme_desktop::model::audio::Recording,
    control: mneme_recall::inference::InvocationControl,
    source: String,
    offset: usize,
}

#[cfg(not(target_os = "android"))]
fn begin(
    vault: &mneme_desktop::notes::Vault,
    controller: mneme_desktop::model::WorkspaceController,
    args: &ListenArgs,
    settings: &mneme_desktop::model::dictation::streaming::Settings,
    source: String,
) -> Result<Session, crate::CliError> {
    let (connection, identity) =
        mneme_desktop::model::dictation::streaming::Connection::connect(settings).map_err(cli)?;
    let control = crate::modelconfig::interruptible_control()?;
    let is_non_retained = args.non_retained;
    let (mut store, mut journal) = mneme_desktop::model::dictation::files::Store::create(
        vault,
        &controller,
        if is_non_retained {
            mneme_desktop::model::dictation::Retention::NonRetained
        } else {
            mneme_desktop::model::dictation::Retention::Retained
        },
        String::new(),
    )
    .map_err(cli)?;
    journal.backend_identity = Some(identity);
    let (recording, audio) = store.start_recording(&mut journal).map_err(cli)?;
    let (channels, rate) = recording.format();
    journal.channels = channels;
    journal.sample_rate = rate;
    let runner = match mneme_desktop::model::dictation::streaming::Runner::start(
        connection, audio, channels, rate,
    ) {
        Ok(runner) => runner,
        Err(error) => {
            let _stopped = recording.stop();
            journal.fence(
                mneme_desktop::model::dictation::Lifecycle::Failed,
                error.clone(),
            );
            if is_non_retained {
                store.discard_audio().map_err(cli)?;
            }
            store.save(&journal).map_err(cli)?;
            return Err(cli(error));
        }
    };
    Ok(Session {
        live: Live {
            store,
            journal,
            controller,
            is_non_retained,
        },
        runner,
        recording,
        control,
        source,
        offset: args.offset,
    })
}

#[cfg(not(target_os = "android"))]
#[allow(unknown_lints, ambient_clock)] // the session measures its own capture window
fn capture(session: &mut Session, seconds: u32, started: std::time::Instant) -> Result<(), String> {
    let mut anchored = std::mem::take(&mut session.source);
    let prefix = session.live.journal.source_prefix()?;
    let marker = mneme_desktop::model::dictation::place_anchor(
        &anchored,
        session.offset,
        &session.live.journal.session_id,
    )?;
    anchored.insert_str(
        marker.start,
        &format!("{prefix}{}", session.live.journal.anchor_line()),
    );
    session.live.journal.expected_source_digest =
        mneme_desktop::model::dictation::source_digest(&anchored);
    session.live.journal.lifecycle = mneme_desktop::model::dictation::Lifecycle::Listening;
    let cancelled = session.control.shared_flag();
    let Session { live, runner, .. } = session;
    let Live {
        store,
        journal,
        controller,
        ..
    } = live;
    let run = || -> Result<(), String> {
        store.save(journal)?;
        controller.set_draft(anchored).map_err(|e| e.to_string())?;
        while started.elapsed() < std::time::Duration::from_secs(u64::from(seconds))
            && !cancelled.load(std::sync::atomic::Ordering::Relaxed)
        {
            store.check()?;
            match runner
                .events
                .recv_timeout(std::time::Duration::from_millis(50))
            {
                Ok(hypothesis) => {
                    listen_ok(controller, store, journal, hypothesis)?;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(runner
                        .wait()
                        .and_then(Result::err)
                        .unwrap_or_else(|| "streaming backend disconnected".to_owned()));
                }
            }
            if let Some(outcome) = runner.finished() {
                outcome?;
                break;
            }
        }
        Ok(())
    };
    run()
}

#[cfg(not(target_os = "android"))]
fn finish(
    mut session: Session,
    started: std::time::Instant,
    result: Result<(), String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    // Always close capture and clean non-retained bytes, even if a barrier or
    // journal write failed. A lost response leaves a discoverable journal.
    let recorded = session.recording.stop().map_err(cli)?;
    session.live.journal.captured_frames = session
        .live
        .journal
        .captured_frames
        .max(recorded.frames().map_err(cli)?);
    session.live.journal.elapsed_ms = mneme_desktop::model::elapsed_ms(started);
    if session.live.is_non_retained {
        session.live.store.discard_audio().map_err(cli)?;
    }
    if recorded.lost_samples != 0 || recorded.is_unresponsive {
        session.live.journal.audio_has_gaps = true;
        session.live.journal.original_unavailable_reason = Some(
            "audio lost samples or did not close; original time cannot be established".to_owned(),
        );
        session.live.journal.fence(
            mneme_desktop::model::dictation::Lifecycle::Interrupted,
            "audio lost samples or did not close",
        );
        session
            .live
            .store
            .save(&session.live.journal)
            .map_err(cli)?;
        return Err(cli(
            "audio lost samples or did not close; no original-time mapping is published",
        ));
    }
    session
        .live
        .store
        .save(&session.live.journal)
        .map_err(cli)?;
    let worker = std::env::current_exe().map_err(cli)?;
    let published = mneme_desktop::model::dictation::publication::finish(
        &mut session.live.store,
        &mut session.live.journal,
        mneme_desktop::model::dictation::publication::Ending::Stopped,
        &worker,
    );
    crate::print_json(&serde_json::json!({"event":"stopped", "draft-only":true,
        "journal":session.live.journal, "publication-error":published.as_ref().err()}))?;
    result.map_err(cli)?;
    published.map_err(cli)?;
    Ok(std::process::ExitCode::SUCCESS)
}

#[cfg(not(target_os = "android"))]
#[allow(unknown_lints, ambient_clock)] // a CLI dictation session times its own capture window
fn listen(args: &ListenArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let settings = settings(&args.config).map_err(cli)?;
    if args.seconds == 0 || args.seconds > settings.max_session_seconds {
        return Err(cli("--seconds exceeds the configured session bound"));
    }
    let vault = vault(&args.root, &args.scope)?;
    let controller = vault.open_note(record(&args.document)?).map_err(cli)?;
    let source = controller.draft_source().to_owned();
    if args.offset > source.len() || !source.is_char_boundary(args.offset) {
        return Err(cli("--offset is not a UTF-8 boundary in this draft"));
    }
    let mut session = begin(&vault, controller, args, &settings, source)?;
    let started = std::time::Instant::now();
    let result = capture(&mut session, args.seconds, started);
    session.runner.cancel();
    session.live.fence(result.is_ok(), &result);
    finish(session, started, result)
}

#[cfg(not(target_os = "android"))]
fn listen_ok(
    controller: &mut mneme_desktop::model::WorkspaceController,
    store: &mut mneme_desktop::model::dictation::files::Store,
    journal: &mut mneme_desktop::model::dictation::Journal,
    hypothesis: mneme_desktop::model::dictation::streaming::Hypothesis,
) -> Result<(), String> {
    crate::print_json(
        &serde_json::json!({"event":"hypothesis", "session":journal.session_id,
        "hypothesis":hypothesis}),
    )
    .map_err(|e| e.to_string())?;
    apply(store, journal, controller, hypothesis)?;
    Ok(())
}

#[cfg(target_os = "android")]
fn listen(_args: &ListenArgs) -> Result<std::process::ExitCode, crate::CliError> {
    Err(cli(
        "use the foreground Android capture surface; desktop live dictation is unavailable on this target",
    ))
}

fn apply(
    store: &mut mneme_desktop::model::dictation::files::Store,
    journal: &mut mneme_desktop::model::dictation::Journal,
    controller: &mut mneme_desktop::model::WorkspaceController,
    hypothesis: mneme_desktop::model::dictation::streaming::Hypothesis,
) -> Result<(), String> {
    journal.captured_frames = journal.captured_frames.max(hypothesis.end_frame);
    journal.elapsed_ms = hypothesis.elapsed_ms;
    if !hypothesis.is_final {
        journal.revise(
            hypothesis.sequence,
            hypothesis.text,
            hypothesis.start_frame,
            hypothesis.end_frame,
            hypothesis.elapsed_ms,
        )?;
        return Ok(());
    }
    let latency = hypothesis
        .elapsed_ms
        .saturating_sub(mneme_desktop::model::dictation::frame_ms(
            hypothesis.start_frame,
            journal.sample_rate,
        )?);
    if journal.finalize(
        hypothesis.sequence,
        hypothesis.text,
        hypothesis.start_frame,
        hypothesis.end_frame,
        latency,
    )? {
        store.save(journal)?;
        deliver(store, journal, controller, hypothesis.sequence)?;
    }
    Ok(())
}

fn deliver(
    store: &mut mneme_desktop::model::dictation::files::Store,
    journal: &mut mneme_desktop::model::dictation::Journal,
    controller: &mut mneme_desktop::model::WorkspaceController,
    sequence: u64,
) -> Result<(), String> {
    store.check()?;
    if controller.state().document.to_hex() != journal.target_document {
        return Err("dictation target changed".to_owned());
    }
    let mut source = controller.draft_source().to_owned();
    let edit = if journal.accepts_output() {
        mneme_desktop::model::dictation::delivery(
            journal,
            &source,
            sequence,
            controller.state().generation,
        )?
    } else {
        mneme_desktop::model::dictation::recovery_delivery(
            journal,
            &source,
            sequence,
            controller.state().generation,
        )?
    };
    if let Some(edit) = edit {
        source.replace_range(edit.start..edit.end, &edit.replacement);
        controller
            .set_draft(source.as_str())
            .map_err(|e| e.to_string())?;
    }
    journal.expected_source_digest = mneme_desktop::model::dictation::source_digest(&source);
    journal.delivered.insert(sequence);
    store.save(journal)
}

fn recover(
    root: &std::path::Path,
    document: &str,
    session: &str,
    scope: &str,
) -> Result<std::process::ExitCode, crate::CliError> {
    let vault = vault(root, scope)?;
    let document = record(document)?;
    let mut controller = vault.open_note(document).map_err(cli)?;
    let (mut store, mut journal) =
        mneme_desktop::model::dictation::files::Store::reopen(&vault, document, session)
            .map_err(cli)?;
    if journal.may_recover_finals() {
        let pending: Vec<_> = journal
            .finalized
            .iter()
            .filter(|u| !journal.delivered.contains(&u.sequence))
            .map(|u| u.sequence)
            .collect();
        for sequence in pending {
            deliver(&mut store, &mut journal, &mut controller, sequence).map_err(cli)?;
        }
        journal.fence(
            mneme_desktop::model::dictation::Lifecycle::Interrupted,
            "durable finals recovered; start a new streaming session explicitly",
        );
    }
    store.save(&journal).map_err(cli)?;
    let worker = std::env::current_exe().map_err(cli)?;
    let is_cancelled = journal.lifecycle == mneme_desktop::model::dictation::Lifecycle::Cancelled;
    mneme_desktop::model::dictation::publication::finish(
        &mut store,
        &mut journal,
        if is_cancelled {
            mneme_desktop::model::dictation::publication::Ending::Cancelled
        } else {
            mneme_desktop::model::dictation::publication::Ending::Stopped
        },
        &worker,
    )
    .map_err(cli)?;
    crate::print_json(&serde_json::to_value(&journal).map_err(cli)?)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn publish_worker(
    path: &std::path::Path,
    expected: &str,
) -> Result<std::process::ExitCode, crate::CliError> {
    let bytes = mneme_desktop::model::dictation::files::bounded_file(
        path,
        mneme_desktop::model::dictation::MAX_JOURNAL_BYTES as u64,
    )
    .map_err(cli)?;
    if mneme_desktop::model::dictation::streaming::sha256_bytes(&bytes) != expected {
        return Err(cli("frozen dictation journal digest differs"));
    }
    let journal: mneme_desktop::model::dictation::Journal =
        serde_json::from_slice(&bytes).map_err(cli)?;
    journal.validate().map_err(cli)?;
    let stdin = std::io::stdin();
    let mut input = Vec::new();
    stdin
        .lock()
        .take(mneme_desktop::model::audio::MAX_AUDIO_BYTES as u64 + 65_537)
        .read_to_end(&mut input)
        .map_err(cli)?;
    let line = input
        .iter()
        .take(65_536)
        .position(|b| *b == b'\n')
        .ok_or_else(|| cli("recognition header missing"))?;
    let header: serde_json::Value = serde_json::from_slice(&input[..line]).map_err(cli)?;
    let media = &input[line + 1..];
    if header["protocol"] != "mneme.recognition/1"
        || header["media-bytes"].as_u64() != Some(media.len() as u64)
        || header["selector"]["kind"] != "audio"
        || header["selector"]["start-tick"].as_u64() != Some(0)
        || header["selector"]["end-tick"].as_u64() != Some(journal.captured_frames)
        || header["time-base"] != serde_json::json!([1, journal.sample_rate])
    {
        return Err(cli(
            "recognition job does not name the frozen dictation original",
        ));
    }
    if journal.audio_digest.as_deref()
        != Some(
            mneme_core::ContentDigest::of_source_bytes(media)
                .to_hex()
                .as_str(),
        )
    {
        return Err(cli("recognition input is not the retained dictation audio"));
    }
    crate::print_json(
        &mneme_desktop::model::dictation::publication::answer(&journal).map_err(cli)?,
    )?;
    Ok(std::process::ExitCode::SUCCESS)
}
