//! CLI adapter for versioned procedural playbooks (`mneme playbook ...`).
//!
//! All playbook logic and serialization live in [`mneme_cli::playbooks`] so CLI,
//! stdio MCP (`mneme agent mcp`), and persistent daemon (`mnemed`) share one
//! deterministic, scope-isolated contract.

use mneme_cli::playbooks::{
    self, CreateRequest, DEFAULT_ACTOR, DEFAULT_LIST_LIMIT, IncludeHistory, IncludeInactive,
    InspectRequest, ListRequest, RetractRequest, ReverifyRequest,
};

/// Procedural playbook subcommands.
#[derive(clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Create a versioned procedural playbook with optional pinned same-scope dependencies.
    Create(CreateArgs),
    /// List procedural playbooks in one scope with live eligibility.
    List(ListArgs),
    /// Inspect one procedural playbook, live eligibility, and optional revision history.
    Inspect(InspectArgs),
    /// Re-verify a playbook into its next monotonic version while preserving prior history.
    Reverify(ReverifyArgs),
    /// Retract a procedural playbook while preserving prior versions in history.
    Retract(RetractArgs),
}

#[derive(clap::Args)]
pub(crate) struct CreateArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope bound to the playbook (`class:local`).
    #[arg(long)]
    scope: String,
    /// Human-readable playbook title.
    #[arg(long)]
    title: String,
    /// Actor attribution recorded on the commit.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Trigger tag (repeatable; supports `entity:<hex>`, `predicate:<name>`, `file:<tag>`, or plain tag).
    #[arg(long = "trigger-tag", value_name = "TAG")]
    trigger_tags: Vec<String>,
    /// Precondition text (repeatable).
    #[arg(long = "precondition", value_name = "TEXT")]
    preconditions: Vec<String>,
    /// Ordered execution step instruction (repeatable; at least one required).
    #[arg(long = "step", value_name = "TEXT", required = true)]
    steps: Vec<String>,
    /// Same-scope record ID to pin to its live revision and payload digest (repeatable).
    #[arg(long = "pin-dependency", value_name = "RECORD_ID")]
    pin_dependencies: Vec<String>,
    /// Same-scope outcome evidence record ID (repeatable).
    #[arg(long = "outcome-evidence", value_name = "RECORD_ID")]
    outcome_evidence: Vec<String>,
    /// Optional explicit idempotency key for the commit.
    #[arg(long)]
    idempotency_key: Option<String>,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct ListArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope to inspect (`class:local`).
    #[arg(long)]
    scope: String,
    /// Include `NeedsReverification`, `Superseded`, and `Retracted` playbooks.
    #[arg(long)]
    include_inactive: bool,
    /// Maximum number of playbooks to return (1..=256).
    #[arg(long, default_value_t = DEFAULT_LIST_LIMIT)]
    limit: u32,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct InspectArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope bound to the playbook (`class:local`).
    #[arg(long)]
    scope: String,
    /// 32-hex playbook record ID.
    #[arg(long)]
    playbook: String,
    /// Include retained prior revisions in ascending version order.
    #[arg(long)]
    history: bool,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct ReverifyArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope bound to the playbook (`class:local`).
    #[arg(long)]
    scope: String,
    /// 32-hex playbook record ID.
    #[arg(long)]
    playbook: String,
    /// Actor attribution recorded on the commit.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Replacement same-scope dependency record IDs to pin (when omitted, existing pinned dependencies are re-pinned to live revisions).
    #[arg(long = "pin-dependency", value_name = "RECORD_ID")]
    pin_dependencies: Vec<String>,
    /// Explicitly clear all pinned dependencies instead of re-pinning prior ones.
    #[arg(long, conflicts_with = "pin_dependencies")]
    clear_dependencies: bool,
    /// Replacement same-scope outcome evidence record IDs (when omitted, existing outcome evidence is preserved).
    #[arg(long = "outcome-evidence", value_name = "RECORD_ID")]
    outcome_evidence: Vec<String>,
    /// Explicitly clear all outcome evidence instead of preserving prior ones.
    #[arg(long, conflicts_with = "outcome_evidence")]
    clear_outcome_evidence: bool,
    /// Optional explicit idempotency key for the commit.
    #[arg(long)]
    idempotency_key: Option<String>,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct RetractArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope bound to the playbook (`class:local`).
    #[arg(long)]
    scope: String,
    /// 32-hex playbook record ID.
    #[arg(long)]
    playbook: String,
    /// Actor attribution recorded on the commit.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Optional human-readable reason for retracting the playbook.
    #[arg(long)]
    reason: Option<String>,
    /// Optional explicit idempotency key for the commit.
    #[arg(long)]
    idempotency_key: Option<String>,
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

/// Dispatch one `mneme playbook` subcommand.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Create(args) => run_create(args),
        Command::List(args) => run_list(args),
        Command::Inspect(args) => run_inspect(args),
        Command::Reverify(args) => run_reverify(args),
        Command::Retract(args) => run_retract(args),
    }
}

fn run_create(args: CreateArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let pin_dependencies = parse_record_ids(&args.pin_dependencies)?;
    let outcome_evidence = parse_record_ids(&args.outcome_evidence)?;
    let steps: Vec<mneme_memory::PlaybookStep> = args
        .steps
        .into_iter()
        .map(|instruction| mneme_memory::PlaybookStep {
            instruction,
            verification: None,
        })
        .collect();
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let created = playbooks::create_playbook(
        &mut workspace,
        &CreateRequest {
            scope,
            title: args.title,
            actor: args.actor,
            trigger_tags: args.trigger_tags,
            preconditions: args.preconditions,
            steps,
            pin_dependencies,
            outcome_evidence,
            idempotency_key: args.idempotency_key,
        },
    )
    .map_err(playbook_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&playbooks::create_json(&created))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "created playbook {} v{} ({}) scope={} eligibility={} rev={}\n",
                created.view.playbook.playbook_id.to_hex(),
                created.view.playbook.version,
                created.view.playbook.title,
                created.view.playbook.record.scope,
                created.view.eligibility.name(),
                created.workspace_revision.to_hex(),
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_list(args: ListArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let include_inactive = if args.include_inactive {
        IncludeInactive::All
    } else {
        IncludeInactive::ActiveOnly
    };
    let mut workspace = open_read_only(&args.workspace)?;
    let listed = playbooks::list_playbooks(
        &mut workspace,
        &ListRequest {
            scope,
            include_inactive,
            limit: args.limit,
        },
    )
    .map_err(playbook_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&playbooks::list_json(&listed))?,
        OutputFormat::Human => {
            if listed.playbooks.is_empty() {
                crate::write_stdout("no playbooks\n")?;
            } else {
                for view in &listed.playbooks {
                    crate::write_stdout(&format!(
                        "{}  v{}  eligibility={}  lifecycle={}  deps={}  {}\n",
                        view.playbook.playbook_id.to_hex(),
                        view.playbook.version,
                        view.eligibility.name(),
                        view.playbook.lifecycle.symbol(),
                        view.playbook.pinned_dependencies.len(),
                        view.playbook.title,
                    ))?;
                }
                if listed.truncated {
                    crate::write_stdout(&format!(
                        "... truncated ({} of {} shown)\n",
                        listed.playbooks.len(),
                        listed.total_count
                    ))?;
                }
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_inspect(args: InspectArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let playbook_id = crate::parse_record_id(&args.playbook)?;
    let include_history = if args.history {
        IncludeHistory::Yes
    } else {
        IncludeHistory::No
    };
    let mut workspace = open_read_only(&args.workspace)?;
    let inspected = playbooks::inspect_playbook(
        &mut workspace,
        &InspectRequest {
            scope,
            playbook_id,
            include_history,
        },
    )
    .map_err(playbook_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&playbooks::inspect_json(&inspected))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "playbook {} v{} ({}) scope={} lifecycle={} eligibility={} deps={} steps={}\n",
                inspected.view.playbook.playbook_id.to_hex(),
                inspected.view.playbook.version,
                inspected.view.playbook.title,
                inspected.view.playbook.record.scope,
                inspected.view.playbook.lifecycle.symbol(),
                inspected.view.eligibility.name(),
                inspected.view.playbook.pinned_dependencies.len(),
                inspected.view.playbook.steps.len(),
            ))?;
            if let mneme_memory::PlaybookEligibility::NeedsReverification { reasons } =
                &inspected.view.eligibility
            {
                for reason in reasons {
                    crate::write_stdout(&format!("  invalidation: {}\n", describe_reason(reason)))?;
                }
            }
            if !inspected.history.is_empty() {
                for entry in &inspected.history {
                    crate::write_stdout(&format!(
                        "  history v{} rev={} lifecycle={} deps={}\n",
                        entry.version,
                        entry.record.revision_id.to_hex(),
                        entry.lifecycle.symbol(),
                        entry.pinned_dependencies.len(),
                    ))?;
                }
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_reverify(args: ReverifyArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let playbook_id = crate::parse_record_id(&args.playbook)?;
    let pin_dependencies = if args.clear_dependencies {
        Some(Vec::new())
    } else if args.pin_dependencies.is_empty() {
        None
    } else {
        Some(parse_record_ids(&args.pin_dependencies)?)
    };
    let outcome_evidence = if args.clear_outcome_evidence {
        Some(Vec::new())
    } else if args.outcome_evidence.is_empty() {
        None
    } else {
        Some(parse_record_ids(&args.outcome_evidence)?)
    };
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let reverified = playbooks::reverify_playbook(
        &mut workspace,
        &ReverifyRequest {
            scope,
            playbook_id,
            actor: args.actor,
            pin_dependencies,
            outcome_evidence,
            title: None,
            trigger_tags: None,
            preconditions: None,
            steps: None,
            idempotency_key: args.idempotency_key,
        },
    )
    .map_err(playbook_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&playbooks::reverify_json(&reverified))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "reverified playbook {} v{} -> v{} scope={} eligibility={} rev={}\n",
                reverified.view.playbook.playbook_id.to_hex(),
                reverified.previous_version,
                reverified.view.playbook.version,
                reverified.view.playbook.record.scope,
                reverified.view.eligibility.name(),
                reverified.workspace_revision.to_hex(),
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_retract(args: RetractArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let playbook_id = crate::parse_record_id(&args.playbook)?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let retracted = playbooks::retract_playbook(
        &mut workspace,
        &RetractRequest {
            scope,
            playbook_id,
            actor: args.actor,
            reason: args.reason,
            idempotency_key: args.idempotency_key,
        },
    )
    .map_err(playbook_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&playbooks::retract_json(&retracted))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "retracted playbook {} v{} -> v{} scope={} eligibility={} rev={}\n",
                retracted.view.playbook.playbook_id.to_hex(),
                retracted.previous_version,
                retracted.view.playbook.version,
                retracted.view.playbook.record.scope,
                retracted.view.eligibility.name(),
                retracted.workspace_revision.to_hex(),
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn parse_record_ids(values: &[String]) -> Result<Vec<mneme_core::RecordId>, crate::CliError> {
    let mut ids = Vec::with_capacity(values.len());
    for raw in values {
        ids.push(crate::parse_record_id(raw.trim())?);
    }
    Ok(ids)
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

fn playbook_error(error: playbooks::PlaybookError) -> crate::CliError {
    match error {
        playbooks::PlaybookError::Store(mneme_store::Failure::Validation(diagnostics)) => {
            crate::CliError::Diagnostics(diagnostics)
        }
        other => crate::CliError::Message(other.to_string()),
    }
}

fn describe_reason(reason: &mneme_memory::InvalidationReason) -> String {
    match reason {
        mneme_memory::InvalidationReason::DependencyRevisionChanged {
            record_id,
            actual_revision,
            ..
        } => format!(
            "dependency-revision-changed record={} actual_rev={}",
            record_id.to_hex(),
            actual_revision.to_hex()
        ),
        mneme_memory::InvalidationReason::DependencyRetracted { record_id } => {
            format!("dependency-retracted record={}", record_id.to_hex())
        }
        mneme_memory::InvalidationReason::DependencyErased { record_id } => {
            format!("dependency-erased record={}", record_id.to_hex())
        }
        mneme_memory::InvalidationReason::OutcomeEvidenceLost { record_id } => {
            format!("outcome-evidence-lost record={}", record_id.to_hex())
        }
    }
}
