//! CLI adapter for Mneme's bounded Global-Workspace read port and provisional
//! consolidation write/review port (`OnixResearch/mneme#83`).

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
// Deliberately closed: each CLI action maps to exactly one reviewed
// Global-Workspace review action.
#[derive(Clone, Copy, Debug, clap::ValueEnum)]
// All accepted review choices map to distinct typed actions.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum ReviewActionArg {
    Validate,
    Promote,
    Reject,
}

impl ReviewActionArg {
    fn into_action(self) -> mneme_cli::globalworkspace::proposals::ReviewAction {
        match self {
            Self::Validate => mneme_cli::globalworkspace::proposals::ReviewAction::Validate,
            Self::Promote => mneme_cli::globalworkspace::proposals::ReviewAction::Promote,
            Self::Reject => mneme_cli::globalworkspace::proposals::ReviewAction::Reject,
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
    let request = read_request(options)?;
    let mut workspace = open_read_only(&root)?;
    let bounded = mneme_cli::globalworkspace::read::workspace_query(&mut workspace, &request)
        .map_err(gw_error)?;

    // The library rechecks after packing. Write those exact bytes immediately,
    // without a newline or any further framing; the check does not lock stdout.
    crate::write_stdout(&bounded.serialized_json)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn read_request(
    options: WorkspaceQueryOptions,
) -> Result<mneme_cli::globalworkspace::read::WorkspaceQueryRequest, crate::CliError> {
    Ok(mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
        query: options.query,
        scope: options
            .scope
            .as_deref()
            .map(crate::parse_scope_id)
            .transpose()?,
        at: parse_optional_timestamp(options.at.as_deref())?,
        max_items: options.max_items,
        max_bytes: options.max_bytes,
        disputed_policy: if options.include_disputed {
            mneme_cli::globalworkspace::read::support::DisputedPolicy::Include
        } else {
            mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude
        },
        actor: options.actor,
    })
}

/// Execute `mneme memory propose-consolidation`.
pub(crate) fn run_propose_consolidation(
    root: std::path::PathBuf,
    options: ProposeConsolidationOptions,
) -> Result<std::process::ExitCode, crate::CliError> {
    let request = proposal_request(options)?;
    let mut workspace = crate::open_workspace(&root)?;
    let receipt =
        mneme_cli::globalworkspace::proposals::propose_consolidation(&mut workspace, &request)
            .map_err(gw_error)?;
    print_receipt(&receipt)
}

fn proposal_request(
    options: ProposeConsolidationOptions,
) -> Result<mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest, crate::CliError> {
    let raw = crate::read_input(options.input.as_deref())?;
    let input = serde_json::from_str(&raw)
        .map_err(|error| crate::CliError::Message(format!("invalid proposal JSON: {error}")))?;
    let at = parse_optional_timestamp(options.at.as_deref())?;
    Ok(
        mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest {
            input,
            actor: options.actor.trim().to_owned(),
            idempotency_key: options.idempotency_key,
            at,
        },
    )
}

/// Execute `mneme memory review-consolidation`.
pub(crate) fn run_review_consolidation(
    root: std::path::PathBuf,
    options: ReviewConsolidationOptions,
) -> Result<std::process::ExitCode, crate::CliError> {
    let request = review_request(options)?;
    let mut workspace = match request.action {
        mneme_cli::globalworkspace::proposals::ReviewAction::Validate => open_read_only(&root)?,
        mneme_cli::globalworkspace::proposals::ReviewAction::Promote
        | mneme_cli::globalworkspace::proposals::ReviewAction::Reject => {
            crate::open_workspace(&root)?
        }
    };
    let receipt =
        mneme_cli::globalworkspace::proposals::review_consolidation(&mut workspace, &request)
            .map_err(gw_error)?;
    print_receipt(&receipt)
}

fn review_request(
    options: ReviewConsolidationOptions,
) -> Result<mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest, crate::CliError> {
    let proposal_id = mneme_core::RecordId::from_hex(&options.proposal)
        .map_err(|message| crate::CliError::Message(message.to_owned()))?;
    let at = parse_optional_timestamp(options.at.as_deref())?;
    let action = options.action.into_action();
    let rationale = options
        .rationale
        .unwrap_or_else(|| action.default_rationale().to_owned());
    Ok(
        mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest {
            proposal_id,
            action,
            actor: options.actor.trim().to_owned(),
            policy: options.policy,
            rationale,
            at,
            idempotency_key: options.idempotency_key,
        },
    )
}

fn open_read_only(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn print_receipt(
    receipt: &impl serde::Serialize,
) -> Result<std::process::ExitCode, crate::CliError> {
    let value = serde_json::to_value(receipt)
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

fn gw_error(error: mneme_cli::globalworkspace::WorkspaceError) -> crate::CliError {
    let message = match error {
        mneme_cli::globalworkspace::WorkspaceError::StaleEligibility { pinned, current } => {
            // The CLI's standard `error:` stderr line; never emit a bundle on stdout.
            serde_json::json!({ "code": "stale-eligibility", "pinned": pinned, "current": current })
                .to_string()
        }
        other => other.to_string(),
    };
    crate::CliError::Message(message)
}
