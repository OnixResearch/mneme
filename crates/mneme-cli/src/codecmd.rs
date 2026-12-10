//! First-class code indexing, clone/oracle ingest, and standing Datalog
//! analysis (`mneme code index`, `mneme code import-clones`,
//! `mneme code ingest-oracle`).

mod docrefs;
mod emit;
pub(crate) mod git;
mod index;
mod ingest;
pub(crate) mod oracle;
pub(crate) mod oracle_platonic;
mod payloads;
mod state;
pub(crate) mod treesitter;

pub(crate) use state::lookup_current_record;

/// Code indexing and analysis subcommands.
///
/// The code-command surface is deliberately closed; every
/// variant must be wired to exactly one reviewed dispatch arm.
#[derive(clap::Subcommand)]
// Every parsed code subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Index a Git repository into Mneme source blobs, symbol entities, and
    /// typed code-graph relations via Tree-sitter (with incremental git diff).
    Index {
        /// Path to the Mneme workspace root.
        vault_root: std::path::PathBuf,
        /// Path to the Git repository root to index.
        repo_root: std::path::PathBuf,
        /// Target workspace scope (`<class>:<local>`).
        #[arg(long, default_value = "project:code")]
        scope: String,
        /// Repository identifier used in entity labels and path hints.
        #[arg(long)]
        repo: Option<String>,
        /// Git revision to index (defaults to HEAD).
        #[arg(long, default_value = "HEAD")]
        rev: String,
        /// Committing actor identity.
        #[arg(long, default_value = "code-indexer")]
        actor: String,
        /// Explicit idempotency key (defaults to a deterministic revision key).
        #[arg(long)]
        idempotency_key: Option<String>,
        /// Optional SCIP JSON index file for additional cross-file references.
        #[arg(long)]
        scip: Option<std::path::PathBuf>,
        /// Optional additional document scopes to scan for backticked symbol
        /// references (accepts exact `class:local` or wildcard `class:*`, e.g. `user:*`).
        #[arg(long = "doc-scopes", value_delimiter = ',')]
        doc_scopes: Vec<String>,
        /// Force a full re-index instead of incremental git diff.
        #[arg(long)]
        full: bool,
        /// Parse and plan without committing to the vault.
        #[arg(long)]
        dry_run: bool,
    },
    /// Import `vein` structural clone JSON strictly as `proposed`
    /// `ast_clone_of` relations and `Proposal` records (never silently promoted).
    ImportClones {
        /// Path to the Mneme workspace root.
        vault_root: std::path::PathBuf,
        /// Path to `vein --json` output (`-` for stdin).
        input: String,
        /// Target workspace scope (`<class>:<local>`).
        #[arg(long, default_value = "project:code")]
        scope: String,
        /// Committing actor identity.
        #[arg(long, default_value = "vein-importer")]
        actor: String,
        /// Explicit idempotency key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Ingest read-only tool verdicts (`vein`, `cargo test --message-format=json`,
    /// `cargo-octet` JSON, or `just proofs` JSON).
    IngestOracle {
        /// Path to the Mneme workspace root.
        vault_root: std::path::PathBuf,
        /// Path to oracle JSON output (`-` for stdin).
        input: String,
        /// Oracle JSON format (`auto` detects from payload).
        #[arg(long, value_enum, default_value_t = oracle::InputFormat::Auto)]
        kind: oracle::InputFormat,
        /// Target workspace scope (`<class>:<local>`).
        #[arg(long, default_value = "project:code")]
        scope: String,
        /// Optional repository name for matching indexed files.
        #[arg(long)]
        repo: Option<String>,
        /// Optional pinned git commit revision for the verdict.
        #[arg(long)]
        git_rev: Option<String>,
        /// Optional RFC 3339 timestamp for the verdict episode.
        #[arg(long)]
        at: Option<String>,
        /// Committing actor identity.
        #[arg(long, default_value = "oracle-ingestor")]
        actor: String,
        /// Explicit idempotency key.
        #[arg(long)]
        idempotency_key: Option<String>,
    },
    /// Verify Aware-style provenance bindings (`mneme.provenance-binding.v1`)
    /// read-only against indexed repo code, optional live checkout, and run receipts (`#77`).
    VerifyBindings(VerifyBindingsArgs),
}

/// CLI arguments for `mneme code verify-bindings`.
#[derive(clap::Args)]
pub(crate) struct VerifyBindingsArgs {
    /// Path to the Mneme workspace root (opened strictly read-only).
    vault_root: std::path::PathBuf,
    /// Path to a provenance binding manifest JSON (`mneme.provenance-binding.v1`).
    manifest: std::path::PathBuf,
    /// Decision-note scope (`<class>:<local>`).
    #[arg(long, default_value = "project:code")]
    scope: String,
    /// Optional indexed code/receipt scope when distinct from `--scope`.
    #[arg(long)]
    code_scope: Option<String>,
    /// Optional live Git repository checkout to cross-check HEAD and file digests.
    #[arg(long)]
    repo_root: Option<std::path::PathBuf>,
    /// Exit non-zero (1) if any binding is stale or missing.
    #[arg(long)]
    strict: bool,
}

impl Command {
    /// Dispatch one parsed subcommand. The subcommand enum is closed: a new
    /// variant must be wired here before it can be selected.
    fn dispatch(self) -> Result<std::process::ExitCode, crate::CliError> {
        match self {
            Command::Index {
                vault_root,
                repo_root,
                scope,
                repo,
                rev,
                actor,
                idempotency_key,
                scip,
                doc_scopes,
                full,
                dry_run,
            } => index::run_index(IndexRequest {
                vault_root,
                repo_root,
                scope,
                repo,
                rev,
                actor,
                idempotency_key,
                scip,
                doc_scopes,
                mode: IndexMode::from_full(full),
                commit_mode: CommitMode::from_dry_run(dry_run),
            }),
            Command::ImportClones {
                vault_root,
                input,
                scope,
                actor,
                idempotency_key,
            } => ingest::run_import_clones(
                vault_root,
                &input,
                RawScope(scope.as_str()),
                actor,
                idempotency_key,
            ),
            Command::IngestOracle {
                vault_root,
                input,
                kind,
                scope,
                repo,
                git_rev,
                at,
                actor,
                idempotency_key,
            } => ingest::run_ingest_oracle(OracleRequest {
                vault_root,
                input,
                kind,
                scope,
                repo,
                git_rev,
                at,
                actor,
                idempotency_key,
            }),
            Command::VerifyBindings(args) => run_verify_bindings(args),
        }
    }
}

fn run_verify_bindings(
    args: VerifyBindingsArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let text = std::fs::read_to_string(&args.manifest).map_err(|err| {
        crate::CliError::Message(format!("cannot read {}: {err}", args.manifest.display()))
    })?;
    let manifest = mneme_cli::provenance::parse_binding_manifest(&text)
        .map_err(|err| crate::CliError::Message(err.to_string()))?;
    let scope = crate::parse_scope_id(&args.scope)?;
    let code_scope = match args.code_scope.as_deref() {
        Some(raw) => crate::parse_scope_id(raw)?,
        None => scope.clone(),
    };
    let workspace =
        mneme_store::Workspace::open_read_only(&args.vault_root, crate::workspace_config())
            .map_err(|err| crate::CliError::Message(err.to_string()))?;
    let options = mneme_cli::provenance::VerifyBindingsOptions {
        scope: &scope,
        code_scope: &code_scope,
        repo_root: args.repo_root.as_deref(),
    };
    let report = mneme_cli::provenance::verify_bindings(&workspace, &manifest, &options)
        .map_err(|err| crate::CliError::Message(err.to_string()))?;
    let json =
        serde_json::to_value(&report).map_err(|err| crate::CliError::Message(err.to_string()))?;
    crate::print_json(&json)?;
    if args.strict && !report.all_intact {
        return Ok(std::process::ExitCode::from(1));
    }
    Ok(std::process::ExitCode::SUCCESS)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IndexMode {
    Incremental,
    Full,
}

impl IndexMode {
    fn from_full(full: bool) -> Self {
        if full { Self::Full } else { Self::Incremental }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CommitMode {
    Apply,
    DryRun,
}

impl CommitMode {
    fn from_dry_run(dry_run: bool) -> Self {
        if dry_run { Self::DryRun } else { Self::Apply }
    }
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    command.dispatch()
}

pub(super) struct IndexRequest {
    pub(super) vault_root: std::path::PathBuf,
    pub(super) repo_root: std::path::PathBuf,
    pub(super) scope: String,
    pub(super) repo: Option<String>,
    pub(super) rev: String,
    pub(super) actor: String,
    pub(super) idempotency_key: Option<String>,
    pub(super) scip: Option<std::path::PathBuf>,
    pub(super) doc_scopes: Vec<String>,
    pub(super) mode: IndexMode,
    pub(super) commit_mode: CommitMode,
}

pub(super) struct OracleRequest {
    pub(super) vault_root: std::path::PathBuf,
    pub(super) input: String,
    pub(super) kind: oracle::InputFormat,
    pub(super) scope: String,
    pub(super) repo: Option<String>,
    pub(super) git_rev: Option<String>,
    pub(super) at: Option<String>,
    pub(super) actor: String,
    pub(super) idempotency_key: Option<String>,
}

/// A raw `<class>:<local>` scope string that has not been parsed yet.
#[derive(Clone, Copy)]
pub(super) struct RawScope<'a>(pub(super) &'a str);
