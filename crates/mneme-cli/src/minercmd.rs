//! External miner runner (`mneme miner run`).
//!
//! Executes an external miner binary directly without a shell, feeds a
//! read-only `mneme.miner-request` v1 envelope on stdin, validates the
//! `mneme.miner-proposal` v1 envelope from stdout (refusing any belief
//! promotion, destructive overwrite, or invalid verbatim-quote span), and
//! commits valid proposals atomically while persisting the miner cursor.

mod brakes;
mod curator;

use std::io::{Read, Seek, Write};

use serde::{Deserialize, Serialize};

const MAX_STDERR_BYTES: u64 = brakes::DEFAULT_MAX_NOISE_BYTES;
const MINER_POLL_INTERVAL_MS: u64 = 10;
const STDERR_READ_CHUNK_BYTES: usize = 4096;

// Platform `O_NOFOLLOW | O_NONBLOCK` flags so opening an untrusted miner
// `filePath` refuses final symbolic links and never blocks on a FIFO.
#[cfg(all(target_os = "linux", any(target_arch = "x86_64", target_arch = "x86")))]
const OPEN_GUARD_FLAGS: i32 = 0o400000 | 0o4000;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const OPEN_GUARD_FLAGS: i32 = 0o100000 | 0o4000;
#[cfg(any(
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const OPEN_GUARD_FLAGS: i32 = 0x0100 | 0x0004;

/// Subcommands under `mneme miner`.
#[derive(clap::Subcommand)]
// Each parsed miner subcommand needs an explicit execution route.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Execute an external miner and commit its validated proposals atomically.
    Run(RunArgs),
    /// Run a bounded, opt-in space-attached curator/gardener pass producing
    /// evidence-linked consolidation, backlink, and contradiction-flag proposals
    /// strictly with `proposed` status (never auto-promoting beliefs).
    Curate(curator::CurateArgs),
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
    /// Explicitly permitted root directories for streaming `filePath` source blobs
    /// (in addition to workspace `working/` and attached working roots).
    #[arg(long = "allow-file-root", value_name = "DIR")]
    allow_file_roots: Vec<std::path::PathBuf>,
    /// Allowed executable argv prefix (`"<exec> [arg ...]"`), repeatable.
    /// When specified, `[--exec, args...]` must match at least one allowed prefix
    /// token-for-token before claiming or spawning.
    #[arg(long = "allow-exec-prefix", value_name = "PREFIX")]
    allow_exec_prefixes: Vec<String>,
    /// Maximum consecutive miner turns permitted in one bounded run (`1..=64`).
    #[arg(long, default_value_t = brakes::DEFAULT_MAX_TURNS)]
    max_turns: u32,
    /// Hard cap on untrusted miner stderr/noise bytes (`1..=1_048_576`).
    #[arg(long, default_value_t = MAX_STDERR_BYTES)]
    max_noise_bytes: u64,
    /// Validate the miner output without committing or advancing the cursor.
    #[arg(long)]
    dry_run: bool,
    /// Additional arguments passed verbatim to `--exec`.
    #[arg(last = true)]
    args: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CursorState<T> {
    miner_id: T,
    miner_version: T,
    cursor: Option<T>,
}

/// Dispatch `mneme miner` subcommands.
///
/// The match stays exhaustive without a wildcard arm: a new subcommand must be
/// routed explicitly instead of being silently ignored.
pub(crate) fn run(
    command: Command,
    read_env: impl FnOnce(&'static str) -> Option<std::ffi::OsString>,
) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Run(args) => run_miner(args, read_env("PATH")),
        Command::Curate(args) => curator::run(args),
    }
}

fn run_miner(
    args: RunArgs,
    operator_path: Option<std::ffi::OsString>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let brakes = brakes::MinerBrakes::validate(
        &args.allow_exec_prefixes,
        &args.exec,
        &args.args,
        args.max_turns,
        args.max_noise_bytes,
    )?;
    let mut session = MinerSession::open(&args)?;
    let run_limits = session.limits;
    let run_started = crate::clock::monotonic_now();
    let allowed_roots =
        resolve_allowed_file_roots(&args.root, &args.attachments, &args.allow_file_roots)?;
    let initial_base_revision = session.base_revision;
    let mut turns_used: u32 = 0;
    let mut total_stderr_bytes: u64 = 0;
    let mut total_used_bytes: u64 = 0;
    let mut collected_stderr = Vec::new();
    let mut total_records: usize = 0;
    let mut total_source_blobs: usize = 0;
    let mut any_committed = false;
    let mut last_sequence: Option<u64> = None;
    let mut committed_revision = initial_base_revision;
    let mut last_idempotency_key = String::new();
    let mut all_diagnostics = Vec::new();
    let mut last_validated: Option<mneme_core::miner::ValidatedProposal> = None;

    for turn_index in 0..brakes.max_turns() {
        let remaining_wall_clock_ms =
            remaining_wall_clock_millis(run_started, run_limits.max_wall_clock_ms);
        let used_items = total_records.max(total_source_blobs);
        let remaining_records = run_limits.max_records.saturating_sub(used_items);
        let remaining_bytes = run_limits.max_bytes.saturating_sub(total_used_bytes);
        if turn_index > 0 {
            if remaining_wall_clock_ms == 0 {
                return Err(crate::CliError::Message(format!(
                    "miner {:?} exceeded wall-clock limit of {} ms",
                    args.exec, run_limits.max_wall_clock_ms
                )));
            }
            if remaining_records == 0 || remaining_bytes == 0 {
                break;
            }
        }
        session.limits = mneme_core::miner::Limits {
            max_records: remaining_records,
            max_bytes: remaining_bytes,
            max_wall_clock_ms: remaining_wall_clock_ms.max(1),
        };

        let prev_cursor = session.since_cursor.clone();
        let request = session.build_request(&args)?;
        let request_json = serde_json::to_string(&request)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let command = miner_command(&args.exec, &args.args, operator_path.clone());
        let remaining_noise_bytes = brakes.max_noise_bytes().saturating_sub(total_stderr_bytes);
        let execution = execute_miner(
            command,
            &args.exec,
            request_json,
            &session.limits,
            NoiseBudget {
                remaining_bytes: remaining_noise_bytes,
                total_limit_bytes: brakes.max_noise_bytes(),
            },
        )?;
        turns_used = turns_used.saturating_add(1);
        total_stderr_bytes = total_stderr_bytes.saturating_add(execution.stderr_bytes.len() as u64);
        collected_stderr.extend_from_slice(&execution.stderr_bytes);

        let validated = validate_miner_proposal(&session, &execution.stdout_text)?;
        let blob_drafts = verified_blob_drafts(&session, &validated, &allowed_roots)?;
        let turn_blob_bytes = blob_drafts
            .iter()
            .fold(0_u64, |acc, draft| acc.saturating_add(draft.byte_length()));
        total_used_bytes = total_used_bytes
            .saturating_add(execution.stdout_text.len() as u64)
            .saturating_add(turn_blob_bytes);
        let commit = commit_miner_proposal(
            &mut session,
            &args.actor,
            args.dry_run,
            &validated,
            blob_drafts,
        )?;

        total_records = total_records.saturating_add(validated.records.len());
        total_source_blobs = total_source_blobs.saturating_add(validated.source_blobs.len());
        if commit.is_committed {
            any_committed = true;
            last_sequence = commit.sequence;
            committed_revision = commit.committed_revision;
        }
        last_idempotency_key = commit.idempotency_key;
        all_diagnostics.extend(validated.diagnostics.iter().cloned());

        let has_payload = !validated.records.is_empty() || !validated.source_blobs.is_empty();
        let cursor_advanced = validated.new_cursor.is_some() && validated.new_cursor != prev_cursor;
        let should_continue =
            !args.dry_run && has_payload && cursor_advanced && turns_used < brakes.max_turns();
        session.since_cursor = validated.new_cursor.clone();
        last_validated = Some(validated);
        if !should_continue {
            break;
        }
        session.base_revision = session.workspace.current_revision().map_err(store_error)?;
    }

    let validated = last_validated
        .ok_or_else(|| crate::CliError::Message("miner run completed zero turns".to_owned()))?;
    let aggregate_commit = MinerCommit {
        base_revision: initial_base_revision,
        committed_revision,
        sequence: last_sequence,
        is_committed: any_committed,
        is_dry_run: args.dry_run,
        idempotency_key: last_idempotency_key,
    };
    let summary = MinerRunReport {
        validated: &validated,
        commit: &aggregate_commit,
        record_count: total_records,
        source_blob_count: total_source_blobs,
        diagnostics: &all_diagnostics,
        brakes: &brakes,
        turns_used,
        stderr_bytes: total_stderr_bytes,
        collected_stderr: &collected_stderr,
    };
    print_miner_report(&summary)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn verified_blob_drafts(
    session: &MinerSession,
    validated: &mneme_core::miner::ValidatedProposal,
    allowed_roots: &[std::path::PathBuf],
) -> Result<Vec<mneme_store::SourceBlobDraft>, crate::CliError> {
    let (blob_drafts, resolved_blobs) = build_blob_drafts(
        &validated.source_blobs,
        allowed_roots,
        session.limits.max_bytes,
    )?;
    verify_miner_spans(session, validated, &resolved_blobs, &blob_drafts)?;
    Ok(blob_drafts)
}

/// Workspace handle, miner cursor, and resource bounds for one miner run.
struct MinerSession {
    workspace: mneme_store::Workspace,
    claim: mneme_store::JobClaim,
    scope: mneme_core::ScopeId,
    limits: mneme_core::miner::Limits,
    base_revision: mneme_core::WorkspaceRevisionId,
    since_cursor: Option<String>,
}

/// Reported outcome of one miner run, carrying the fields the JSON report needs.
struct MinerCommit {
    base_revision: mneme_core::WorkspaceRevisionId,
    committed_revision: mneme_core::WorkspaceRevisionId,
    sequence: Option<u64>,
    is_committed: bool,
    is_dry_run: bool,
    idempotency_key: String,
}

impl MinerSession {
    fn open(args: &RunArgs) -> Result<Self, crate::CliError> {
        let scope = crate::parse_scope_id(&args.scope)?;
        let limits = validated_miner_limits(args)?;
        let workspace = crate::open_workspace(&args.root)?;
        let claim = claim_miner_job(&workspace, &scope, &args.exec)?;
        let since_cursor = load_cursor_state(&claim)?.and_then(|state| state.cursor);
        let base_revision = workspace.current_revision().map_err(store_error)?;
        Ok(Self {
            workspace,
            claim,
            scope,
            limits,
            base_revision,
            since_cursor,
        })
    }

    fn build_request(&self, args: &RunArgs) -> Result<mneme_core::miner::Request, crate::CliError> {
        let mut request = mneme_core::miner::Request::new(
            &self.scope,
            self.base_revision,
            self.since_cursor.clone(),
            self.limits,
        );
        request.attachments = miner_request_attachments(&args.attachments);
        request
            .validate()
            .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;
        Ok(request)
    }
}

impl MinerCommit {
    fn skipped(
        base_revision: mneme_core::WorkspaceRevisionId,
        is_dry_run: bool,
        idempotency_key: String,
    ) -> Self {
        Self {
            base_revision,
            committed_revision: base_revision,
            sequence: None,
            is_committed: false,
            is_dry_run,
            idempotency_key,
        }
    }

    fn landed(
        base_revision: mneme_core::WorkspaceRevisionId,
        outcome: mneme_store::CommitOutcome,
        idempotency_key: String,
    ) -> Self {
        Self {
            base_revision,
            committed_revision: outcome.revision,
            sequence: Some(outcome.sequence),
            is_committed: true,
            is_dry_run: false,
            idempotency_key,
        }
    }
}

fn validated_miner_limits(args: &RunArgs) -> Result<mneme_core::miner::Limits, crate::CliError> {
    let limits = mneme_core::miner::Limits {
        max_records: args.max_records,
        max_bytes: args.max_bytes,
        max_wall_clock_ms: args.max_wall_clock_ms,
    };
    limits
        .validate()
        .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;
    Ok(limits)
}

fn claim_miner_job(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    exec: &str,
) -> Result<mneme_store::JobClaim, crate::CliError> {
    let job_id = format!("miner:{scope}:{exec}");
    let destination = scope.to_string();
    workspace
        .claim_job(job_id.as_bytes(), destination.as_bytes())
        .map_err(store_error)
}

fn miner_request_attachments(
    attachments: &[std::path::PathBuf],
) -> Vec<mneme_core::miner::Attachment> {
    let mut drafts = Vec::with_capacity(attachments.len());
    drafts.extend(attachments.iter().enumerate().map(|(index, path)| {
        mneme_core::miner::Attachment {
            label: format!("attach-{index}"),
            root: path.display().to_string(),
            revision: None,
            scope: None,
        }
    }));
    drafts
}

fn validate_miner_proposal(
    session: &MinerSession,
    stdout_text: &str,
) -> Result<mneme_core::miner::ValidatedProposal, crate::CliError> {
    mneme_core::miner::parse_and_validate_proposal(
        stdout_text,
        &session.scope,
        session.base_revision,
        &session.limits,
    )
    .map_err(crate::CliError::Diagnostics)
}

fn verify_miner_spans(
    session: &MinerSession,
    validated: &mneme_core::miner::ValidatedProposal,
    resolved_blobs: &[ResolvedBlob],
    blob_drafts: &[mneme_store::SourceBlobDraft],
) -> Result<(), crate::CliError> {
    verify_verbatim_spans(
        &session.workspace,
        &validated.records,
        resolved_blobs,
        blob_drafts,
    )
}

fn commit_miner_proposal(
    session: &mut MinerSession,
    actor: &str,
    dry_run: bool,
    validated: &mneme_core::miner::ValidatedProposal,
    blob_drafts: Vec<mneme_store::SourceBlobDraft>,
) -> Result<MinerCommit, crate::CliError> {
    if dry_run || (validated.records.is_empty() && blob_drafts.is_empty()) {
        return skip_miner_commit(session, dry_run, validated);
    }
    commit_miner_records(session, actor, validated, blob_drafts)
}

fn skip_miner_commit(
    session: &MinerSession,
    dry_run: bool,
    validated: &mneme_core::miner::ValidatedProposal,
) -> Result<MinerCommit, crate::CliError> {
    if !dry_run {
        save_miner_cursor(&session.claim, validated)?;
    }
    Ok(MinerCommit::skipped(
        session.base_revision,
        dry_run,
        miner_idempotency_key(validated),
    ))
}

fn commit_miner_records(
    session: &mut MinerSession,
    actor: &str,
    validated: &mneme_core::miner::ValidatedProposal,
    blob_drafts: Vec<mneme_store::SourceBlobDraft>,
) -> Result<MinerCommit, crate::CliError> {
    let command = mneme_store::CommitCommand {
        base: session.base_revision,
        actor: actor.to_owned(),
        scope: session.scope.clone(),
        idempotency_key: miner_idempotency_key(validated),
        records: to_record_drafts(&validated.records),
        source_blobs: blob_drafts,
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    };
    land_miner_command(&mut session.workspace, &session.claim, command, validated)
}

fn land_miner_command(
    workspace: &mut mneme_store::Workspace,
    claim: &mneme_store::JobClaim,
    command: mneme_store::CommitCommand,
    validated: &mneme_core::miner::ValidatedProposal,
) -> Result<MinerCommit, crate::CliError> {
    let base_revision = command.base;
    let idempotency_key = command.idempotency_key.clone();
    let outcome = workspace.commit(command).map_err(store_error)?;
    save_miner_cursor(claim, validated)?;
    Ok(MinerCommit::landed(base_revision, outcome, idempotency_key))
}

fn miner_idempotency_key(validated: &mneme_core::miner::ValidatedProposal) -> String {
    mneme_core::miner::idempotency_key(
        &validated.miner_id,
        validated.base_revision,
        validated.new_cursor.as_deref(),
    )
}

fn save_miner_cursor(
    claim: &mneme_store::JobClaim,
    validated: &mneme_core::miner::ValidatedProposal,
) -> Result<(), crate::CliError> {
    let state = CursorState {
        miner_id: validated.miner_id.as_str(),
        miner_version: validated.miner_version.as_str(),
        cursor: validated.new_cursor.as_deref(),
    };
    let bytes =
        serde_json::to_vec(&state).map_err(|error| crate::CliError::Message(error.to_string()))?;
    claim.save_progress(&bytes).map_err(store_error)
}

struct MinerRunReport<'a> {
    validated: &'a mneme_core::miner::ValidatedProposal,
    commit: &'a MinerCommit,
    record_count: usize,
    source_blob_count: usize,
    diagnostics: &'a [mneme_core::miner::Diagnostic],
    brakes: &'a brakes::MinerBrakes,
    turns_used: u32,
    stderr_bytes: u64,
    collected_stderr: &'a [u8],
}

fn print_miner_report(report: &MinerRunReport<'_>) -> Result<(), crate::CliError> {
    let framed = brakes::frame_untrusted_miner_output(&brakes::UntrustedMinerSummary {
        miner_id: &report.validated.miner_id,
        miner_version: &report.validated.miner_version,
        cursor: report.validated.new_cursor.as_deref(),
        record_count: report.record_count,
        source_blob_count: report.source_blob_count,
        is_committed: report.commit.is_committed,
        is_dry_run: report.commit.is_dry_run,
        diagnostics: report.diagnostics,
        stderr_bytes: report.collected_stderr,
    });
    crate::print_json(&serde_json::json!({
        "minerId": report.validated.miner_id,
        "minerVersion": report.validated.miner_version,
        "baseRevision": report.commit.base_revision.to_hex(),
        "committedRevision": report.commit.committed_revision.to_hex(),
        "sequence": report.commit.sequence,
        "committed": report.commit.is_committed,
        "dryRun": report.commit.is_dry_run,
        "recordCount": report.record_count,
        "sourceBlobCount": report.source_blob_count,
        "cursor": report.validated.new_cursor,
        "idempotencyKey": report.commit.idempotency_key,
        "diagnostics": report.diagnostics,
        "brakes": {
            "allowExecPrefixes": report.brakes.allow_exec_prefix_strings(),
            "maxTurns": report.brakes.max_turns(),
            "turnsUsed": report.turns_used,
            "maxNoiseBytes": report.brakes.max_noise_bytes(),
            "stderrBytes": report.stderr_bytes,
        },
        "framedOutput": framed.to_json(),
    }))
}

#[derive(Clone, Copy)]
struct NoiseBudget {
    remaining_bytes: u64,
    total_limit_bytes: u64,
}

struct MinerExecutionOutput {
    stdout_text: String,
    stderr_bytes: Vec<u8>,
}

const MILLIS_PER_SECOND: u64 = 1_000;

fn remaining_wall_clock_millis(started: std::time::Instant, max_wall_clock_ms: u64) -> u64 {
    let budget = std::time::Duration::from_millis(max_wall_clock_ms);
    let elapsed = crate::clock::monotonic_now().saturating_duration_since(started);
    let remaining = budget.saturating_sub(elapsed);
    remaining
        .as_secs()
        .saturating_mul(MILLIS_PER_SECOND)
        .saturating_add(u64::from(remaining.subsec_millis()))
}

fn execute_miner(
    mut command: std::process::Command,
    exec: &str,
    request_json: String,
    limits: &mneme_core::miner::Limits,
    noise_budget: NoiseBudget,
) -> Result<MinerExecutionOutput, crate::CliError> {
    let mut child = command
        .spawn()
        .map_err(|error| crate::CliError::Message(format!("failed to spawn {exec:?}: {error}")))?;
    let stdout_exceeded = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let noise_exceeded = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pipes = MinerPipes {
        request: spawn_request_writer(child.stdin.take(), request_json),
        stdout: spawn_stdout_reader(
            child.stdout.take(),
            limits.max_bytes,
            std::sync::Arc::clone(&stdout_exceeded),
        ),
        stderr: spawn_stderr_reader(
            child.stderr.take(),
            noise_budget.remaining_bytes,
            std::sync::Arc::clone(&noise_exceeded),
        ),
    };
    let mut budget = PollBudget::new(limits.max_wall_clock_ms);
    let monitors = PipeLimitMonitors {
        stdout_exceeded: &stdout_exceeded,
        max_stdout_bytes: limits.max_bytes,
        noise_exceeded: &noise_exceeded,
        max_noise_bytes: noise_budget.total_limit_bytes,
    };
    let status = wait_for_miner_exit(&mut child, exec, &mut budget, &monitors)?;
    pipes.wait(&mut budget, exec)?;
    let request_delivery = join_request_writer(pipes.request);
    let stdout = join_stdout_reader(pipes.stdout)?;
    let stderr = join_stderr_reader(pipes.stderr);
    let output = finish_miner_output(exec, status, stdout, stderr, limits, &monitors)?;
    request_delivery?;
    Ok(output)
}

type Worker<T> = Option<std::thread::JoinHandle<T>>;

struct PipeLimitMonitors<'a> {
    stdout_exceeded: &'a std::sync::atomic::AtomicBool,
    max_stdout_bytes: u64,
    noise_exceeded: &'a std::sync::atomic::AtomicBool,
    max_noise_bytes: u64,
}

struct StdoutRead {
    read_error: Option<std::io::Error>,
    bytes: Vec<u8>,
    is_stdout_exceeded: bool,
}

struct StderrRead {
    read_error: Option<std::io::Error>,
    bytes: Vec<u8>,
    is_noise_exceeded: bool,
}

struct MinerPipes {
    request: Worker<std::io::Result<()>>,
    stdout: Worker<StdoutRead>,
    stderr: Worker<StderrRead>,
}

impl MinerPipes {
    fn wait(&self, budget: &mut PollBudget, exec: &str) -> Result<(), crate::CliError> {
        // Process exit does not guarantee all pipe operations have completed.
        // Join only finished workers and charge pipe completion to the same budget.
        while !self.is_finished() {
            if !budget.pause() {
                return Err(crate::CliError::Message(budget.timeout_message(exec)));
            }
        }
        Ok(())
    }

    fn is_finished(&self) -> bool {
        worker_finished(&self.request)
            && worker_finished(&self.stdout)
            && worker_finished(&self.stderr)
    }
}

fn worker_finished<T>(worker: &Worker<T>) -> bool {
    worker
        .as_ref()
        .is_none_or(std::thread::JoinHandle::is_finished)
}

struct PollBudget {
    max_wall_clock_ms: u64,
    remaining_ms: u64,
}

impl PollBudget {
    fn new(max_wall_clock_ms: u64) -> Self {
        Self {
            max_wall_clock_ms,
            remaining_ms: max_wall_clock_ms,
        }
    }

    fn pause(&mut self) -> bool {
        let delay_ms = self.remaining_ms.min(MINER_POLL_INTERVAL_MS);
        if delay_ms == 0 {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(delay_ms));
        self.remaining_ms = self.remaining_ms.saturating_sub(delay_ms);
        true
    }

    fn timeout_message(&self, exec: &str) -> String {
        format!(
            "miner {exec:?} exceeded wall-clock limit of {} ms",
            self.max_wall_clock_ms
        )
    }
}

/// Build the miner process command.
///
/// The child environment is cleared so ambient credentials never reach the
/// untrusted miner binary; only the operator's `PATH` (so the miner resolves the
/// same tools as the operator) plus a deterministic locale are forwarded.
fn miner_command(
    exec: &str,
    args: &[String],
    operator_path: Option<std::ffi::OsString>,
) -> std::process::Command {
    let mut command = std::process::Command::new(exec);
    command.env_clear();
    if let Some(path) = operator_path {
        command.env("PATH", path);
    }
    command.env("LANG", "C.UTF-8");
    command.env("LC_ALL", "C.UTF-8");
    command
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    command
}

fn spawn_request_writer(
    stdin: Option<std::process::ChildStdin>,
    request_json: String,
) -> Worker<std::io::Result<()>> {
    stdin.map(|mut stdin| std::thread::spawn(move || stdin.write_all(request_json.as_bytes())))
}

fn join_request_writer(writer: Worker<std::io::Result<()>>) -> Result<(), crate::CliError> {
    let Some(handle) = writer else {
        return Ok(());
    };
    let written = handle
        .join()
        .map_err(|_| crate::CliError::Message("stdin writer thread panicked".to_owned()))?;
    written.map_err(|error| {
        crate::CliError::Message(format!("failed writing miner request to stdin: {error}"))
    })
}

fn spawn_stdout_reader(
    pipe: Option<std::process::ChildStdout>,
    max_bytes: u64,
    stdout_exceeded: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Worker<StdoutRead> {
    pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0_u8; STDERR_READ_CHUNK_BYTES];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => {
                        return StdoutRead {
                            read_error: None,
                            bytes: buf,
                            is_stdout_exceeded: false,
                        };
                    }
                    Ok(count) => {
                        let next_len = (buf.len() as u64).saturating_add(count as u64);
                        if next_len > max_bytes {
                            stdout_exceeded.store(true, std::sync::atomic::Ordering::Release);
                            return StdoutRead {
                                read_error: None,
                                bytes: buf,
                                is_stdout_exceeded: true,
                            };
                        }
                        if let Some(slice) = chunk.get(..count) {
                            buf.extend_from_slice(slice);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        return StdoutRead {
                            read_error: Some(error),
                            bytes: buf,
                            is_stdout_exceeded: false,
                        };
                    }
                }
            }
        })
    })
}

fn join_stdout_reader(reader: Worker<StdoutRead>) -> Result<StdoutRead, crate::CliError> {
    match reader {
        Some(handle) => handle
            .join()
            .map_err(|_| crate::CliError::Message("stdout reader thread panicked".to_owned())),
        None => Ok(StdoutRead {
            read_error: None,
            bytes: Vec::new(),
            is_stdout_exceeded: false,
        }),
    }
}

fn spawn_stderr_reader(
    pipe: Option<std::process::ChildStderr>,
    remaining_noise_bytes: u64,
    noise_exceeded: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Worker<StderrRead> {
    pipe.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0_u8; STDERR_READ_CHUNK_BYTES];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => {
                        return StderrRead {
                            read_error: None,
                            bytes: buf,
                            is_noise_exceeded: false,
                        };
                    }
                    Ok(count) => {
                        let next_len = (buf.len() as u64).saturating_add(count as u64);
                        if next_len > remaining_noise_bytes {
                            noise_exceeded.store(true, std::sync::atomic::Ordering::Release);
                            return StderrRead {
                                read_error: None,
                                bytes: buf,
                                is_noise_exceeded: true,
                            };
                        }
                        if let Some(slice) = chunk.get(..count) {
                            buf.extend_from_slice(slice);
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => {
                        return StderrRead {
                            read_error: Some(error),
                            bytes: buf,
                            is_noise_exceeded: false,
                        };
                    }
                }
            }
        })
    })
}

fn join_stderr_reader(reader: Worker<StderrRead>) -> StderrRead {
    let Some(handle) = reader else {
        return StderrRead {
            read_error: None,
            bytes: Vec::new(),
            is_noise_exceeded: false,
        };
    };
    handle.join().unwrap_or_else(|_panic| StderrRead {
        read_error: Some(std::io::Error::other("stderr reader thread panicked")),
        bytes: Vec::new(),
        is_noise_exceeded: false,
    })
}

fn noise_budget_exceeded_message(exec: &str, max_noise_bytes: u64) -> String {
    format!("miner {exec:?} stderr exceeded noise budget (--max-noise-bytes {max_noise_bytes})")
}

fn stdout_budget_exceeded_message(exec: &str, max_bytes: u64) -> String {
    format!("miner {exec:?} stdout exceeded maxBytes ({max_bytes})")
}

fn wait_for_miner_exit(
    child: &mut std::process::Child,
    exec: &str,
    budget: &mut PollBudget,
    monitors: &PipeLimitMonitors<'_>,
) -> Result<std::process::ExitStatus, crate::CliError> {
    loop {
        if monitors
            .noise_exceeded
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(crate::CliError::Message(crate::child_cleanup_message(
                child,
                noise_budget_exceeded_message(exec, monitors.max_noise_bytes),
            )));
        }
        if monitors
            .stdout_exceeded
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(crate::CliError::Message(crate::child_cleanup_message(
                child,
                stdout_budget_exceeded_message(exec, monitors.max_stdout_bytes),
            )));
        }
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {}
            Err(error) => {
                let reason = format!("failed waiting on miner {exec:?}: {error}");
                return Err(crate::CliError::Message(crate::child_cleanup_message(
                    child, reason,
                )));
            }
        }
        if !budget.pause() {
            return Err(crate::CliError::Message(crate::child_cleanup_message(
                child,
                budget.timeout_message(exec),
            )));
        }
    }
}

fn finish_miner_output(
    exec: &str,
    status: std::process::ExitStatus,
    stdout: StdoutRead,
    stderr: StderrRead,
    limits: &mneme_core::miner::Limits,
    monitors: &PipeLimitMonitors<'_>,
) -> Result<MinerExecutionOutput, crate::CliError> {
    if stderr.is_noise_exceeded
        || monitors
            .noise_exceeded
            .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(crate::CliError::Message(noise_budget_exceeded_message(
            exec,
            monitors.max_noise_bytes,
        )));
    }
    if stdout.is_stdout_exceeded
        || monitors
            .stdout_exceeded
            .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(crate::CliError::Message(stdout_budget_exceeded_message(
            exec,
            monitors.max_stdout_bytes,
        )));
    }
    if let Some(error) = stdout.read_error {
        return Err(crate::CliError::Message(format!(
            "reading miner stdout: {error}"
        )));
    }
    if !status.success() {
        return Err(miner_exit_error(exec, status, stderr));
    }
    if let Some(error) = stderr.read_error {
        return Err(crate::CliError::Message(format!(
            "reading miner stderr: {error}"
        )));
    }
    let stdout_text = decode_miner_stdout(exec, stdout.bytes, limits.max_bytes)?;
    Ok(MinerExecutionOutput {
        stdout_text,
        stderr_bytes: stderr.bytes,
    })
}

fn miner_exit_error(
    exec: &str,
    status: std::process::ExitStatus,
    stderr: StderrRead,
) -> crate::CliError {
    let stderr_text = miner_stderr_text(stderr);
    crate::CliError::Message(format!(
        "miner {exec:?} exited with {status}: {}",
        stderr_text.trim()
    ))
}

fn decode_miner_stdout(
    exec: &str,
    stdout_bytes: Vec<u8>,
    max_bytes: u64,
) -> Result<String, crate::CliError> {
    if (stdout_bytes.len() as u64) > max_bytes {
        return Err(crate::CliError::Message(format!(
            "miner {exec:?} stdout exceeded maxBytes ({max_bytes})"
        )));
    }
    String::from_utf8(stdout_bytes).map_err(|error| {
        crate::CliError::Message(format!("miner stdout is not valid UTF-8: {error}"))
    })
}

fn miner_stderr_text(stderr: StderrRead) -> String {
    let captured = String::from_utf8_lossy(&stderr.bytes);
    match stderr.read_error {
        None => captured.into_owned(),
        Some(error) => format!("{captured} (stderr read failed: {error})"),
    }
}

// Inline and file-backed bytes require different materialization paths.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ResolvedBlob {
    Inline,
    FilePath(std::path::PathBuf),
}

fn resolve_allowed_file_roots(
    workspace_root: &std::path::Path,
    attachments: &[std::path::PathBuf],
    explicit_roots: &[std::path::PathBuf],
) -> Result<Vec<std::path::PathBuf>, crate::CliError> {
    let mut roots = Vec::with_capacity(
        explicit_roots
            .len()
            .saturating_add(attachments.len())
            .saturating_add(1),
    );
    roots.extend(canonical_working_root(&workspace_root.join("working")));
    for attachment in attachments {
        roots.extend(canonical_attachment_root(attachment));
    }
    for root in explicit_roots {
        roots.push(canonical_explicit_root(root)?);
    }
    Ok(roots)
}

fn canonical_working_root(path: &std::path::Path) -> Option<std::path::PathBuf> {
    if !path.is_dir() {
        return None;
    }
    path.canonicalize().ok()
}

fn canonical_attachment_root(path: &std::path::Path) -> Option<std::path::PathBuf> {
    if path.join(mneme_store::LEDGER_FILE).exists() {
        canonical_working_root(&path.join("working"))
    } else {
        canonical_working_root(path)
    }
}

fn canonical_explicit_root(path: &std::path::Path) -> Result<std::path::PathBuf, crate::CliError> {
    let canonical = path.canonicalize().map_err(|error| {
        crate::CliError::Message(format!(
            "invalid --allow-file-root {}: {error}",
            path.display()
        ))
    })?;
    if !canonical.is_dir() {
        return Err(crate::CliError::Message(format!(
            "--allow-file-root {} is not a directory",
            path.display()
        )));
    }
    Ok(canonical)
}

fn resolve_contained_regular_file(
    raw_path: &str,
    allowed_roots: &[std::path::PathBuf],
) -> Result<std::path::PathBuf, crate::CliError> {
    let candidate = parse_file_path(raw_path)?;
    inspect_requested_file(candidate, raw_path)?;
    let canonical = canonical_file_path(candidate, raw_path)?;
    inspect_contained_file(&canonical, allowed_roots)?;
    Ok(canonical)
}

fn parse_file_path(raw_path: &str) -> Result<&std::path::Path, crate::CliError> {
    if raw_path.trim().is_empty()
        || raw_path.contains('\0')
        || raw_path.chars().any(char::is_control)
    {
        return Err(crate::CliError::Message(
            "miner filePath must be non-empty without NUL or control characters".to_owned(),
        ));
    }
    let candidate = std::path::Path::new(raw_path);
    if candidate
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(crate::CliError::Message(format!(
            "miner filePath {raw_path:?} contains disallowed parent traversal (`..`)"
        )));
    }
    debug_assert!(!candidate.as_os_str().is_empty());
    debug_assert!(
        !candidate
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir)),
        "an accepted filePath must stay free of parent traversal"
    );
    Ok(candidate)
}

fn inspect_requested_file(
    candidate: &std::path::Path,
    raw_path: &str,
) -> Result<(), crate::CliError> {
    let link_meta = std::fs::symlink_metadata(candidate).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot inspect miner filePath {raw_path:?}: {error}"
        ))
    })?;
    if link_meta.file_type().is_symlink() {
        return Err(crate::CliError::Message(format!(
            "miner filePath {raw_path:?} must not be a symbolic link"
        )));
    }
    if !link_meta.file_type().is_file() {
        return Err(crate::CliError::Message(format!(
            "miner filePath {raw_path:?} is not a regular file"
        )));
    }
    Ok(())
}

fn canonical_file_path(
    candidate: &std::path::Path,
    raw_path: &str,
) -> Result<std::path::PathBuf, crate::CliError> {
    let parent = candidate.parent().ok_or_else(|| {
        crate::CliError::Message(format!(
            "miner filePath {raw_path:?} has no parent directory"
        ))
    })?;
    let file_name = candidate.file_name().ok_or_else(|| {
        crate::CliError::Message(format!("miner filePath {raw_path:?} has no file name"))
    })?;
    let canonical_parent = if parent.as_os_str().is_empty() {
        std::path::Path::new(".").canonicalize()
    } else {
        parent.canonicalize()
    }
    .map_err(|error| {
        crate::CliError::Message(format!(
            "cannot canonicalize parent of miner filePath {raw_path:?}: {error}"
        ))
    })?;
    let canonical_path = canonical_parent.join(file_name);
    debug_assert!(
        canonical_parent.is_absolute(),
        "canonical parents are absolute so containment checks compare like roots"
    );
    debug_assert_eq!(
        canonical_path.parent(),
        Some(canonical_parent.as_path()),
        "a canonical file path must keep its canonical parent"
    );
    Ok(canonical_path)
}

fn inspect_contained_file(
    canonical_path: &std::path::Path,
    allowed_roots: &[std::path::PathBuf],
) -> Result<(), crate::CliError> {
    if !allowed_roots
        .iter()
        .any(|root| canonical_path.starts_with(root))
    {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} is outside allowed file roots (pass --allow-file-root <DIR> to permit)",
            canonical_path.display()
        )));
    }
    inspect_canonical_file(canonical_path)
}

fn inspect_canonical_file(canonical_path: &std::path::Path) -> Result<(), crate::CliError> {
    let final_meta = std::fs::symlink_metadata(canonical_path).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot inspect canonical miner filePath {}: {error}",
            canonical_path.display()
        ))
    })?;
    if final_meta.file_type().is_symlink() || !final_meta.file_type().is_file() {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} must be a regular non-symlink file",
            canonical_path.display()
        )));
    }
    Ok(())
}

fn open_regular_nofollow_nonblock(
    path: &std::path::Path,
) -> Result<std::fs::File, crate::CliError> {
    let file = guarded_read_options().open(path).map_err(|error| {
        crate::CliError::Message(format!(
            "failed to open miner filePath {} safely: {error}",
            path.display()
        ))
    })?;
    require_regular_file(&file, path)?;
    Ok(file)
}

/// Read-only open options that refuse final symbolic links and never block on a FIFO.
fn guarded_read_options() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    apply_open_guard_flags(&mut options);
    options
}

/// Install the platform `O_NOFOLLOW | O_NONBLOCK` flags where they exist.
#[cfg(any(
    all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "aarch64",
            target_arch = "arm"
        )
    ),
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
fn apply_open_guard_flags(options: &mut std::fs::OpenOptions) {
    const {
        assert!(
            OPEN_GUARD_FLAGS != 0,
            "guarded miner file reads must keep non-zero O_NOFOLLOW | O_NONBLOCK flags"
        );
    }
    std::os::unix::fs::OpenOptionsExt::custom_flags(options, OPEN_GUARD_FLAGS);
}

/// Targets without the Unix guard flags open with the default read options.
#[cfg(not(any(
    all(
        target_os = "linux",
        any(
            target_arch = "x86_64",
            target_arch = "x86",
            target_arch = "aarch64",
            target_arch = "arm"
        )
    ),
    target_os = "macos",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
)))]
fn apply_open_guard_flags(_options: &mut std::fs::OpenOptions) {}

fn require_regular_file(
    file: &std::fs::File,
    path: &std::path::Path,
) -> Result<(), crate::CliError> {
    let metadata = file.metadata().map_err(|error| {
        crate::CliError::Message(format!(
            "failed to stat miner filePath {}: {error}",
            path.display()
        ))
    })?;
    if !metadata.file_type().is_file() {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} is not a regular file",
            path.display()
        )));
    }
    Ok(())
}

fn build_blob_drafts(
    blobs: &[mneme_core::miner::ValidatedBlob],
    allowed_roots: &[std::path::PathBuf],
    max_bytes: u64,
) -> Result<(Vec<mneme_store::SourceBlobDraft>, Vec<ResolvedBlob>), crate::CliError> {
    let mut drafts = Vec::with_capacity(blobs.len());
    let mut resolved = Vec::with_capacity(blobs.len());
    let mut budget = BlobBudget {
        used_bytes: 0,
        max_bytes,
    };
    for blob in blobs {
        let (draft, origin) = match blob {
            mneme_core::miner::ValidatedBlob::Inline { bytes, media_type } => {
                budget.account_inline(bytes.len() as u64)?;
                let draft = mneme_store::SourceBlobDraft::inline(bytes.clone(), media_type.clone());
                (draft, ResolvedBlob::Inline)
            }
            mneme_core::miner::ValidatedBlob::FilePath { path, media_type } => {
                stage_file_blob(path, media_type, allowed_roots, &mut budget)?
            }
        };
        drafts.push(draft);
        resolved.push(origin);
    }
    debug_assert_eq!(drafts.len(), resolved.len());
    debug_assert!(budget.used_bytes <= budget.max_bytes);
    Ok((drafts, resolved))
}

struct BlobBudget {
    used_bytes: u64,
    max_bytes: u64,
}

impl BlobBudget {
    fn remaining_bytes(&self) -> u64 {
        self.max_bytes.saturating_sub(self.used_bytes)
    }

    fn account_inline(&mut self, bytes: u64) -> Result<(), crate::CliError> {
        let total_bytes = self.used_bytes.saturating_add(bytes);
        let max_bytes = self.max_bytes;
        if total_bytes > max_bytes {
            return Err(crate::CliError::Message(format!(
                "total sourceBlobs ({total_bytes} bytes) exceed maxBytes ({max_bytes})"
            )));
        }
        self.used_bytes = total_bytes;
        Ok(())
    }
}

fn stage_file_blob(
    path: &str,
    media_type: &mneme_core::Symbol,
    allowed_roots: &[std::path::PathBuf],
    budget: &mut BlobBudget,
) -> Result<(mneme_store::SourceBlobDraft, ResolvedBlob), crate::CliError> {
    let canonical = resolve_contained_regular_file(path, allowed_roots)?;
    let (streamed_digest, streamed_bytes) = stream_file_identity(&canonical, budget)?;
    let draft = mneme_store::SourceBlobDraft::from_file(&canonical, media_type.clone())
        .map_err(store_error)?;
    if draft.digest() != streamed_digest || draft.byte_length() != streamed_bytes {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} changed concurrently before staging",
            canonical.display()
        )));
    }
    budget.used_bytes = budget.used_bytes.saturating_add(streamed_bytes);
    Ok((draft, ResolvedBlob::FilePath(canonical)))
}

fn stream_file_identity(
    canonical: &std::path::Path,
    budget: &BlobBudget,
) -> Result<(mneme_core::ContentDigest, u64), crate::CliError> {
    let file = open_regular_nofollow_nonblock(canonical)?;
    let initial_bytes = file
        .metadata()
        .map_err(|error| {
            crate::CliError::Message(format!(
                "failed to stat miner filePath {}: {error}",
                canonical.display()
            ))
        })?
        .len();
    let remaining = budget.remaining_bytes();
    if initial_bytes > remaining {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} ({initial_bytes} bytes) exceeds remaining maxBytes budget ({remaining} bytes)",
            canonical.display()
        )));
    }
    debug_assert!(initial_bytes <= remaining);
    let mut bounded = file.take(remaining.saturating_add(1));
    let (digest, streamed_bytes) = mneme_core::ContentDigest::of_source_reader(&mut bounded)
        .map_err(|error| {
            crate::CliError::Message(format!(
                "failed hashing miner filePath {}: {error}",
                canonical.display()
            ))
        })?;
    if streamed_bytes > remaining {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} exceeded maxBytes ({}) while streaming",
            canonical.display(),
            budget.max_bytes
        )));
    }
    if streamed_bytes != initial_bytes {
        return Err(crate::CliError::Message(format!(
            "miner filePath {} changed concurrently while reading",
            canonical.display()
        )));
    }
    debug_assert_eq!(streamed_bytes, initial_bytes);
    debug_assert!(streamed_bytes <= budget.max_bytes);
    Ok((digest, streamed_bytes))
}

fn verify_verbatim_spans(
    workspace: &mneme_store::Workspace,
    records: &[mneme_core::RecordEnvelope],
    resolved_blobs: &[ResolvedBlob],
    blob_drafts: &[mneme_store::SourceBlobDraft],
) -> Result<(), crate::CliError> {
    if !records.iter().any(has_verbatim_span) {
        return Ok(());
    }

    debug_assert_eq!(
        resolved_blobs.len(),
        blob_drafts.len(),
        "every staged blob draft must carry exactly one resolved origin"
    );
    let snapshot = workspace.snapshot().map_err(store_error)?;
    let source_digests = index_source_digests(snapshot.records.iter().chain(records));

    let staged_blobs: std::collections::BTreeMap<_, _> = resolved_blobs
        .iter()
        .zip(blob_drafts.iter())
        .map(|(resolved, draft)| (draft.digest(), (resolved, draft)))
        .collect();
    debug_assert!(
        staged_blobs.len() <= blob_drafts.len(),
        "distinct digests cannot exceed the staged draft count"
    );

    for record in records {
        let Some(span) = parse_verbatim_span(record)? else {
            continue;
        };
        let digest = source_digests.get(&span.source).ok_or_else(|| {
            crate::CliError::Message(format!(
                "verbatim span references unknown source-revision {}",
                span.source.to_hex()
            ))
        })?;
        verify_span_against_digest(workspace, *digest, span.range, span.quote, &staged_blobs)?;
    }
    Ok(())
}

fn span_source_field(kind: mneme_core::RecordKind) -> Option<&'static str> {
    if kind == mneme_core::RecordKind::Evidence {
        Some("source")
    } else if kind == mneme_core::RecordKind::DocumentAnchor {
        Some("source-revision")
    } else {
        None
    }
}

fn has_verbatim_span(record: &mneme_core::RecordEnvelope) -> bool {
    span_source_field(record.kind).is_some() && record.payload.get("span").is_some()
}

fn index_source_digests<'a>(
    records: impl Iterator<Item = &'a mneme_core::RecordEnvelope>,
) -> std::collections::BTreeMap<mneme_core::RecordId, mneme_core::ContentDigest> {
    records
        .filter_map(|record| {
            if record.kind != mneme_core::RecordKind::SourceRevision {
                return None;
            }
            let content = record.payload.get("content")?;
            let mneme_core::SourceContent::Retained(retained) =
                mneme_core::SourceContent::from_value(content, &mneme_core::Path::root()).ok()?
            else {
                return None;
            };
            Some((record.record_id, retained.digest()))
        })
        .collect()
}

struct VerbatimSpan<'a> {
    source: mneme_core::RecordId,
    range: mneme_core::SourceSpan,
    quote: Option<&'a str>,
}

fn parse_verbatim_span(
    record: &mneme_core::RecordEnvelope,
) -> Result<Option<VerbatimSpan<'_>>, crate::CliError> {
    let Some(field) = span_source_field(record.kind) else {
        return Ok(None);
    };
    let Some(span) = record.payload.get("span") else {
        return Ok(None);
    };
    let range = mneme_core::SourceSpan::from_value(span, &mneme_core::Path::root())
        .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?;
    let Some(source) = local_span_source(record.payload.get(field))? else {
        return Ok(None);
    };
    Ok(Some(VerbatimSpan {
        source,
        range,
        quote: verbatim_quote(&record.payload),
    }))
}

/// Optional verbatim quote carried by a span-bearing record.
fn verbatim_quote(payload: &mneme_core::Payload) -> Option<&str> {
    payload.get("quote").and_then(mneme_core::Value::as_string)
}

fn local_span_source(
    value: Option<&mneme_core::Value>,
) -> Result<Option<mneme_core::RecordId>, crate::CliError> {
    let Some(value) = value else {
        return Ok(None);
    };
    match mneme_core::Reference::from_value(value, &mneme_core::Path::root())
        .map_err(|diag| crate::CliError::Diagnostics(vec![diag]))?
    {
        mneme_core::Reference::Local { target, .. } => Ok(Some(target)),
        mneme_core::Reference::Pinned { .. }
        | mneme_core::Reference::External { .. }
        | mneme_core::Reference::Unresolved { .. } => Ok(None),
    }
}

fn verify_span_against_digest(
    workspace: &mneme_store::Workspace,
    digest: mneme_core::ContentDigest,
    span: mneme_core::SourceSpan,
    quote: Option<&str>,
    staged_blobs: &std::collections::BTreeMap<
        mneme_core::ContentDigest,
        (&ResolvedBlob, &mneme_store::SourceBlobDraft),
    >,
) -> Result<(), crate::CliError> {
    if let Some((resolved, draft)) = staged_blobs.get(&digest) {
        let len = draft.byte_length();
        if span.end() >= len {
            return Err(crate::CliError::Message(format!(
                "verbatim span {}..={} out of bounds for source length {len}",
                span.start(),
                span.end()
            )));
        }
        debug_assert!(span.end() < len);
        if let Some(expected_quote) = quote {
            // Exhaustive by design: a new blob origin must pick a quote
            // verification path; a wildcard here would silently skip it.
            match resolved {
                ResolvedBlob::Inline => verify_quote_slice(&draft.bytes, span, expected_quote)?,
                ResolvedBlob::FilePath(path) => {
                    verify_quote_from_file(path, span, expected_quote)?;
                }
            }
        }
        return Ok(());
    }

    let end_exclusive = span
        .end()
        .checked_add(1)
        .ok_or_else(|| crate::CliError::Message("verbatim span end overflow".to_owned()))?;
    let bytes = workspace
        .verify_span_range(digest, span.start()..end_exclusive)
        .map_err(|error| {
            crate::CliError::Message(format!(
                "verbatim span {}..={} verification failed: {error}",
                span.start(),
                span.end()
            ))
        })?;
    debug_assert!(
        !bytes.is_empty(),
        "a verified span range must return at least one source byte"
    );
    if let Some(expected_quote) = quote
        && bytes != expected_quote.as_bytes()
    {
        return Err(crate::CliError::Message(
            "verbatim quote does not match source bytes at span".to_owned(),
        ));
    }
    Ok(())
}

fn verify_quote_from_file(
    path: &std::path::Path,
    span: mneme_core::SourceSpan,
    expected_quote: &str,
) -> Result<(), crate::CliError> {
    let span_len = span
        .end()
        .checked_sub(span.start())
        .and_then(|delta| delta.checked_add(1))
        .ok_or_else(|| crate::CliError::Message("verbatim span length overflow".to_owned()))?;
    if span_len != expected_quote.len() as u64 {
        return Err(crate::CliError::Message(
            "verbatim quote does not match source bytes at span".to_owned(),
        ));
    }
    let mut file = open_regular_nofollow_nonblock(path)?;
    let metadata = file
        .metadata()
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", path.display())))?;
    if span.end() >= metadata.len() {
        return Err(crate::CliError::Message(format!(
            "verbatim span {}..={} out of bounds for source length {}",
            span.start(),
            span.end(),
            metadata.len()
        )));
    }
    debug_assert!(span.end() < metadata.len());
    let _ = file
        .seek(std::io::SeekFrom::Start(span.start()))
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", path.display())))?;
    let mut buf = vec![0_u8; expected_quote.len()];
    file.read_exact(&mut buf)
        .map_err(|error| crate::CliError::Message(format!("{}: {error}", path.display())))?;
    debug_assert_eq!(buf.len(), expected_quote.len());
    if buf.as_slice() != expected_quote.as_bytes() {
        return Err(crate::CliError::Message(
            "verbatim quote does not match source bytes at span".to_owned(),
        ));
    }
    Ok(())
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
) -> Result<Option<CursorState<String>>, crate::CliError> {
    let Some(bytes) = claim.load_progress().map_err(store_error)? else {
        return Ok(None);
    };
    let state = serde_json::from_slice(&bytes).map_err(|error| {
        crate::CliError::Message(format!("corrupt miner cursor state: {error}"))
    })?;
    Ok(Some(state))
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    match error {
        mneme_store::Failure::Validation(diagnostics) => crate::CliError::Diagnostics(diagnostics),
        other => crate::CliError::Message(other.to_string()),
    }
}
