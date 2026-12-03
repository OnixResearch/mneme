#[derive(clap::Args)]
pub(crate) struct VaultArgs {
    root: std::path::PathBuf,
    #[arg(long)]
    scope: String,
    #[arg(long, default_value = "cli")]
    actor: String,
}

#[derive(clap::Args)]
pub(crate) struct DrawingArgs {
    #[command(flatten)]
    vault: VaultArgs,
    /// Exact immutable original: mneme-ink:SOURCE/REVISION.
    capture: String,
}

#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Create an empty editable ink note, without starting recognition.
    New {
        #[command(flatten)]
        vault: VaultArgs,
        #[arg(long)]
        title: String,
    },
    /// Import versioned editable stroke JSON, not an image.
    Import {
        #[command(flatten)]
        vault: VaultArgs,
        file: std::path::PathBuf,
        #[arg(long)]
        title: String,
    },
    /// Export the exact original to a new file; never overwrite a file.
    Original {
        #[command(flatten)]
        drawing: DrawingArgs,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Read exact strokes, current revision and whether recognition is stale.
    Show(DrawingArgs),
    History(DrawingArgs),
    /// Apply ordered stroke operations with save after every finalized edit.
    Edit {
        #[command(flatten)]
        drawing: DrawingArgs,
        #[arg(long)]
        note: String,
        file: std::path::PathBuf,
    },
    /// List recovery artifacts, or explicitly recover one by its listed index.
    Recover {
        #[command(flatten)]
        drawing: DrawingArgs,
        #[arg(long)]
        note: String,
        #[arg(long)]
        index: Option<usize>,
        #[arg(long, requires = "index")]
        as_new_note: bool,
    },
    /// Retain a bounded derived raster and its exact stroke map.
    Raster {
        #[command(flatten)]
        drawing: DrawingArgs,
        #[arg(long)]
        selection: std::path::PathBuf,
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Recognize selected retained strokes with the configured page pipeline.
    Recognize(RecognitionArgs),
    /// Deliberately publish a new recognition version, preserving corrections.
    Reprocess(RecognitionArgs),
    /// Inspect the same durable job without dispatching inference.
    Status(RecognitionArgs),
    /// Engine worker: original JSON on stdin, stroke-located answer on stdout.
    #[command(hide = true)]
    Worker(WorkerArgs),
}

#[derive(clap::Args)]
pub(crate) struct RecognitionArgs {
    #[command(flatten)]
    drawing: DrawingArgs,
    #[arg(long)]
    selection: std::path::PathBuf,
    #[arg(long)]
    handwriting_config: std::path::PathBuf,
}

#[derive(clap::Args)]
pub(crate) struct WorkerArgs {
    #[arg(long)]
    handwriting_config: std::path::PathBuf,
    #[arg(long)]
    config_digest: String,
    #[arg(long)]
    selection: String,
    #[arg(long)]
    raster_digest: String,
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
enum Operation {
    Add {
        page: String,
        layer: String,
        stroke: mneme_notes::ink::Stroke,
    },
    Remove {
        page: String,
        layer: String,
        ids: Vec<String>,
    },
    Move {
        page: String,
        layer: String,
        ids: Vec<String>,
        dx: f64,
        dy: f64,
    },
    Undo,
    Redo,
}

fn error(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
fn vault(args: &VaultArgs) -> Result<mneme_desktop::notes::Vault, crate::CliError> {
    Ok(mneme_desktop::notes::Vault::open(
        &args.root,
        &args.actor,
        crate::parse_scope_id(&args.scope)?,
    ))
}
fn pin(args: &DrawingArgs) -> Result<mneme_core::SourcePin, crate::CliError> {
    mneme_desktop::model::media::ink::parse_target(&args.capture).map_err(error)
}
fn note(named: &str) -> Result<mneme_core::RecordId, crate::CliError> {
    mneme_core::RecordId::from_hex(named).map_err(error)
}

fn read(path: &std::path::Path) -> Result<Vec<u8>, crate::CliError> {
    let file = std::fs::File::open(path).map_err(error)?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(file, mneme_notes::ink::MAX_DOCUMENT_BYTES as u64 + 1),
        &mut bytes,
    )
    .map_err(error)?;
    if bytes.len() > mneme_notes::ink::MAX_DOCUMENT_BYTES {
        return Err(error("ink input exceeds 8 MiB"));
    }
    Ok(bytes)
}

fn write_new(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(error)?;
    std::io::Write::write_all(&mut file, bytes).map_err(error)?;
    file.sync_all().map_err(error)
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::New { vault: args, title } => imported(
            vault(&args)?
                .create_ink(&title, mneme_notes::ink::Capabilities::UNOBSERVED)
                .map_err(error)?,
        )?,
        Command::Import {
            vault: args,
            file,
            title,
        } => imported(
            vault(&args)?
                .import_ink(
                    &mneme_desktop::model::media::ink::decode(&read(&file)?).map_err(error)?,
                    &title,
                )
                .map_err(error)?,
        )?,
        Command::Original { drawing, out } => write_new(
            &out,
            &vault(&drawing.vault)?
                .ink_original(pin(&drawing)?)
                .map_err(error)?,
        )?,
        Command::Show(drawing) => {
            run_show(drawing)?;
        }
        Command::History(drawing) => {
            let history = vault(&drawing.vault)?
                .ink_history(pin(&drawing)?.source())
                .map_err(error)?;
            crate::print_json(
                &serde_json::json!({"pins":history.pins.into_iter().map(mneme_desktop::model::media::ink::target).collect::<Vec<_>>(),"has-more":history.has_more}),
            )?;
        }
        Command::Edit {
            drawing,
            note: named,
            file,
        } => {
            run_edit(drawing, named, file)?;
        }
        Command::Recover {
            drawing,
            note: named,
            index,
            as_new_note,
        } => {
            run_recover(drawing, named, index, as_new_note)?;
        }
        Command::Raster {
            drawing,
            selection,
            out,
        } => {
            run_raster(drawing, selection, out)?;
        }
        Command::Recognize(args) => recognition(&args, Recognition::Run)?,
        Command::Reprocess(args) => recognition(&args, Recognition::Reprocess)?,
        Command::Status(args) => recognition(&args, Recognition::Status)?,
        Command::Worker(args) => worker(&args)?,
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_raster(
    drawing: DrawingArgs,
    selection: std::path::PathBuf,
    out: std::path::PathBuf,
) -> Result<(), crate::CliError> {
    let selected = serde_json::from_slice(&read(&selection)?).map_err(error)?;
    let vault = vault(&drawing.vault)?;
    let (raster, artifacts) = mneme_desktop::model::media::ink::recognition::retain_raster(
        &vault,
        pin(&drawing)?,
        &selected,
    )
    .map_err(error)?;
    write_new(&out, &raster.bytes)?;
    crate::print_json(
        &serde_json::json!({"mapping":raster.mapping,"image-source":format!("{}/{}",artifacts.image.source(),artifacts.image.revision()),"mapping-source":format!("{}/{}",artifacts.mapping.source(),artifacts.mapping.revision())}),
    )?;
    Ok(())
}

fn run_show(drawing: DrawingArgs) -> Result<(), crate::CliError> {
    let vault = vault(&drawing.vault)?;
    let capture = pin(&drawing)?;
    let document = vault.ink_document(capture).map_err(error)?;
    let latest = vault.latest_ink(capture.source()).map_err(error)?;
    let review = vault.capture_review(capture).map_err(error)?;
    let texts: Vec<_> = review.selected.iter().map(|text| serde_json::json!({
        "text":text.content, "corrected":text.is_corrected,
        "alignment-invalidated":text.is_alignment_invalidated,
        "segments":text.segments.iter().map(|segment| serde_json::json!({"text":segment.text,"location":format!("{:?}",segment.location)})).collect::<Vec<_>>(),
    })).collect();
    crate::print_json(
        &serde_json::json!({"capture":mneme_desktop::model::media::ink::target(capture),"latest":mneme_desktop::model::media::ink::target(latest),"historical":capture!=latest,"drawing":document,"selected-texts":texts}),
    )?;
    Ok(())
}

fn run_recover(
    drawing: DrawingArgs,
    named: String,
    index: Option<usize>,
    as_new_note: bool,
) -> Result<(), crate::CliError> {
    let vault = vault(&drawing.vault)?;
    let mut session =
        mneme_desktop::model::media::ink::Session::open(&vault, note(&named)?, pin(&drawing)?)
            .map_err(error)?;
    let recoveries = session.recoveries(&vault).map_err(error)?;
    if let Some(index) = index {
        let recovery = recoveries
            .get(index)
            .ok_or_else(|| error("no recovery at that index"))?;
        if as_new_note {
            imported(
                session
                    .recover_as_copy(&vault, &recovery.candidate)
                    .map_err(error)?,
            )?;
        } else {
            crate::print_json(&saved_json(
                session
                    .recover(&vault, &recovery.candidate)
                    .map_err(error)?,
            ))?;
        }
    } else {
        crate::print_json(
            &serde_json::json!({"recoveries":recoveries.iter().enumerate().map(|(index,recovery)| serde_json::json!({"index":index,"path":recovery.candidate.path(),"strokes":recovery.strokes})).collect::<Vec<_>>()}),
        )?;
    }
    Ok(())
}

fn run_edit(
    drawing: DrawingArgs,
    named: String,
    file: std::path::PathBuf,
) -> Result<(), crate::CliError> {
    let vault = vault(&drawing.vault)?;
    let mut session =
        mneme_desktop::model::media::ink::Session::open(&vault, note(&named)?, pin(&drawing)?)
            .map_err(error)?;
    let operations: Vec<Operation> = serde_json::from_slice(&read(&file)?).map_err(error)?;
    if operations.len() > 1024 {
        return Err(error("one edit file admits at most 1024 gestures"));
    }
    let mut results = Vec::with_capacity(operations.len());
    for operation in operations {
        let saved = match operation {
            Operation::Add {
                page,
                layer,
                stroke,
            } => Some(
                session
                    .apply(
                        &vault,
                        mneme_notes::ink::Change::Add {
                            page,
                            layer,
                            stroke,
                        },
                    )
                    .map_err(error)?,
            ),
            Operation::Remove { page, layer, ids } => Some(
                session
                    .apply(
                        &vault,
                        mneme_notes::ink::Change::Remove { page, layer, ids },
                    )
                    .map_err(error)?,
            ),
            Operation::Move {
                page,
                layer,
                ids,
                dx,
                dy,
            } => Some(
                session
                    .apply(
                        &vault,
                        mneme_notes::ink::Change::Move {
                            page,
                            layer,
                            ids,
                            dx,
                            dy,
                        },
                    )
                    .map_err(error)?,
            ),
            Operation::Undo => session.undo(&vault).map_err(error)?,
            Operation::Redo => session.redo(&vault).map_err(error)?,
        };
        if let Some(saved) = saved {
            results.push(saved_json(saved));
        }
    }
    crate::print_json(
        &serde_json::json!({"capture":mneme_desktop::model::media::ink::target(session.pin),"saves":results}),
    )?;
    Ok(())
}

fn imported(note: mneme_desktop::model::media::ink::Note) -> Result<(), crate::CliError> {
    crate::print_json(
        &serde_json::json!({"document":note.document.to_hex(),"title":note.title,"capture":mneme_desktop::model::media::ink::target(note.capture)}),
    )
}
fn saved_json(saved: mneme_desktop::model::media::ink::Saved) -> serde_json::Value {
    serde_json::json!({"capture":mneme_desktop::model::media::ink::target(saved.capture),"note-updated":saved.note_updated,"message":saved.message})
}

/// What a recognition command does with the selected strokes' job.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Recognition {
    /// Run its pending work.
    Run,
    /// Run it again as an explicit reprocess request.
    Reprocess,
    /// Report its state without running anything.
    Status,
}

fn recognition(args: &RecognitionArgs, mode: Recognition) -> Result<(), crate::CliError> {
    let request = if mode == Recognition::Reprocess {
        mneme_desktop::model::media::Request::Reprocess
    } else {
        mneme_desktop::model::media::Request::Newest
    };
    let should_run = mode != Recognition::Status;
    let vault = vault(&args.drawing.vault)?;
    let selection = serde_json::from_slice(&read(&args.selection)?).map_err(error)?;
    let job = mneme_desktop::model::media::ink::recognition::job(
        &vault,
        pin(&args.drawing)?,
        &selection,
        &args.handwriting_config,
    )
    .map_err(error)?;
    let job = mneme_desktop::model::media::requested_job(&vault, job, request).map_err(error)?;
    let report = if should_run {
        Some(
            vault
                .run_job(&job, &crate::modelconfig::interruptible_control()?)
                .map_err(error)?,
        )
    } else {
        vault.job_status(&job).map_err(error)?
    };
    crate::print_json(
        &serde_json::json!({"job":job.job_id,"state":report.as_ref().map(|report|format!("{:?}",report.state).to_lowercase()).unwrap_or_else(||"not-queued".to_owned()),"published":report.as_ref().map(|report|report.published),"units":report.as_ref().map(|report|report.units.iter().map(|unit|serde_json::json!({"selector":unit.selector,"state":format!("{:?}",unit.state).to_lowercase(),"detail":unit.detail,"attempts":unit.attempts})).collect::<Vec<_>>())}),
    )
}

fn worker(args: &WorkerArgs) -> Result<(), crate::CliError> {
    let bound = mneme_notes::ink::MAX_DOCUMENT_BYTES + 64 * 1024;
    let mut input = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(std::io::stdin().lock(), bound as u64 + 1),
        &mut input,
    )
    .map_err(error)?;
    if input.len() > bound {
        return Err(error("ink worker input exceeds its finite bound"));
    }
    let split = input
        .iter()
        .position(|byte| *byte == b'\n')
        .filter(|split| *split <= 64 * 1024)
        .ok_or_else(|| error("missing bounded recognition header"))?;
    let header: serde_json::Value = serde_json::from_slice(&input[..split]).map_err(error)?;
    let original = &input[split + 1..];
    if header["protocol"] != "mneme.recognition/1"
        || header["media-type"] != mneme_desktop::model::media::ink::MEDIA_TYPE
        || header["media-bytes"].as_u64() != u64::try_from(original.len()).ok()
    {
        return Err(error(
            "ink worker header does not bind these original bytes",
        ));
    }
    let selection: mneme_desktop::model::media::ink::raster::Selection =
        serde_json::from_str(&args.selection).map_err(error)?;
    let page = header["selector"]["page"]
        .as_u64()
        .or_else(|| (header["selector"]["kind"] == "whole").then_some(0))
        .ok_or_else(|| error("ink worker requires a page selector"))?;
    let answer = if page == u64::from(selection.page) {
        mneme_desktop::model::media::ink::recognition::recognize(
            &args.handwriting_config,
            &args.config_digest,
            &selection,
            &args.raster_digest,
            original,
        )
        .map_err(error)?
    } else {
        serde_json::json!({"status":"unsupported"})
    };
    crate::write_stdout(&format!(
        "{}\n",
        serde_json::to_string(&answer).map_err(error)?
    ))
}
