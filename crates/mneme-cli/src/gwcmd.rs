//! CLI adapter for Mneme's bounded Global-Workspace read port and provisional
//! consolidation write/review port (`OnixResearch/mneme#83`).

use mneme_cli::globalworkspace;

/// CLI options for `mneme memory workspace-query`.
#[derive(Debug, clap::Args)]
pub(crate) struct WorkspaceQueryOptions {
    /// Epistemic query text.
    #[arg(long)]
    pub(crate) query: String,
    /// Optional operational scope (`<class>:<local>`). Omit to query all non-hypothetical scopes.
    #[arg(long)]
    pub(crate) scope: Option<String>,
    /// Optional point-in-time RFC 3339 instant; defaults to current UTC time.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Hard maximum number of active claims returned.
    #[arg(long, default_value_t = 8)]
    pub(crate) max_items: u64,
    /// Hard maximum serialized JSON byte size emitted on stdout.
    #[arg(long, default_value_t = 4096)]
    pub(crate) max_bytes: u64,
    /// Include explicitly disputed claims alongside accepted beliefs.
    #[arg(long)]
    pub(crate) include_disputed: bool,
    /// Querying actor identity recorded in recall metadata.
    #[arg(long, default_value = "workspace-loop")]
    pub(crate) actor: String,
}

/// CLI options for `mneme memory propose-consolidation`.
#[derive(Debug, clap::Args)]
pub(crate) struct ProposeConsolidationOptions {
    /// JSON proposal file path, or `-` to read from stdin.
    #[arg(long)]
    pub(crate) input: Option<String>,
    /// Proposer actor identity.
    #[arg(long, default_value = "fast-loop-proposer")]
    pub(crate) actor: String,
    /// Optional explicit idempotency key.
    #[arg(long)]
    pub(crate) idempotency_key: Option<String>,
    /// Optional RFC 3339 timestamp used when the proposal omits `valid_from`.
    #[arg(long)]
    pub(crate) at: Option<String>,
}

/// Review action for `mneme memory review-consolidation`.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum ReviewActionArg {
    Validate,
    Promote,
    Reject,
}

impl ReviewActionArg {
    fn into_action(self) -> globalworkspace::ReviewAction {
        match self {
            ReviewActionArg::Validate => globalworkspace::ReviewAction::Validate,
            ReviewActionArg::Promote => globalworkspace::ReviewAction::Promote,
            ReviewActionArg::Reject => globalworkspace::ReviewAction::Reject,
        }
    }
}

/// CLI options for `mneme memory review-consolidation`.
#[derive(Debug, clap::Args)]
pub(crate) struct ReviewConsolidationOptions {
    /// Proposal assertion record ID (32-hex).
    #[arg(long)]
    pub(crate) proposal: String,
    /// Lifecycle review action: validate (read-only), promote, or reject.
    #[arg(long, value_enum)]
    pub(crate) action: ReviewActionArg,
    /// Reviewing human/policy actor identity.
    #[arg(long, default_value = "local-reviewer")]
    pub(crate) actor: String,
    /// Explicit review policy identifier recorded in the decision.
    #[arg(long, default_value = "manual-consolidation-review-v1")]
    pub(crate) policy: String,
    /// Explicit rationale recorded on `promote` or `reject`.
    #[arg(long)]
    pub(crate) rationale: Option<String>,
    /// Optional RFC 3339 timestamp for conflict/valid-time checks.
    #[arg(long)]
    pub(crate) at: Option<String>,
    /// Optional explicit idempotency key.
    #[arg(long)]
    pub(crate) idempotency_key: Option<String>,
}

/// Execute `mneme memory workspace-query`.
pub(crate) fn run_workspace_query(
    root: std::path::PathBuf,
    options: WorkspaceQueryOptions,
) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = options
        .scope
        .as_deref()
        .map(crate::parse_scope_id)
        .transpose()?;
    let at = parse_optional_timestamp(options.at.as_deref())?;
    let disputed_policy = if options.include_disputed {
        globalworkspace::DisputedPolicy::Include
    } else {
        globalworkspace::DisputedPolicy::Exclude
    };

    let mut workspace = mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let bounded = globalworkspace::workspace_query(
        &mut workspace,
        &globalworkspace::WorkspaceQueryRequest {
            query: options.query,
            scope,
            at,
            max_items: options.max_items,
            max_bytes: options.max_bytes,
            disputed_policy,
            actor: options.actor,
        },
    )
    .map_err(gw_error)?;

    // Emit the exact verified compact JSON bytes so stdout byte length strictly
    // obeys `<= max_bytes` and equals `budget.serialized_bytes`.
    crate::write_stdout(&bounded.serialized_json)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute `mneme memory propose-consolidation`.
pub(crate) fn run_propose_consolidation(
    root: std::path::PathBuf,
    options: ProposeConsolidationOptions,
) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(options.input.as_deref())?;
    let input: globalworkspace::ProvisionalConsolidationInput = serde_json::from_str(&raw)
        .map_err(|error| crate::CliError::Message(format!("invalid proposal JSON: {error}")))?;
    let at = parse_optional_timestamp(options.at.as_deref())?;

    let mut workspace = crate::open_workspace(&root)?;
    let receipt = globalworkspace::propose_consolidation(
        &mut workspace,
        &globalworkspace::ProposeConsolidationRequest {
            input,
            actor: options.actor,
            idempotency_key: options.idempotency_key,
            at,
        },
    )
    .map_err(gw_error)?;

    let value = serde_json::to_value(&receipt)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    crate::print_json(&value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Execute `mneme memory review-consolidation`.
pub(crate) fn run_review_consolidation(
    root: std::path::PathBuf,
    options: ReviewConsolidationOptions,
) -> Result<std::process::ExitCode, crate::CliError> {
    let proposal_id = mneme_core::RecordId::from_hex(&options.proposal)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let at = parse_optional_timestamp(options.at.as_deref())?;
    let action = options.action.into_action();
    let rationale = options.rationale.unwrap_or_else(|| match action {
        globalworkspace::ReviewAction::Validate => {
            "read-only provisional consolidation validation".to_owned()
        }
        globalworkspace::ReviewAction::Promote => {
            "explicit operator promotion of validated provisional consolidation proposal".to_owned()
        }
        globalworkspace::ReviewAction::Reject => {
            "explicit operator rejection of provisional consolidation proposal".to_owned()
        }
    });

    let mut workspace = if matches!(action, globalworkspace::ReviewAction::Validate) {
        mneme_store::Workspace::open_read_only(&root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?
    } else {
        crate::open_workspace(&root)?
    };
    let receipt = globalworkspace::review_consolidation(
        &mut workspace,
        &globalworkspace::ReviewConsolidationRequest {
            proposal_id,
            action,
            actor: options.actor,
            policy: options.policy,
            rationale,
            at,
            idempotency_key: options.idempotency_key,
        },
    )
    .map_err(gw_error)?;

    let value = serde_json::to_value(&receipt)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    crate::print_json(&value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn parse_optional_timestamp(raw: Option<&str>) -> Result<mneme_core::Timestamp, crate::CliError> {
    match raw {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|message| crate::CliError::Message(message.to_owned())),
        None => crate::now_timestamp(),
    }
}

fn gw_error(error: globalworkspace::WorkspaceError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
