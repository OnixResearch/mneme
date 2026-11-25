//! External miner runner (`mneme miner run`).
//!
//! Executes an external miner binary directly without a shell, feeds a
//! read-only `mneme.miner-request` v1 envelope on stdin, validates the
//! `mneme.miner-proposal` v1 envelope from stdout (refusing any belief
//! promotion, destructive overwrite, or invalid verbatim-quote span), and
//! commits valid proposals atomically while persisting the miner cursor.

use std::io::{Read, Write};
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const MAX_STDERR_BYTES: u64 = 64 * 1024;

/// Subcommands under `mneme miner`.
#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Execute an external miner and commit its validated proposals atomically.
    Run(RunArgs),
}

/// CLI arguments for `mneme miner run`.
#[derive(clap::Args)]
pub(crate) struct RunArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Target scope (`<class>:<local>`).
    #[arg(long)]
    scope: String,
    /// External miner executable (invoked directly without a shell).
    #[arg(long)]
    exec: String,
    /// Actor recorded on the workspace commit.
    #[arg(long, default_value = "local-operator")]
    actor: String,
    /// Maximum number of proposed records or source blobs accepted.
    #[arg(long, default_value_t = mneme_core::miner::DEFAULT_MAX_RECORDS)]
    max_records: usize,
    /// Maximum byte budget for proposal stdout and inline blobs.
    #[arg(long, default_value_t = mneme_core::miner::DEFAULT_MAX_BYTES)]
    max_bytes: u64,
    /// Maximum wall-clock runtime in milliseconds.
    #[arg(long, default_value_t = mneme_core::miner::DEFAULT_MAX_WALL_CLOCK_MS)]
    max_wall_clock_ms: u64,
    /// Optional read-only attached vault roots passed in the miner request.
    #[arg(long = "attach")]
    attachments: Vec<std::path::PathBuf>,
    /// Validate the miner output without committing or advancing the cursor.
    #[arg(long)]
    dry_run: bool,
    /// Additional arguments passed verbatim to `--exec`.
    #[arg(last = true)]
    args: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorState {
    miner_id: String,
    miner_version: String,
    cursor: Option<String>,
}

/// Dispatch `mneme miner` subcommands.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Run(args) => run_miner(args),
    }
}

fn run_miner(args: RunArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let limits = mneme_core::miner::Limits {
        max_records: args.max_records,
        max_bytes: args.max_bytes,
        max_wall_clock_ms: args.max_wall_clock_ms,
    };
    limits
        .validate()
        .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;

    let mut workspace = crate::open_workspace(&args.root)?;
    let job_id = format!("miner:{scope}:{}", args.exec);
    let destination = scope.to_string();
    let claim = workspace
        .claim_job(job_id.as_bytes(), destination.as_bytes())
        .map_err(store_error)?;

    let prior_state = load_cursor_state(&claim)?;
    let since_cursor = prior_state.and_then(|state| state.cursor);
    let base_revision = workspace.current_revision().map_err(store_error)?;

    let mut request =
        mneme_core::miner::Request::new(&scope, base_revision, since_cursor.clone(), limits);
    for (index, path) in args.attachments.iter().enumerate() {
        request.attachments.push(mneme_core::miner::Attachment {
            label: format!("attach-{index}"),
            root: path.display().to_string(),
            revision: None,
            scope: None,
        });
    }
    request
        .validate()
        .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;

    let request_json = serde_json::to_string(&request)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let stdout_text = execute_miner(&args.exec, &args.args, &request_json, &limits)?;

    let validated = mneme_core::miner::parse_and_validate_proposal(
        &stdout_text,
        &scope,
        base_revision,
        &limits,
    )
    .map_err(crate::CliError::Diagnostics)?;

    let blob_drafts = build_blob_drafts(&validated.source_blobs)?;
    verify_verbatim_spans(
        &workspace,
        &validated.records,
        &validated.source_blobs,
        &blob_drafts,
    )?;

    let record_count = validated.records.len();
    let source_blob_count = blob_drafts.len();
    let idempotency_key = mneme_core::miner::idempotency_key(
        &validated.miner_id,
        validated.base_revision,
        validated.new_cursor.as_deref(),
    );

    let (committed, committed_revision, sequence) = if args.dry_run {
        (false, base_revision, None)
    } else if record_count == 0 && source_blob_count == 0 {
        save_cursor_state(
            &claim,
            &validated.miner_id,
            &validated.miner_version,
            validated.new_cursor.clone(),
        )?;
        (false, base_revision, None)
    } else {
        let drafts = to_record_drafts(&validated.records);
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: base_revision,
                actor: args.actor,
                scope,
                idempotency_key: idempotency_key.clone(),
                records: drafts,
                source_blobs: blob_drafts,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(store_error)?;
        save_cursor_state(
            &claim,
            &validated.miner_id,
            &validated.miner_version,
            validated.new_cursor.clone(),
        )?;
        (true, outcome.revision, Some(outcome.sequence))
    };

    crate::print_json(&serde_json::json!({
        "minerId": validated.miner_id,
        "minerVersion": validated.miner_version,
        "baseRevision": base_revision.to_hex(),
        "committedRevision": committed_revision.to_hex(),
        "sequence": sequence,
        "committed": committed,
        "dryRun": args.dry_run,
        "recordCount": record_count,
        "sourceBlobCount": source_blob_count,
        "cursor": validated.new_cursor,
        "idempotencyKey": idempotency_key,
        "diagnostics": validated.diagnostics,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn execute_miner(
    exec: &str,
    args: &[String],
    request_json: &str,
    limits: &mneme_core::miner::Limits,
) -> Result<String, crate::CliError> {
    let mut command = std::process::Command::new(exec);
    command.env_clear();
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    command.env("LANG", "C.UTF-8");
    command.env("LC_ALL", "C.UTF-8");
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = command
        .spawn()
        .map_err(|error| crate::CliError::Message(format!("failed to spawn {exec:?}: {error}")))?;

    if let Some(mut stdin) = child.stdin.take() {
        let input = request_json.as_bytes().to_vec();
        std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
    }

    let stdout_limit = limits.max_bytes.saturating_add(1);
    let stdout_handle = child.stdout.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let res = pipe.take(stdout_limit).read_to_end(&mut buf);
            (res, buf)
        })
    });
    let stderr_handle = child.stderr.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = pipe.take(MAX_STDERR_BYTES).read_to_end(&mut buf);
            buf
        })
    });

    let deadline = Instant::now() + Duration::from_millis(limits.max_wall_clock_ms);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(crate::CliError::Message(format!(
                        "miner {exec:?} exceeded wall-clock limit of {} ms",
                        limits.max_wall_clock_ms
                    )));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => {
                let _ = child.kill();
                return Err(crate::CliError::Message(format!(
                    "failed waiting on miner {exec:?}: {error}"
                )));
            }
        }
    };

    let (stdout_res, stdout_bytes) = match stdout_handle {
        Some(handle) => handle
            .join()
            .map_err(|_| crate::CliError::Message("stdout reader thread panicked".to_owned()))?,
        None => (Ok(0), Vec::new()),
    };
    let stderr_bytes = stderr_handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default();

    stdout_res
        .map_err(|error| crate::CliError::Message(format!("reading miner stdout: {error}")))?;

    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr_bytes);
        return Err(crate::CliError::Message(format!(
            "miner {exec:?} exited with {}: {}",
            status,
            stderr_text.trim()
        )));
    }
    if (stdout_bytes.len() as u64) > limits.max_bytes {
        return Err(crate::CliError::Message(format!(
            "miner {exec:?} stdout exceeded maxBytes ({})",
            limits.max_bytes
        )));
    }
    String::from_utf8(stdout_bytes).map_err(|error| {
        crate::CliError::Message(format!("miner stdout is not valid UTF-8: {error}"))
    })
}

fn build_blob_drafts(
    blobs: &[mneme_core::miner::ValidatedBlob],
) -> Result<Vec<mneme_store::SourceBlobDraft>, crate::CliError> {
    let mut drafts = Vec::with_capacity(blobs.len());
    for blob in blobs {
        match blob {
            mneme_core::miner::ValidatedBlob::Inline { bytes, media_type } => {
                drafts.push(mneme_store::SourceBlobDraft::inline(
                    bytes.clone(),
                    media_type.clone(),
                ));
            }
            mneme_core::miner::ValidatedBlob::FilePath { path, media_type } => {
                let draft = mneme_store::SourceBlobDraft::from_file(
                    std::path::Path::new(path),
                    media_type.clone(),
                )
                .map_err(store_error)?;
                drafts.push(draft);
            }
        }
    }
    Ok(drafts)
}

fn verify_verbatim_spans(
    workspace: &mneme_store::Workspace,
    records: &[mneme_core::RecordEnvelope],
    validated_blobs: &[mneme_core::miner::ValidatedBlob],
    blob_drafts: &[mneme_store::SourceBlobDraft],
) -> Result<(), crate::CliError> {
    let mut has_spans = false;
    for record in records {
        if record.payload.get("span").is_some()
            && matches!(
                record.kind,
                mneme_core::RecordKind::Evidence | mneme_core::RecordKind::DocumentAnchor
            )
        {
            has_spans = true;
            break;
        }
    }
    if !has_spans {
        return Ok(());
    }

    let snapshot = workspace.snapshot().map_err(store_error)?;
    let mut source_digests = std::collections::BTreeMap::new();
    for record in snapshot.records.iter().chain(records.iter()) {
        if record.kind == mneme_core::RecordKind::SourceRevision
            && let Some(content_val) = record.payload.get("content")
            && let Ok(mneme_core::SourceContent::Retained(retained)) =
                mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root())
        {
            source_digests.insert(record.record_id, retained.digest());
        }
    }

    let mut staged_blobs = std::collections::BTreeMap::new();
    for (validated, draft) in validated_blobs.iter().zip(blob_drafts.iter()) {
        staged_blobs.insert(draft.digest(), (validated, draft));
    }

    for record in records {
        if !matches!(
            record.kind,
            mneme_core::RecordKind::Evidence | mneme_core::RecordKind::DocumentAnchor
        ) {
            continue;
        }
        let Some(span_val) = record.payload.get("span") else {
            continue;
        };
        let span = mneme_core::SourceSpan::from_value(span_val, &mneme_core::Path::root())
            .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;
        let source_field = if record.kind == mneme_core::RecordKind::Evidence {
            "source"
        } else {
            "source-revision"
        };
        let Some(source_ref_val) = record.payload.get(source_field) else {
            continue;
        };
        let source_ref =
            mneme_core::Reference::from_value(source_ref_val, &mneme_core::Path::root())
                .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;
        let source_id = match source_ref {
            mneme_core::Reference::Local { target: id, .. } => id,
            _ => continue,
        };
        let digest = source_digests.get(&source_id).ok_or_else(|| {
            crate::CliError::Message(format!(
                "verbatim span references unknown source-revision {}",
                source_id.to_hex()
            ))
        })?;
        let quote = record
            .payload
            .get("quote")
            .and_then(mneme_core::Value::as_string);
        verify_span_against_digest(workspace.root(), *digest, span, quote, &staged_blobs)?;
    }
    Ok(())
}

fn verify_span_against_digest(
    root: &std::path::Path,
    digest: mneme_core::ContentDigest,
    span: mneme_core::SourceSpan,
    quote: Option<&str>,
    staged_blobs: &std::collections::BTreeMap<
        mneme_core::ContentDigest,
        (
            &mneme_core::miner::ValidatedBlob,
            &mneme_store::SourceBlobDraft,
        ),
    >,
) -> Result<(), crate::CliError> {
    if let Some((validated, draft)) = staged_blobs.get(&digest) {
        let len = draft.byte_length();
        if span.end() >= len {
            return Err(crate::CliError::Message(format!(
                "verbatim span {}..={} out of bounds for source length {len}",
                span.start(),
                span.end()
            )));
        }
        if let Some(expected_quote) = quote {
            let bytes = read_validated_blob_bytes(validated)?;
            verify_quote_slice(&bytes, span, expected_quote)?;
        }
        return Ok(());
    }

    let path = mneme_store::payload::blob_path(root, digest);
    let metadata = std::fs::metadata(&path).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot read source blob {} for verbatim span: {error}",
            path.display()
        ))
    })?;
    if span.end() >= metadata.len() {
        return Err(crate::CliError::Message(format!(
            "verbatim span {}..={} out of bounds for source length {}",
            span.start(),
            span.end(),
            metadata.len()
        )));
    }
    if let Some(expected_quote) = quote {
        let bytes = std::fs::read(&path)
            .map_err(|error| crate::CliError::Message(format!("{}: {error}", path.display())))?;
        verify_quote_slice(&bytes, span, expected_quote)?;
    }
    Ok(())
}

fn read_validated_blob_bytes(
    blob: &mneme_core::miner::ValidatedBlob,
) -> Result<Vec<u8>, crate::CliError> {
    match blob {
        mneme_core::miner::ValidatedBlob::FilePath { path, .. } => std::fs::read(path)
            .map_err(|error| crate::CliError::Message(format!("{path}: {error}"))),
        mneme_core::miner::ValidatedBlob::Inline { bytes, .. } => Ok(bytes.clone()),
    }
}

fn verify_quote_slice(
    bytes: &[u8],
    span: mneme_core::SourceSpan,
    expected_quote: &str,
) -> Result<(), crate::CliError> {
    let start = usize::try_from(span.start())
        .map_err(|_| crate::CliError::Message("span start overflows usize".to_owned()))?;
    let end = usize::try_from(span.end())
        .map_err(|_| crate::CliError::Message("span end overflows usize".to_owned()))?;
    let slice = bytes.get(start..=end).ok_or_else(|| {
        crate::CliError::Message(format!("verbatim span {start}..={end} out of bounds"))
    })?;
    if slice != expected_quote.as_bytes() {
        return Err(crate::CliError::Message(
            "verbatim quote does not match source bytes at span".to_owned(),
        ));
    }
    Ok(())
}

fn to_record_drafts(records: &[mneme_core::RecordEnvelope]) -> Vec<mneme_store::RecordDraft> {
    records
        .iter()
        .map(|envelope| mneme_store::RecordDraft {
            schema_version: envelope.schema_version,
            kind: envelope.kind,
            record_id: envelope.record_id,
            revision_id: envelope.revision_id,
            predecessor: envelope.predecessor,
            scope: envelope.scope.clone(),
            payload: envelope.payload.clone(),
        })
        .collect()
}

fn load_cursor_state(
    claim: &mneme_store::JobClaim,
) -> Result<Option<CursorState>, crate::CliError> {
    let Some(bytes) = claim.load_progress().map_err(store_error)? else {
        return Ok(None);
    };
    let state: CursorState = serde_json::from_slice(&bytes).map_err(|error| {
        crate::CliError::Message(format!("corrupt miner cursor state: {error}"))
    })?;
    Ok(Some(state))
}

fn save_cursor_state(
    claim: &mneme_store::JobClaim,
    miner_id: &str,
    miner_version: &str,
    cursor: Option<String>,
) -> Result<(), crate::CliError> {
    let state = CursorState {
        miner_id: miner_id.to_owned(),
        miner_version: miner_version.to_owned(),
        cursor,
    };
    let bytes =
        serde_json::to_vec(&state).map_err(|error| crate::CliError::Message(error.to_string()))?;
    claim.save_progress(&bytes).map_err(store_error)
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    match error {
        mneme_store::Failure::Validation(diagnostics) => crate::CliError::Diagnostics(diagnostics),
        other => crate::CliError::Message(other.to_string()),
    }
}
