//! CLI adapter for policy-tiered scope admission and cross-tier promotion
//! (`mneme scope-policy ...`, `#69`).
//!
//! All governance logic and serialization live in [`mneme_cli::scopepolicy`] so
//! CLI, stdio MCP (`mneme agent mcp`), and persistent daemon (`mnemed`) share
//! one deterministic, Lean-kernel-backed contract.

use mneme_cli::scopepolicy::{
    self, AdmitRequest, DEFAULT_ACTOR, DEFAULT_PROMOTION_POLICY, PromoteRequest, ScopePolicyError,
};

/// Policy-tiered scope admission and cross-tier promotion subcommands.
#[derive(clap::Subcommand)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Report the deterministic governance tier (`human-gated` vs `working-agent`) for a scope.
    Tier(TierArgs),
    /// Evaluate opt-in automated policy admission for a proposed assertion in a `working:`/`agent:` scope.
    Admit(AdmitArgs),
    /// Promote an assertion across scope tiers with an explicit human decision and erasure-clean ancestry.
    Promote(PromoteArgs),
}

#[derive(clap::Args)]
pub(crate) struct TierArgs {
    /// Scope label or name to classify (e.g. `task:working:dev`, `agent:bot`, `project:canonical`, `working:dev`, `canonical`).
    #[arg(long)]
    scope: String,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct AdmitArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Target scope (`class:local`, e.g. `task:working:dev`, `workspace:working:dev`, `agent:bot`).
    #[arg(long)]
    scope: String,
    /// Canonical lowercase 32-hex proposed assertion record ID.
    #[arg(long)]
    assertion: String,
    /// Positive (`> 0`) opt-in policy version bound to the attributed decision.
    #[arg(long)]
    policy_version: u32,
    /// Minimum independent root sources required (`0` disables root-count admission).
    #[arg(long, default_value_t = 0)]
    min_independent_roots: u32,
    /// Allow admission when produced by a verified deterministic extractor.
    #[arg(long)]
    allow_deterministic_extractor: bool,
    /// Allow admission when backed by an observed, verified tool outcome episode.
    #[arg(long)]
    allow_verified_tool_outcome: bool,
    /// Committing principal attributed on the policy decision.
    #[arg(long, default_value = DEFAULT_ACTOR)]
    actor: String,
    /// Optional human-readable rationale recorded on the policy decision.
    #[arg(long)]
    rationale: Option<String>,
    /// Optional explicit idempotency key for the admission commit.
    #[arg(long)]
    idempotency_key: Option<String>,
    /// Emit structured JSON output.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct PromoteArgs {
    /// Workspace root directory.
    #[arg(long)]
    workspace: std::path::PathBuf,
    /// Source scope (`class:local`) holding the assertion to promote.
    #[arg(long)]
    source_scope: String,
    /// Target scope (`class:local`) receiving the promoted assertion.
    #[arg(long)]
    target_scope: String,
    /// Canonical lowercase 32-hex source assertion record ID.
    #[arg(long)]
    assertion: String,
    /// Explicit human actor authorizing the promotion.
    #[arg(long)]
    actor: String,
    /// Explicit human rationale recorded on the acceptance decision.
    #[arg(long)]
    rationale: String,
    /// Governance policy label naming the human review policy.
    #[arg(long, default_value = DEFAULT_PROMOTION_POLICY)]
    policy: String,
    /// Optional explicit idempotency key for the promotion commit.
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

/// Dispatch one `mneme scope-policy` subcommand.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Tier(args) => run_tier(args),
        Command::Admit(args) => run_admit(args),
        Command::Promote(args) => run_promote(args),
    }
}

fn run_tier(args: TierArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let output = scopepolicy::classify_scope_name(&args.scope).map_err(policy_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&scopepolicy::tier_json(&output))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "scope={} tier={}\n",
                output.scope,
                scopepolicy::scope_tier_name(output.tier)
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_admit(args: AdmitArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let assertion_id = crate::parse_record_id(&args.assertion)?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let output = scopepolicy::admit_assertion_by_policy(
        &mut workspace,
        &AdmitRequest {
            scope,
            assertion_id,
            policy_version: args.policy_version,
            min_independent_roots: args.min_independent_roots,
            allow_deterministic_extractor: args.allow_deterministic_extractor,
            allow_verified_tool_outcome: args.allow_verified_tool_outcome,
            actor: args.actor,
            rationale: args.rationale,
            idempotency_key: args.idempotency_key,
        },
    )
    .map_err(policy_error)?;
    let is_admitted = output.is_admitted();
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&scopepolicy::admit_json(&output))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "assertion={} scope={} outcome={} admitted={}\n",
                output.assertion_id.to_hex(),
                output.scope,
                scopepolicy::admission_outcome_name(output.report.outcome),
                is_admitted,
            ))?;
        }
    }
    if is_admitted {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::from(1))
    }
}

fn run_promote(args: PromoteArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let source_scope = crate::parse_scope_id(&args.source_scope)?;
    let target_scope = crate::parse_scope_id(&args.target_scope)?;
    let assertion_id = crate::parse_record_id(&args.assertion)?;
    let mut workspace = crate::open_workspace(&args.workspace)?;
    let output = scopepolicy::promote_claim(
        &mut workspace,
        &PromoteRequest {
            source_scope,
            target_scope,
            assertion_id,
            actor: args.actor,
            rationale: args.rationale,
            policy: args.policy,
            idempotency_key: args.idempotency_key,
        },
    )
    .map_err(policy_error)?;
    match OutputFormat::from_flag(args.json) {
        OutputFormat::Json => crate::print_json(&scopepolicy::promote_json(&output))?,
        OutputFormat::Human => {
            crate::write_stdout(&format!(
                "promoted {} ({}) -> {} ({}) target={} decision={} rev={}\n",
                output.source_assertion_id.to_hex(),
                output.source_scope,
                output.target_assertion_id.to_hex(),
                output.target_scope,
                output.target_assertion_id.to_hex(),
                output.decision_id.to_hex(),
                output.workspace_revision.to_hex(),
            ))?;
        }
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn policy_error(error: ScopePolicyError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
