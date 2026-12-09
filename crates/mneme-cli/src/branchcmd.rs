//! CLI adapter for copy-on-write epistemic memory branches (`mneme branch ...`).
//!
//! All branch logic and serialization live in [`mneme_cli::branches`] so CLI,
//! stdio MCP (`mneme agent mcp`), and persistent daemon (`mnemed`) share one
//! deterministic, erasure-fenced contract.

use mneme_cli::branches::{
    self, AbortRequest, CreateRequest, DEFAULT_ACTOR, DEFAULT_DIFF_LIMIT, DEFAULT_LIST_LIMIT,
    DiffRequest, IncludeClosed, InspectRequest, ListRequest, RebaseRequest,
    merge::{MergeOutcomeReport, MergeRequest, merge_branch, merge_json},
};

/// Copy-on-write epistemic memory branch subcommands.
#[derive(clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Create an O(1) copy-on-write memory branch anchored at current head (or `--base`).
    Create(CreateArgs),
    /// List memory branches in a workspace.
    List(ListArgs),
    /// Inspect one branch's metadata, snapshot summary, diff counts, and conflicts.
    Inspect(InspectArgs),
    /// Show typed Memory PR diff (additions, modifications, retractions, conflicts, blast radius).
    Diff(DiffArgs),
    /// Advance a conflict-free open branch's anchor to parent head (fail-closed on conflicts).
    Rebase(RebaseArgs),
    /// Merge an open branch into parent fail-closed (never silent LWW).
    Merge(MergeArgs),
    /// Abort and delete an open branch without touching parent blobs or sibling branches.
    Abort(AbortArgs),
}

#[derive(clap::Args)]
pub(crate) struct CreateArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Scope bound to the branch (`class:local`).
    #[arg(long)]
    scope: String,
    /// Unique branch name.
    #[arg(long)]
    name: String,
    /// Optional 32-hex base workspace revision (defaults to current head).
    #[arg(long)]
    base: Option<String>,
    /// Actor attribution recorded with the branch creation output.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Optional human-readable purpose for this branch.
    #[arg(long)]
    purpose: Option<String>,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct ListArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Filter branches to one scope (`class:local`).
    #[arg(long)]
    scope: Option<String>,
    /// Include already-merged branches in addition to open branches.
    #[arg(long)]
    include_closed: bool,
    /// Maximum number of branches to return (1..=256).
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
    /// Branch 32-hex ID or exact branch name.
    #[arg(long)]
    branch: String,
    /// Optional scope (`class:local`) to disambiguate same-named branches across scopes.
    #[arg(long)]
    scope: Option<String>,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct DiffArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Branch 32-hex ID or exact branch name.
    #[arg(long)]
    branch: String,
    /// Optional scope (`class:local`) to disambiguate same-named branches across scopes.
    #[arg(long)]
    scope: Option<String>,
    /// Maximum records emitted per diff section (1..=256).
    #[arg(long, default_value_t = DEFAULT_DIFF_LIMIT)]
    max_entries: u32,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct RebaseArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Branch 32-hex ID or exact branch name.
    #[arg(long)]
    branch: String,
    /// Optional scope (`class:local`) to disambiguate same-named branches across scopes.
    #[arg(long)]
    scope: Option<String>,
    /// Actor attribution.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct MergeArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Branch 32-hex ID or exact branch name.
    #[arg(long)]
    branch: String,
    /// Optional scope (`class:local`) to disambiguate same-named branches across scopes.
    #[arg(long)]
    scope: Option<String>,
    /// Actor attribution recorded on the merge commit.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Explicit per-conflict resolution as `<conflict-id>=<keep-parent|take-branch|mark-disputed>`.
    #[arg(long = "resolution", value_name = "CONFLICT_ID=ACTION")]
    resolutions: Vec<String>,
    /// Optional explicit idempotency key for the merge commit.
    #[arg(long)]
    idempotency_key: Option<String>,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct AbortArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Branch 32-hex ID or exact branch name.
    #[arg(long)]
    branch: String,
    /// Optional scope (`class:local`) to disambiguate same-named branches across scopes.
    #[arg(long)]
    scope: Option<String>,
    /// Actor attribution.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Optional reason for aborting the branch.
    #[arg(long)]
    reason: Option<String>,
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

/// Dispatch one `mneme branch` subcommand.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Create(args) => run_create(args),
        Command::List(args) => run_list(args),
        Command::Inspect(args) => run_inspect(args),
        Command::Diff(args) => run_diff(args),
        Command::Rebase(args) => run_rebase(args),
        Command::Merge(args) => run_merge(args),
        Command::Abort(args) => run_abort(args),
    }
}

fn run_create(args: CreateArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let base_revision = args
        .base
        .as_deref()
        .map(|hex| {
            mneme_core::WorkspaceRevisionId::from_hex(hex)
                .map_err(|msg| crate::CliError::Message(msg.to_owned()))
        })
        .transpose()?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let created = branches::create_branch(
        &mut workspace,
        &CreateRequest {
            scope,
            name: args.name,
            base_revision,
            actor: args.actor,
            purpose: args.purpose,
        },
    )
    .map_err(branch_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&branches::create_json(&created))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "created branch {} ({}) scope={} base={} gen={}\n",
                created.branch.name,
                created.branch.branch_id.to_hex(),
                created.branch.scope,
                created.branch.base_revision.to_hex(),
                created.branch.base_eligibility_generation,
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_list(args: ListArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let include_closed = if args.include_closed {
        IncludeClosed::All
    } else {
        IncludeClosed::OpenOnly
    };
    let workspace = open_read_only(&args.workspace)?;
    let listed = branches::list_branches(
        &workspace,
        &ListRequest {
            scope,
            include_closed,
            limit: args.limit,
        },
    )
    .map_err(branch_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&branches::list_json(&listed))?,
        OutputFormat::Human => {
            if listed.branches.is_empty() {
                crate::write_stdout("no branches\n")?;
            } else {
                for branch in &listed.branches {
                    crate::write_stdout(&format!(
                        "{}  {}  scope={}  state={}  head_seq={}  base={}\n",
                        branch.branch_id.to_hex(),
                        branch.name,
                        branch.scope,
                        branch.state.as_str(),
                        branch.head_sequence,
                        branch.base_revision.to_hex(),
                    ))?;
                }
                if listed.truncated {
                    crate::write_stdout(&format!(
                        "... truncated ({} of {} shown)\n",
                        listed.branches.len(),
                        listed.total_count
                    ))?;
                }
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_inspect(args: InspectArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let expected_scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let workspace = open_read_only(&args.workspace)?;
    let inspected = branches::inspect_branch(
        &workspace,
        &InspectRequest {
            selector: args.branch,
            expected_scope,
        },
    )
    .map_err(branch_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&branches::inspect_json(&inspected))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "branch {} ({}) scope={} state={} head_seq={} gen={} records={} suppressed={} diff=+{}/~{}/-{} conflicts={} erasure_violations={} blast_radius={}\n",
                inspected.branch.name,
                inspected.branch.branch_id.to_hex(),
                inspected.branch.scope,
                inspected.branch.state.as_str(),
                inspected.branch.head_sequence,
                inspected.eligibility_generation,
                inspected.snapshot_record_count,
                inspected.suppressed_branch_record_count,
                inspected.added_count,
                inspected.updated_count,
                inspected.retracted_count,
                inspected.conflict_count,
                inspected.has_erasure_violations,
                inspected.blast_radius_count,
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_diff(args: DiffArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let expected_scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let workspace = open_read_only(&args.workspace)?;
    let diffed = branches::diff_branch(
        &workspace,
        &DiffRequest {
            selector: args.branch,
            expected_scope,
            max_entries: args.max_entries,
        },
    )
    .map_err(branch_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&branches::diff_json(&diffed))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "diff branch {} ({}) base={} gen={} suppressed={} added={} updated={} retracted={} conflicts={}\n",
                diffed.branch.name,
                diffed.branch.branch_id.to_hex(),
                diffed.diff.base_revision.to_hex(),
                diffed.diff.eligibility_generation,
                diffed.suppressed_branch_record_count,
                diffed.diff.added.len(),
                diffed.diff.updated.len(),
                diffed.diff.retracted.len(),
                diffed.conflicts.conflicts.len(),
            ))?;
            for conflict in &diffed.conflicts.conflicts {
                crate::write_stdout(&format!(
                    "  conflict {}: {}\n",
                    branches::conflict_id(conflict),
                    describe_conflict(conflict),
                ))?;
            }
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_rebase(args: RebaseArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let expected_scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let rebased = branches::rebase_branch(
        &mut workspace,
        &RebaseRequest {
            selector: args.branch,
            expected_scope,
            actor: args.actor,
        },
    )
    .map_err(branch_error)?;
    let is_rebased = rebased.outcome.is_rebased();
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&branches::rebase_json(&rebased))?,
        OutputFormat::Human => match &rebased.outcome {
            mneme_store::RebaseOutcome::Rebased {
                branch,
                previous_base_revision,
                ..
            } => {
                crate::write_stdout(&format!(
                    "rebased branch {} ({}) {} -> {}\n",
                    branch.name,
                    branch.branch_id.to_hex(),
                    previous_base_revision.to_hex(),
                    branch.base_revision.to_hex(),
                ))?;
            }
            mneme_store::RebaseOutcome::Conflicted(report) => {
                crate::write_stdout(&format!(
                    "rebase refused for branch {} ({}): {} conflict(s)\n",
                    rebased.branch_name,
                    rebased.branch_id.to_hex(),
                    report.conflicts.len(),
                ))?;
                for conflict in &report.conflicts {
                    crate::write_stdout(&format!(
                        "  conflict {}: {}\n",
                        branches::conflict_id(conflict),
                        describe_conflict(conflict),
                    ))?;
                }
            }
        },
    }
    if is_rebased {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::from(1))
    }
}

fn run_merge(args: MergeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let mut resolutions = std::collections::BTreeMap::new();
    for spec in &args.resolutions {
        let (id, action) =
            branches::parse_resolution_spec(spec).map_err(crate::CliError::Message)?;
        if resolutions.insert(id.clone(), action).is_some() {
            return Err(crate::CliError::Message(format!(
                "duplicate --resolution for conflict id {id:?}"
            )));
        }
    }
    let expected_scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let outcome = merge_branch(
        &mut workspace,
        &MergeRequest {
            selector: args.branch,
            expected_scope,
            actor: args.actor,
            idempotency_key: args.idempotency_key,
            resolutions,
        },
    )
    .map_err(branch_error)?;
    let is_merged = outcome.is_merged();
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&merge_json(&outcome))?,
        OutputFormat::Human => match &outcome {
            MergeOutcomeReport::Merged(success) => {
                crate::write_stdout(&format!(
                    "merged branch {} ({}) rev={} seq={} records={} policy={} disputed={}\n",
                    success.branch_name,
                    success.branch_id.to_hex(),
                    success.revision.to_hex(),
                    success.sequence,
                    success.merged_record_count,
                    success.policy,
                    success.disputed_pairs.len(),
                ))?;
            }
            MergeOutcomeReport::Conflicted(conflict) => {
                crate::write_stdout(&format!(
                    "merge refused for branch {} ({}): {} conflict(s), erasure_blocked={}\n",
                    conflict.branch.name,
                    conflict.branch.branch_id.to_hex(),
                    conflict.report.conflicts.len(),
                    conflict.erasure_blocked,
                ))?;
                for item in &conflict.report.conflicts {
                    crate::write_stdout(&format!(
                        "  conflict {}: {}\n",
                        branches::conflict_id(item),
                        describe_conflict(item),
                    ))?;
                }
            }
        },
    }
    if is_merged {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::from(1))
    }
}

fn run_abort(args: AbortArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let expected_scope = args
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let aborted = branches::abort_branch(
        &mut workspace,
        &AbortRequest {
            selector: args.branch,
            expected_scope,
            actor: args.actor,
            reason: args.reason,
        },
    )
    .map_err(branch_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&branches::abort_json(&aborted))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "aborted branch {} ({}) scope={}\n",
                aborted.branch.name,
                aborted.branch.branch_id.to_hex(),
                aborted.branch.scope,
            ))?;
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

fn branch_error(error: branches::BranchError) -> crate::CliError {
    match error {
        branches::BranchError::Store(mneme_store::Failure::Validation(diagnostics)) => {
            crate::CliError::Diagnostics(diagnostics)
        }
        other => crate::CliError::Message(other.to_string()),
    }
}

fn describe_conflict(conflict: &mneme_store::BranchConflict) -> String {
    match conflict {
        mneme_store::BranchConflict::StaleBase {
            base_sequence,
            current_sequence,
            ..
        } => format!("stale-base (base_seq={base_sequence} current_seq={current_sequence})"),
        mneme_store::BranchConflict::BarrierAdvanced {
            base_generation,
            current_generation,
        } => format!(
            "barrier-advanced (base_gen={base_generation} current_gen={current_generation})"
        ),
        mneme_store::BranchConflict::CompetingAssertion {
            subject,
            predicate,
            parent_record_id,
            branch_record_id,
            ..
        } => format!(
            "competing-assertion subject={} predicate={} parent={} branch={}",
            subject.to_hex(),
            predicate,
            parent_record_id.to_hex(),
            branch_record_id.to_hex(),
        ),
        mneme_store::BranchConflict::ConcurrentRecordEdit {
            record_id, kind, ..
        } => format!(
            "concurrent-record-edit record={} kind={}",
            record_id.to_hex(),
            kind.symbol()
        ),
        mneme_store::BranchConflict::SuppressedRecord {
            record_id, reason, ..
        } => format!("suppressed-record record={} ({reason})", record_id.to_hex()),
        mneme_store::BranchConflict::InvalidatedReference {
            branch_record_id,
            referenced_record_id,
            field,
            reason,
            ..
        } => format!(
            "invalidated-reference branch_record={} field={field} target={} ({reason})",
            branch_record_id.to_hex(),
            referenced_record_id.to_hex()
        ),
    }
}
