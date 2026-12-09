//! CLI adapter for prospective memory DBSP watches (`mneme watch ...`).
//!
//! All watch evaluation and serialization live in [`mneme_cli::watches`] so CLI,
//! stdio MCP (`mneme agent mcp`), and persistent daemon (`mnemed`) share one
//! deterministic, scope-isolated, erasure-fenced contract.

use mneme_cli::watches::{
    self, DEFAULT_MAX_DELTA_TUPLES, DEFAULT_MAX_FUEL, DEFAULT_MAX_ROWS, EntityFilter, PollRequest,
    WatchKind,
};

/// Prospective memory DBSP watch subcommands.
#[derive(clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Evaluate bounded, scope-isolated watch deltas from `--since-revision` (or baseline) to head.
    Poll(PollArgs),
}

#[derive(Clone, Copy, clap::ValueEnum)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum WatchKindArg {
    /// Watch playbooks transitioning to `needs-reverification` (`stale_playbook`).
    PlaybookInvalidation,
    /// Watch epistemic conflicts across accepted assertions and denials (`epistemic_conflict`).
    Conflict,
    /// Watch entity touches by record ID, entity type, or all entities (`watched_entity`).
    EntityTouch,
}

impl WatchKindArg {
    const fn into_kind(self) -> WatchKind {
        match self {
            WatchKindArg::PlaybookInvalidation => WatchKind::PlaybookInvalidation,
            WatchKindArg::Conflict => WatchKind::Conflict,
            WatchKindArg::EntityTouch => WatchKind::EntityTouch,
        }
    }
}

#[derive(clap::Args)]
pub(crate) struct PollArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope isolated for this watch (`class:local`).
    #[arg(long)]
    scope: String,
    /// Built-in prospective memory watch bundle kind.
    #[arg(long, value_enum)]
    kind: WatchKindArg,
    /// Optional 32-hex baseline workspace revision cursor (defaults to workspace genesis).
    #[arg(long)]
    since_revision: Option<String>,
    /// Optional 32-hex entity RecordId or entity-type symbol (only valid for `--kind entity-touch`).
    #[arg(long)]
    entity: Option<String>,
    /// Maximum materialized rows allowed in the standing view.
    #[arg(long, default_value_t = DEFAULT_MAX_ROWS)]
    max_rows: u64,
    /// Maximum Datalog fuel charged per advancement step.
    #[arg(long, default_value_t = DEFAULT_MAX_FUEL)]
    max_fuel: u64,
    /// Maximum delta tuples emitted per notification.
    #[arg(long, default_value_t = DEFAULT_MAX_DELTA_TUPLES)]
    max_delta_tuples: u32,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

/// Output rendering format selected by `--json`.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum OutputFormat {
    Human,
    Json,
}

impl OutputFormat {
    const fn from_flag(is_json: bool) -> Self {
        if is_json {
            OutputFormat::Json
        } else {
            OutputFormat::Human
        }
    }
}

/// Dispatch one `mneme watch` subcommand.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Poll(args) => run_poll(args),
    }
}

fn run_poll(args: PollArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let since_revision = args
        .since_revision
        .as_deref()
        .map(|hex| {
            mneme_core::WorkspaceRevisionId::from_hex(hex.trim())
                .map_err(|msg| crate::CliError::Message(msg.to_owned()))
        })
        .transpose()?;
    let entity_filter = EntityFilter::parse(args.entity.as_deref()).map_err(watch_error)?;
    let mut workspace = open_read_only(&args.workspace)?;
    let output = watches::poll_watch(
        &mut workspace,
        &PollRequest {
            scope,
            kind: args.kind.into_kind(),
            since_revision,
            entity_filter,
            max_rows: args.max_rows,
            max_fuel: args.max_fuel,
            max_delta_tuples: args.max_delta_tuples,
        },
    )
    .map_err(watch_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&watches::poll_json(&output))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "watch kind={} scope={} cursor={} gen={} notifications={}\n",
                output.kind.as_str(),
                output.scope,
                output.cursor_revision.to_hex(),
                output.erasure_generation,
                output.notifications.len(),
            ))?;
            for notif in &output.notifications {
                crate::write_stdout(&format!(
                    "  relation={} added={} removed={} erasure_fenced={} fenced_retractions={} truncated={}\n",
                    notif.target_relation,
                    notif.delta.added.len(),
                    notif.delta.removed.len(),
                    notif.delta.erasure_fenced,
                    notif.delta.fenced_retractions,
                    notif.delta.truncated,
                ))?;
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn open_read_only(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config()).map_err(|error| {
        match error {
            mneme_store::Failure::Validation(diagnostics) => {
                crate::CliError::Diagnostics(diagnostics)
            }
            other => crate::CliError::Message(other.to_string()),
        }
    })
}

fn watch_error(error: watches::WatchError) -> crate::CliError {
    match error {
        watches::WatchError::Store(mneme_store::Failure::Validation(diagnostics)) => {
            crate::CliError::Diagnostics(diagnostics)
        }
        other => crate::CliError::Message(other.to_string()),
    }
}
