//! First-class code indexing, clone/oracle ingest, and standing Datalog
//! analysis (`mneme code index`, `mneme code import-clones`,
//! `mneme code ingest-oracle`).

pub(crate) mod git;
pub(crate) mod oracle;
pub(crate) mod treesitter;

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
            } => run_index(IndexRequest {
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
            } => run_import_clones(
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
            } => run_ingest_oracle(OracleRequest {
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
enum IndexMode {
    Incremental,
    Full,
}

impl IndexMode {
    fn from_full(full: bool) -> Self {
        if full { Self::Full } else { Self::Incremental }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommitMode {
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

struct IndexRequest {
    vault_root: std::path::PathBuf,
    repo_root: std::path::PathBuf,
    scope: String,
    repo: Option<String>,
    rev: String,
    actor: String,
    idempotency_key: Option<String>,
    scip: Option<std::path::PathBuf>,
    doc_scopes: Vec<String>,
    mode: IndexMode,
    commit_mode: CommitMode,
}

struct OracleRequest {
    vault_root: std::path::PathBuf,
    input: String,
    kind: oracle::InputFormat,
    scope: String,
    repo: Option<String>,
    git_rev: Option<String>,
    at: Option<String>,
    actor: String,
    idempotency_key: Option<String>,
}

struct ExistingRepoState {
    repo_record: Option<(mneme_core::RecordId, mneme_core::RevisionId, Option<String>)>,
    files_by_path: std::collections::BTreeMap<String, mneme_core::RecordEnvelope>,
    sources_by_path: std::collections::BTreeMap<String, mneme_core::RecordEnvelope>,
    symbols_by_file: std::collections::BTreeMap<String, Vec<mneme_core::RecordEnvelope>>,
    relations_by_id: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    bound_digests: std::collections::BTreeSet<mneme_core::ContentDigest>,
}

/// Borrowed inputs shared by the per-record collection steps.
struct ExistingStateContext<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    repo_name: &'a str,
    prefix: &'a str,
}

impl<'a> ExistingStateContext<'a> {
    fn relative_source_path<'b>(
        &self,
        source: &'b mneme_core::RecordEnvelope,
        path: &'b str,
    ) -> &'b str {
        source
            .payload
            .get("path-hint")
            .and_then(mneme_core::Value::as_string)
            .and_then(|hint| hint.strip_prefix(self.prefix))
            .unwrap_or(path)
    }
}

pub(crate) fn lookup_current_record(
    workspace: &mneme_store::Workspace,
    record_id: mneme_core::RecordId,
) -> Result<Option<mneme_core::RecordEnvelope>, crate::CliError> {
    match workspace.current_record(record_id) {
        Ok(record) => Ok(record),
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => Ok(None),
        Err(error) => Err(crate::CliError::Message(error.to_string())),
    }
}

fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

/// Capacity for one bounded metadata page; the projection never returns more.
fn metadata_page_capacity() -> usize {
    usize::try_from(mneme_store::MAX_METADATA_PAGE_SIZE).unwrap_or(1)
}

fn query_entities_paged(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    entity_type: Option<&str>,
) -> Result<Vec<mneme_store::EntityMetadata>, crate::CliError> {
    let mut rows = Vec::with_capacity(metadata_page_capacity());
    let mut query = mneme_store::EntityQuery {
        scope: scope.cloned(),
        entity_type: entity_type.map(str::to_owned),
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    loop {
        let page = workspace.query_entities(&query).map_err(store_error)?;
        rows.extend(page.items);
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok(rows)
}

fn query_relations_paged(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
    relation_type: Option<&str>,
) -> Result<Vec<mneme_store::RelationMetadata>, crate::CliError> {
    let mut rows = Vec::with_capacity(metadata_page_capacity());
    let mut query = relation_metadata_query(scope, relation_type);
    loop {
        let page = workspace.query_relations(&query).map_err(store_error)?;
        rows.extend(page.items);
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok(rows)
}

fn relation_metadata_query(
    scope: Option<&mneme_core::ScopeId>,
    relation_type: Option<&str>,
) -> mneme_store::RelationQuery {
    mneme_store::RelationQuery {
        scope: scope.cloned(),
        relation_type: relation_type.map(str::to_owned),
        from_id: None,
        to_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    }
}

fn query_documents_paged(
    workspace: &mneme_store::Workspace,
    scope: Option<&mneme_core::ScopeId>,
) -> Result<Vec<mneme_store::DocumentMetadata>, crate::CliError> {
    let mut rows = Vec::with_capacity(metadata_page_capacity());
    let mut query = mneme_store::DocumentQuery {
        scope: scope.cloned(),
        path: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    loop {
        let page = workspace.query_documents(&query).map_err(store_error)?;
        rows.extend(page.items);
        if !page.has_more {
            break;
        }
        query.after = page.next_after;
    }
    Ok(rows)
}

fn collect_existing_state_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    repo_name: &str,
    repo_entity_id: mneme_core::RecordId,
) -> Result<ExistingRepoState, crate::CliError> {
    let mut state = empty_existing_state();
    collect_repo_record(workspace, scope, repo_entity_id, &mut state)?;
    let prefix = format!("{repo_name}/");
    let context = ExistingStateContext {
        workspace,
        scope,
        repo_name,
        prefix: &prefix,
    };
    for meta in query_entities_paged(workspace, Some(scope), None)? {
        if !is_indexed_entity(&meta, repo_entity_id) {
            continue;
        }
        collect_indexed_entity(&context, &meta, &mut state)?;
    }
    collect_existing_relations(workspace, scope, &mut state)?;
    Ok(state)
}

fn empty_existing_state() -> ExistingRepoState {
    ExistingRepoState {
        repo_record: None,
        files_by_path: std::collections::BTreeMap::new(),
        sources_by_path: std::collections::BTreeMap::new(),
        symbols_by_file: std::collections::BTreeMap::new(),
        relations_by_id: std::collections::BTreeMap::new(),
        bound_digests: std::collections::BTreeSet::new(),
    }
}

fn collect_repo_record(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    repo_entity_id: mneme_core::RecordId,
    state: &mut ExistingRepoState,
) -> Result<(), crate::CliError> {
    let Some(repo_rec) = lookup_current_record(workspace, repo_entity_id)? else {
        return Ok(());
    };
    if repo_rec.scope != *scope || repo_rec.kind != mneme_core::RecordKind::Entity {
        return Ok(());
    }
    let prev_rev = prop_string(&repo_rec, "git-rev").map(str::to_owned);
    state.repo_record = Some((repo_rec.record_id, repo_rec.revision_id, prev_rev));
    Ok(())
}

fn is_indexed_entity(
    meta: &mneme_store::EntityMetadata,
    repo_entity_id: mneme_core::RecordId,
) -> bool {
    meta.record_id != repo_entity_id
        && !matches!(
            meta.entity_type.as_str(),
            "repo" | "paper" | "symbol_ref" | "oracle_verdict"
        )
}

fn collect_indexed_entity(
    context: &ExistingStateContext<'_>,
    meta: &mneme_store::EntityMetadata,
    state: &mut ExistingRepoState,
) -> Result<(), crate::CliError> {
    let Some(rec) = lookup_current_record(context.workspace, meta.record_id)? else {
        return Ok(());
    };
    if prop_string(&rec, "repo") != Some(context.repo_name) {
        return Ok(());
    }
    collect_existing_entity(context, meta, rec, state)
}

fn collect_existing_entity(
    context: &ExistingStateContext<'_>,
    meta: &mneme_store::EntityMetadata,
    rec: mneme_core::RecordEnvelope,
    state: &mut ExistingRepoState,
) -> Result<(), crate::CliError> {
    if meta.entity_type == "file" {
        let Some(path) = prop_string(&rec, "path").map(str::to_owned) else {
            return Ok(());
        };
        collect_existing_file_source(context, &path, state)?;
        state.files_by_path.insert(path, rec);
        return Ok(());
    }
    collect_existing_symbol(state, rec);
    Ok(())
}

fn collect_existing_file_source(
    context: &ExistingStateContext<'_>,
    path: &str,
    state: &mut ExistingRepoState,
) -> Result<(), crate::CliError> {
    let src_id = oracle::det_record_id(&format!("code:source:{}:{path}", context.repo_name));
    let Some(src_rec) = lookup_current_record(context.workspace, src_id)? else {
        return Ok(());
    };
    if src_rec.scope != *context.scope || src_rec.kind != mneme_core::RecordKind::SourceRevision {
        return Ok(());
    }
    if let Some(digest) = retained_digest_of(&src_rec) {
        state.bound_digests.insert(digest);
    }
    let rel = context.relative_source_path(&src_rec, path).to_owned();
    state.sources_by_path.insert(rel, src_rec);
    Ok(())
}

fn collect_existing_symbol(state: &mut ExistingRepoState, rec: mneme_core::RecordEnvelope) {
    let Some(file_path) = prop_string(&rec, "file") else {
        return;
    };
    if let Some(symbols) = state.symbols_by_file.get_mut(file_path) {
        symbols.push(rec);
    } else {
        state
            .symbols_by_file
            .insert(file_path.to_owned(), vec![rec]);
    }
}

fn collect_existing_relations(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    state: &mut ExistingRepoState,
) -> Result<(), crate::CliError> {
    for meta in query_relations_paged(workspace, Some(scope), None)? {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            state.relations_by_id.insert(rec.record_id, rec);
        }
    }
    Ok(())
}

fn run_index(req: IndexRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let inputs = prepare_index_inputs(&req)?;
    let mut opened = open_index_workspace(&req, &inputs.scope, &inputs.repo_name)?;
    let loaded = load_index_changes(&inputs, &opened, &req)?;
    let build = assemble_index(&inputs, &opened, &loaded, req.scip.as_deref())?;
    let is_dry_run = req.commit_mode == CommitMode::DryRun;
    let outcome = commit_index_if_requested(req, &inputs, &mut opened, build)?;
    print_index_summary(index_summary(
        &inputs, &opened, &loaded, is_dry_run, outcome,
    ))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// One index build ready to commit: emitted records plus the retention plan.
struct IndexBuild {
    accum: IndexAccum,
    retention: Option<mneme_store::RetentionCommit>,
}

fn assemble_index(
    inputs: &IndexInputs,
    opened: &OpenedIndex,
    loaded: &LoadedIndex,
    scip: Option<&std::path::Path>,
) -> Result<IndexBuild, crate::CliError> {
    let sym_table = build_repo_symbol_table(
        &inputs.repo_name,
        &opened.state,
        &loaded.parsed_files,
        &loaded.deleted_files,
    );
    let accum = build_index_accum(inputs, opened, loaded, &sym_table, scip)?;
    let retention = build_tombstone_retention(
        &inputs.repo_name,
        TombstoneClock {
            current_generation: opened.ws_status.eligibility_generation,
            next_sequence: opened.next_sequence,
        },
        &accum.tombstones,
    );
    Ok(IndexBuild { accum, retention })
}

struct IndexOutcome {
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    records_written: usize,
    tombstoned_records: usize,
}

fn commit_index_if_requested(
    req: IndexRequest,
    inputs: &IndexInputs,
    opened: &mut OpenedIndex,
    build: IndexBuild,
) -> Result<IndexOutcome, crate::CliError> {
    let has_changes = !build.accum.drafts.is_empty() || build.retention.is_some();
    if req.commit_mode != CommitMode::Apply || !has_changes {
        return Ok(IndexOutcome {
            committed: false,
            revision: opened.ws_status.revision,
            records_written: build.accum.drafts.len(),
            tombstoned_records: build.accum.tombstones.len(),
        });
    }
    commit_index_build(req, inputs, opened, build)
}

fn commit_index_build(
    req: IndexRequest,
    inputs: &IndexInputs,
    opened: &mut OpenedIndex,
    build: IndexBuild,
) -> Result<IndexOutcome, crate::CliError> {
    let records_written = build.accum.drafts.len();
    let tombstoned_records = build.accum.tombstones.len();
    let base = IndexBase {
        revision: opened.ws_status.revision,
        prev_rev: opened.prev_rev.as_deref(),
        next_sequence: opened.next_sequence,
    };
    let request = index_commit_request(req, inputs, base, build);
    let revision = commit_index(&mut opened.workspace, request)?;
    Ok(IndexOutcome {
        committed: true,
        revision,
        records_written,
        tombstoned_records,
    })
}

struct IndexBase<'a> {
    revision: mneme_core::WorkspaceRevisionId,
    prev_rev: Option<&'a str>,
    next_sequence: u64,
}

fn index_commit_request<'a>(
    req: IndexRequest,
    inputs: &'a IndexInputs,
    base: IndexBase<'a>,
    build: IndexBuild,
) -> IndexCommitRequest<'a> {
    IndexCommitRequest {
        base: base.revision,
        actor: req.actor,
        scope: &inputs.scope,
        idempotency_key: req.idempotency_key,
        repo_name: &inputs.repo_name,
        prev_rev: base.prev_rev,
        new_rev: &inputs.new_rev,
        next_sequence: base.next_sequence,
        records: build.accum.drafts,
        source_blobs: build.accum.source_blobs,
        retention: build.retention,
    }
}

fn index_summary<'a>(
    inputs: &'a IndexInputs,
    opened: &'a OpenedIndex,
    loaded: &'a LoadedIndex,
    dry_run: bool,
    outcome: IndexOutcome,
) -> IndexSummary<'a> {
    IndexSummary {
        repo_name: &inputs.repo_name,
        scope: &inputs.scope,
        prev_rev: opened.prev_rev.as_deref(),
        new_rev: &inputs.new_rev,
        incremental: loaded.incremental,
        dry_run,
        committed: outcome.committed,
        base_revision: opened.ws_status.revision,
        revision: outcome.revision,
        files_indexed: loaded.parsed_files.len(),
        files_deleted: loaded.deleted_files.len(),
        records_written: outcome.records_written,
        tombstoned_records: outcome.tombstoned_records,
    }
}

struct IndexInputs {
    scope: mneme_core::ScopeId,
    doc_scope_filters: Vec<DocScopeFilter>,
    canonical_repo: std::path::PathBuf,
    repo_name: String,
    new_rev: String,
}

fn prepare_index_inputs(req: &IndexRequest) -> Result<IndexInputs, crate::CliError> {
    let scope = crate::parse_scope_id(&req.scope)?;
    let doc_scope_filters = parse_doc_scope_filters(&scope, &req.doc_scopes)?;
    let canonical_repo = canonicalize_repo_root(&req.repo_root)?;
    let repo_name = resolve_repo_name(req.repo.as_deref(), &canonical_repo);
    let new_rev = git::rev_parse(&canonical_repo, &req.rev).map_err(crate::CliError::Message)?;
    Ok(IndexInputs {
        scope,
        doc_scope_filters,
        canonical_repo,
        repo_name,
        new_rev,
    })
}

fn canonicalize_repo_root(root: &std::path::Path) -> Result<std::path::PathBuf, crate::CliError> {
    std::fs::canonicalize(root).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot resolve repo root {}: {error}",
            root.display()
        ))
    })
}

fn resolve_repo_name(repo: Option<&str>, canonical_repo: &std::path::Path) -> String {
    repo.map(str::to_owned).unwrap_or_else(|| {
        canonical_repo
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("repo")
            .to_owned()
    })
}

struct OpenedIndex {
    workspace: mneme_store::Workspace,
    ws_status: mneme_store::WorkspaceStatus,
    next_sequence: u64,
    repo_entity_id: mneme_core::RecordId,
    state: ExistingRepoState,
    prev_rev: Option<String>,
}

fn open_index_workspace(
    req: &IndexRequest,
    scope: &mneme_core::ScopeId,
    repo_name: &str,
) -> Result<OpenedIndex, crate::CliError> {
    let workspace = open_index_storage(req)?;
    let ws_status = workspace_status(&workspace)?;
    let next_sequence = ws_status.sequence.saturating_add(1);
    let repo_entity_id = oracle::det_record_id(&format!("code:repo:{repo_name}"));
    let state = collect_existing_state_indexed(&workspace, scope, repo_name, repo_entity_id)?;
    let prev_rev = previous_repo_revision(&state);
    Ok(OpenedIndex {
        workspace,
        ws_status,
        next_sequence,
        repo_entity_id,
        state,
        prev_rev,
    })
}

fn open_index_storage(req: &IndexRequest) -> Result<mneme_store::Workspace, crate::CliError> {
    if req.commit_mode == CommitMode::DryRun {
        mneme_store::Workspace::open_read_only(&req.vault_root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))
    } else {
        crate::open_workspace(&req.vault_root)
    }
}

fn workspace_status(
    workspace: &mneme_store::Workspace,
) -> Result<mneme_store::WorkspaceStatus, crate::CliError> {
    workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

fn previous_repo_revision(state: &ExistingRepoState) -> Option<String> {
    state
        .repo_record
        .as_ref()
        .and_then(|(_, _, rev)| rev.clone())
}

struct LoadedIndex {
    incremental: bool,
    deleted_files: Vec<String>,
    file_bytes: std::collections::BTreeMap<String, Vec<u8>>,
    parsed_files: std::collections::BTreeMap<String, treesitter::ParsedFile>,
}

fn load_index_changes(
    inputs: &IndexInputs,
    opened: &OpenedIndex,
    req: &IndexRequest,
) -> Result<LoadedIndex, crate::CliError> {
    let (incremental, changed_files, deleted_files) = plan_file_changes(
        &inputs.canonical_repo,
        req.mode,
        opened.prev_rev.as_deref(),
        &inputs.new_rev,
        &opened.state,
    )?;
    let ChangedFileData {
        file_bytes,
        parsed_files,
    } = load_changed_files(&inputs.canonical_repo, &inputs.new_rev, &changed_files)?;
    Ok(LoadedIndex {
        incremental,
        deleted_files,
        file_bytes,
        parsed_files,
    })
}

struct ChangedFileData {
    file_bytes: std::collections::BTreeMap<String, Vec<u8>>,
    parsed_files: std::collections::BTreeMap<String, treesitter::ParsedFile>,
}

fn load_changed_files(
    canonical_repo: &std::path::Path,
    new_rev: &str,
    changed_files: &[String],
) -> Result<ChangedFileData, crate::CliError> {
    let mut loaded = ChangedFileData {
        file_bytes: std::collections::BTreeMap::new(),
        parsed_files: std::collections::BTreeMap::new(),
    };
    for rel_path in changed_files {
        let bytes =
            git::read_blob_at_rev(canonical_repo, git::Rev(new_rev), git::RepoPath(rel_path))
                .map_err(crate::CliError::Message)?;
        let parsed = treesitter::parse_file(rel_path, &bytes).map_err(crate::CliError::Message)?;
        loaded.file_bytes.insert(rel_path.clone(), bytes);
        loaded.parsed_files.insert(rel_path.clone(), parsed);
    }
    Ok(loaded)
}

fn build_repo_symbol_table(
    repo_name: &str,
    state: &ExistingRepoState,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
    deleted_files: &[String],
) -> treesitter::RepoSymbolTable {
    let deleted_set = deleted_path_set(deleted_files);
    let expected_symbols = retained_symbol_count(state, &deleted_set, parsed_files)
        .saturating_add(parsed_symbol_count(parsed_files));
    let mut all_symbols: Vec<treesitter::IndexedSymbolRef> = Vec::with_capacity(expected_symbols);
    let mut all_files = retained_file_ids(state, &deleted_set, parsed_files);
    all_files.extend(parsed_file_ids(repo_name, parsed_files));
    push_retained_symbols(&mut all_symbols, state, &deleted_set, parsed_files);
    push_parsed_symbols(&mut all_symbols, repo_name, parsed_files);
    treesitter::RepoSymbolTable::build(all_files, all_symbols)
}

fn deleted_path_set(deleted_files: &[String]) -> std::collections::BTreeSet<&str> {
    deleted_files.iter().map(String::as_str).collect()
}

fn parsed_symbol_count(
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) -> usize {
    parsed_files
        .values()
        .map(|parsed| parsed.symbols.len())
        .sum()
}

fn retained_path(
    path: &str,
    deleted_set: &std::collections::BTreeSet<&str>,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) -> bool {
    !deleted_set.contains(path) && !parsed_files.contains_key(path)
}

fn retained_symbol_count(
    state: &ExistingRepoState,
    deleted_set: &std::collections::BTreeSet<&str>,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) -> usize {
    state
        .symbols_by_file
        .iter()
        .filter(|(path, _)| retained_path(path.as_str(), deleted_set, parsed_files))
        .map(|(_, envs)| envs.len())
        .sum()
}

fn retained_file_ids(
    state: &ExistingRepoState,
    deleted_set: &std::collections::BTreeSet<&str>,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) -> std::collections::BTreeMap<String, mneme_core::RecordId> {
    state
        .files_by_path
        .iter()
        .filter(|(path, _)| retained_path(path.as_str(), deleted_set, parsed_files))
        .map(|(path, env)| (path.clone(), env.record_id))
        .collect()
}

fn parsed_file_ids<'a>(
    repo_name: &'a str,
    parsed_files: &'a std::collections::BTreeMap<String, treesitter::ParsedFile>,
) -> impl Iterator<Item = (String, mneme_core::RecordId)> + 'a {
    parsed_files.keys().map(move |path| {
        (
            path.clone(),
            oracle::det_record_id(&format!("code:file:{repo_name}:{path}")),
        )
    })
}

fn push_retained_symbols(
    all_symbols: &mut Vec<treesitter::IndexedSymbolRef>,
    state: &ExistingRepoState,
    deleted_set: &std::collections::BTreeSet<&str>,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) {
    for (path, envs) in &state.symbols_by_file {
        if !retained_path(path.as_str(), deleted_set, parsed_files) {
            continue;
        }
        for env in envs {
            if let Some(sym_ref) = indexed_symbol_from_envelope(path, env) {
                all_symbols.push(sym_ref);
            }
        }
    }
}

fn push_parsed_symbols(
    all_symbols: &mut Vec<treesitter::IndexedSymbolRef>,
    repo_name: &str,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) {
    for (path, parsed) in parsed_files {
        for sym in &parsed.symbols {
            all_symbols.push(indexed_parsed_symbol(
                repo_name,
                git::RepoPath(path.as_str()),
                parsed,
                sym,
            ));
        }
    }
}

fn indexed_parsed_symbol(
    repo_name: &str,
    path: git::RepoPath<'_>,
    parsed: &treesitter::ParsedFile,
    sym: &treesitter::ParsedSymbol,
) -> treesitter::IndexedSymbolRef {
    treesitter::IndexedSymbolRef {
        record_id: symbol_record_id(repo_name, parsed, sym),
        file_path: path.0.to_owned(),
        kind: sym.kind,
        name: sym.name.clone(),
        qualified_name: sym.qualified_name.clone(),
    }
}

struct IndexAccum {
    drafts: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    staged_digests: std::collections::BTreeSet<mneme_core::ContentDigest>,
    desired_relations: std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    replaced_file_origins: std::collections::BTreeSet<String>,
    tombstones: std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
    tombstoned_entities: std::collections::BTreeSet<mneme_core::RecordId>,
}

struct IndexCapacity {
    symbols: usize,
    files: usize,
}

impl IndexAccum {
    fn new(
        staged_digests: std::collections::BTreeSet<mneme_core::ContentDigest>,
        capacity: IndexCapacity,
    ) -> Self {
        Self {
            drafts: Vec::with_capacity(
                capacity
                    .symbols
                    .saturating_add(capacity.files.saturating_mul(2)),
            ),
            source_blobs: Vec::with_capacity(capacity.files),
            staged_digests,
            desired_relations: std::collections::BTreeMap::new(),
            replaced_file_origins: std::collections::BTreeSet::new(),
            tombstones: std::collections::BTreeMap::new(),
            tombstoned_entities: std::collections::BTreeSet::new(),
        }
    }
}

fn tombstone_deleted_files(
    state: &ExistingRepoState,
    deleted_files: &[String],
    acc: &mut IndexAccum,
) {
    collect_tombstoned_entities(state, deleted_files, &mut acc.tombstoned_entities);
    collect_deleted_tombstones(state, deleted_files, &mut acc.tombstones);
}

fn collect_tombstoned_entities(
    state: &ExistingRepoState,
    deleted_files: &[String],
    entities: &mut std::collections::BTreeSet<mneme_core::RecordId>,
) {
    for path in deleted_files {
        if let Some(env) = state.files_by_path.get(path) {
            entities.insert(env.record_id);
        }
        if let Some(envs) = state.symbols_by_file.get(path) {
            for env in envs {
                entities.insert(env.record_id);
            }
        }
    }
}

fn collect_deleted_tombstones(
    state: &ExistingRepoState,
    deleted_files: &[String],
    tombstones: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
) {
    for path in deleted_files {
        if let Some(env) = state.files_by_path.get(path) {
            tombstones.insert(env.record_id, (env.revision_id, env.kind));
        }
        if let Some(env) = state.sources_by_path.get(path) {
            tombstones.insert(env.record_id, (env.revision_id, env.kind));
        }
        if let Some(envs) = state.symbols_by_file.get(path) {
            for env in envs {
                tombstones.insert(env.record_id, (env.revision_id, env.kind));
            }
        }
    }
}

struct IndexPlan<'a> {
    repo_name: &'a str,
    scope: &'a mneme_core::ScopeId,
    new_rev: &'a str,
    next_sequence: u64,
    repo_entity_id: mneme_core::RecordId,
    canonical_repo: &'a std::path::Path,
    state: &'a ExistingRepoState,
    sym_table: &'a treesitter::RepoSymbolTable,
}

struct FileEmit<'a> {
    path: &'a str,
    parsed: &'a treesitter::ParsedFile,
    file_id: mneme_core::RecordId,
    src_pin: mneme_core::SourcePin,
}

#[derive(Clone, Copy)]
struct SymbolRefIds {
    file_id: mneme_core::RecordId,
    sym_id: mneme_core::RecordId,
    repo_entity_id: mneme_core::RecordId,
}

fn build_index_accum(
    inputs: &IndexInputs,
    opened: &OpenedIndex,
    loaded: &LoadedIndex,
    sym_table: &treesitter::RepoSymbolTable,
    scip: Option<&std::path::Path>,
) -> Result<IndexAccum, crate::CliError> {
    let mut acc = new_index_accum(opened, loaded);
    tombstone_deleted_files(&opened.state, &loaded.deleted_files, &mut acc);
    let plan = index_plan(inputs, opened, sym_table);
    emit_loaded_files(&plan, loaded, &mut acc)?;
    apply_scip_overlay(
        scip,
        &loaded.parsed_files,
        sym_table,
        &inputs.repo_name,
        &mut acc,
    )?;
    reconcile_relation_drafts(&plan, &mut acc);
    tombstone_stale_relations(&plan, &mut acc);
    emit_document_and_repo_drafts(&plan, opened, inputs, &mut acc)?;
    Ok(acc)
}

fn new_index_accum(opened: &OpenedIndex, loaded: &LoadedIndex) -> IndexAccum {
    IndexAccum::new(
        opened.state.bound_digests.clone(),
        IndexCapacity {
            symbols: parsed_symbol_count(&loaded.parsed_files),
            files: loaded.parsed_files.len(),
        },
    )
}

fn index_plan<'a>(
    inputs: &'a IndexInputs,
    opened: &'a OpenedIndex,
    sym_table: &'a treesitter::RepoSymbolTable,
) -> IndexPlan<'a> {
    IndexPlan {
        repo_name: &inputs.repo_name,
        scope: &inputs.scope,
        new_rev: &inputs.new_rev,
        next_sequence: opened.next_sequence,
        repo_entity_id: opened.repo_entity_id,
        canonical_repo: inputs.canonical_repo.as_path(),
        state: &opened.state,
        sym_table,
    }
}

fn emit_loaded_files(
    plan: &IndexPlan<'_>,
    loaded: &LoadedIndex,
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    for (path, parsed) in &loaded.parsed_files {
        let bytes = loaded
            .file_bytes
            .get(path)
            .ok_or_else(|| crate::CliError::Message(format!("missing bytes for {path}")))?;
        emit_parsed_file(plan, path, parsed, bytes, acc)?;
    }
    Ok(())
}

fn emit_document_and_repo_drafts(
    plan: &IndexPlan<'_>,
    opened: &OpenedIndex,
    inputs: &IndexInputs,
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    let doc_refs = link_document_symbol_refs(
        &opened.workspace,
        &inputs.scope,
        &inputs.doc_scope_filters,
        opened.next_sequence,
        &mut acc.tombstones,
    )?;
    acc.drafts.extend(doc_refs);
    if let Some(draft) = build_repo_update(plan, tracked_file_count(inputs)?) {
        acc.drafts.push(draft);
    }
    Ok(())
}

fn tracked_file_count(inputs: &IndexInputs) -> Result<usize, crate::CliError> {
    let tracked = git::list_tracked_files(&inputs.canonical_repo, git::Rev(&inputs.new_rev))
        .map_err(crate::CliError::Message)?;
    Ok(tracked.len())
}

struct EmittedFile {
    file_id: mneme_core::RecordId,
    src_pin: mneme_core::SourcePin,
}

struct FileRecord {
    file_id: mneme_core::RecordId,
    src_rev: mneme_core::RevisionId,
    payload: mneme_core::Payload,
}

fn emit_parsed_file(
    plan: &IndexPlan<'_>,
    path: &str,
    parsed: &treesitter::ParsedFile,
    bytes: &[u8],
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    acc.replaced_file_origins.insert(path.to_owned());
    let emitted = emit_file_entity(plan, path, parsed, bytes, acc)?;
    let file = FileEmit {
        path,
        parsed,
        file_id: emitted.file_id,
        src_pin: emitted.src_pin,
    };
    emit_file_symbols(plan, &file, acc)?;
    emit_file_relations(plan, &file, acc);
    Ok(())
}

fn emit_file_entity(
    plan: &IndexPlan<'_>,
    path: &str,
    parsed: &treesitter::ParsedFile,
    bytes: &[u8],
    acc: &mut IndexAccum,
) -> Result<EmittedFile, crate::CliError> {
    let (src_pin, src_rev, digest) = emit_source_revision(plan, path, parsed, bytes, acc)?;
    let file_id = file_record_id(plan, path);
    let payload = file_payload(plan, parsed, src_pin, digest);
    stage_file_record(
        plan,
        path,
        FileRecord {
            file_id,
            src_rev,
            payload,
        },
        acc,
    );
    Ok(EmittedFile { file_id, src_pin })
}

fn file_payload(
    plan: &IndexPlan<'_>,
    parsed: &treesitter::ParsedFile,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Payload {
    build_file_payload(
        plan.repo_name,
        parsed,
        git::Rev(plan.new_rev),
        src_pin,
        digest,
    )
}

fn file_record_id(plan: &IndexPlan<'_>, path: &str) -> mneme_core::RecordId {
    oracle::det_record_id(&format!("code:file:{}:{path}", plan.repo_name))
}

fn stage_file_record(plan: &IndexPlan<'_>, path: &str, record: FileRecord, acc: &mut IndexAccum) {
    let existing_file = plan.state.files_by_path.get(path);
    if existing_file.is_some_and(|env| env.payload == record.payload) {
        return;
    }
    let file_rev = oracle::det_revision_id(&format!(
        "code:file-rev:{}:{}:seq:{}:{}",
        record.file_id, plan.new_rev, plan.next_sequence, record.src_rev
    ));
    acc.drafts.push(mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: record.file_id,
        revision_id: file_rev,
        predecessor: existing_file.map(|env| env.revision_id),
        scope: plan.scope.clone(),
        payload: record.payload,
    });
}

fn emit_file_relations(plan: &IndexPlan<'_>, file: &FileEmit<'_>, acc: &mut IndexAccum) {
    insert_in_repo_relation(plan, file, acc);
    for edge in plan.sym_table.resolve_file_references(file.parsed) {
        insert_edge_relation(plan, &edge, &mut acc.desired_relations);
    }
}

fn insert_in_repo_relation(plan: &IndexPlan<'_>, file: &FileEmit<'_>, acc: &mut IndexAccum) {
    insert_code_relation(
        &mut acc.desired_relations,
        "in_repo",
        file.file_id,
        plan.repo_entity_id,
        relation_origin(plan, file.path),
    );
}

fn insert_edge_relation(
    plan: &IndexPlan<'_>,
    edge: &treesitter::ResolvedEdge,
    out: &mut std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
) {
    insert_code_relation(
        out,
        edge.relation_type,
        edge.from,
        edge.to,
        RelationOrigin {
            repo_name: plan.repo_name,
            origin_file: &edge.origin_file,
        },
    );
}

struct StagedSource {
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    digest: mneme_core::ContentDigest,
    media: mneme_core::Symbol,
    payload: mneme_core::Payload,
}

fn emit_source_revision(
    plan: &IndexPlan<'_>,
    path: &str,
    parsed: &treesitter::ParsedFile,
    bytes: &[u8],
    acc: &mut IndexAccum,
) -> Result<
    (
        mneme_core::SourcePin,
        mneme_core::RevisionId,
        mneme_core::ContentDigest,
    ),
    crate::CliError,
> {
    let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
    let existing_src = plan.state.sources_by_path.get(path);
    if let Some(unchanged) = unchanged_source(existing_src, digest)? {
        return Ok(unchanged);
    }
    let staged = new_source_revision(plan, path, parsed, bytes, digest)?;
    let (src_id, src_rev) = (staged.record_id, staged.revision_id);
    stage_source_revision(staged, existing_src, bytes, plan.scope, acc);
    Ok((mneme_core::SourcePin::new(src_id, src_rev), src_rev, digest))
}

fn unchanged_source(
    existing: Option<&mneme_core::RecordEnvelope>,
    digest: mneme_core::ContentDigest,
) -> Result<
    Option<(
        mneme_core::SourcePin,
        mneme_core::RevisionId,
        mneme_core::ContentDigest,
    )>,
    crate::CliError,
> {
    let is_unchanged = existing.is_some_and(|env| retained_digest_of(env) == Some(digest));
    if !is_unchanged {
        return Ok(None);
    }
    let env = existing
        .ok_or_else(|| crate::CliError::Message("internal source cache mismatch".to_owned()))?;
    Ok(Some((
        mneme_core::SourcePin::new(env.record_id, env.revision_id),
        env.revision_id,
        digest,
    )))
}

fn new_source_revision(
    plan: &IndexPlan<'_>,
    path: &str,
    parsed: &treesitter::ParsedFile,
    bytes: &[u8],
    digest: mneme_core::ContentDigest,
) -> Result<StagedSource, crate::CliError> {
    let (record_id, revision_id) = source_record_ids(plan, path, digest);
    let media_sym = mneme_core::Symbol::from(parsed.language.media_type());
    let retained = retained_source(path, bytes.len(), digest, &media_sym)?;
    let payload = source_payload(plan, path, file_record_id(plan, path), retained);
    Ok(StagedSource {
        record_id,
        revision_id,
        digest,
        media: media_sym,
        payload,
    })
}

fn source_record_ids(
    plan: &IndexPlan<'_>,
    path: &str,
    digest: mneme_core::ContentDigest,
) -> (mneme_core::RecordId, mneme_core::RevisionId) {
    let record_id = oracle::det_record_id(&format!("code:source:{}:{path}", plan.repo_name));
    let revision_id = oracle::det_revision_id(&format!(
        "code:source-rev:{}:{path}:{}:seq:{}:{}",
        plan.repo_name,
        plan.new_rev,
        plan.next_sequence,
        digest.to_hex()
    ));
    (record_id, revision_id)
}

fn retained_source(
    path: &str,
    byte_len: usize,
    digest: mneme_core::ContentDigest,
    media: &mneme_core::Symbol,
) -> Result<mneme_core::RetainedSource, crate::CliError> {
    let byte_len = u64::try_from(byte_len)
        .map_err(|_| crate::CliError::Message(format!("source file {path} length exceeds u64")))?;
    mneme_core::RetainedSource::new(digest, byte_len, media.clone())
        .map_err(|msg| crate::CliError::Message(msg.to_owned()))
}

fn source_payload(
    plan: &IndexPlan<'_>,
    path: &str,
    file_id: mneme_core::RecordId,
    retained: mneme_core::RetainedSource,
) -> mneme_core::Payload {
    let content = mneme_core::SourceContent::Retained(retained).to_value();
    let acquisition = mneme_core::Acquisition::Imported.to_value();
    mneme_core::Payload::new([
        (mneme_core::Symbol::from("content"), content),
        (mneme_core::Symbol::from("acquisition"), acquisition),
        (
            mneme_core::Symbol::from("entity"),
            oracle::local_entity_ref(file_id),
        ),
        (
            mneme_core::Symbol::from("path-hint"),
            mneme_core::Value::string(format!("{}/{path}", plan.repo_name)),
        ),
    ])
}

fn stage_source_revision(
    staged: StagedSource,
    existing: Option<&mneme_core::RecordEnvelope>,
    bytes: &[u8],
    scope: &mneme_core::ScopeId,
    acc: &mut IndexAccum,
) {
    let StagedSource {
        record_id,
        revision_id,
        digest,
        media,
        payload,
    } = staged;
    acc.drafts.push(source_revision_draft(
        record_id,
        revision_id,
        existing,
        payload,
        scope,
    ));
    stage_source_blob(digest, bytes, media, acc);
}

fn stage_source_blob(
    digest: mneme_core::ContentDigest,
    bytes: &[u8],
    media: mneme_core::Symbol,
    acc: &mut IndexAccum,
) {
    if acc.staged_digests.insert(digest) {
        acc.source_blobs
            .push(mneme_store::SourceBlobDraft::inline(bytes.to_vec(), media));
    }
}

fn source_revision_draft(
    record_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    existing: Option<&mneme_core::RecordEnvelope>,
    payload: mneme_core::Payload,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 5,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id,
        revision_id,
        predecessor: existing.map(|env| env.revision_id),
        scope: scope.clone(),
        payload,
    }
}

fn emit_file_symbols(
    plan: &IndexPlan<'_>,
    file: &FileEmit<'_>,
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    let mut kept_symbol_ids = std::collections::BTreeSet::new();
    let existing_symbols = existing_symbol_map(plan, file.path);
    for sym in &file.parsed.symbols {
        let sym_id = emit_symbol(plan, file, &existing_symbols, sym, acc)?;
        kept_symbol_ids.insert(sym_id);
    }
    tombstone_dropped_symbols(&existing_symbols, &kept_symbol_ids, acc);
    Ok(())
}

fn existing_symbol_map<'a>(
    plan: &IndexPlan<'a>,
    path: &str,
) -> std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope> {
    plan.state
        .symbols_by_file
        .get(path)
        .map(|list| list.iter().map(|env| (env.record_id, env)).collect())
        .unwrap_or_default()
}

fn tombstone_dropped_symbols(
    existing_symbols: &std::collections::BTreeMap<
        mneme_core::RecordId,
        &mneme_core::RecordEnvelope,
    >,
    kept_symbol_ids: &std::collections::BTreeSet<mneme_core::RecordId>,
    acc: &mut IndexAccum,
) {
    acc.tombstoned_entities.extend(
        existing_symbols
            .keys()
            .filter(|old_id| !kept_symbol_ids.contains(*old_id))
            .copied(),
    );
    acc.tombstones.extend(
        existing_symbols
            .iter()
            .filter(|(old_id, _)| !kept_symbol_ids.contains(*old_id))
            .map(|(old_id, old_env)| (*old_id, (old_env.revision_id, old_env.kind))),
    );
}

fn emit_symbol(
    plan: &IndexPlan<'_>,
    file: &FileEmit<'_>,
    existing_symbols: &std::collections::BTreeMap<
        mneme_core::RecordId,
        &mneme_core::RecordEnvelope,
    >,
    sym: &treesitter::ParsedSymbol,
    acc: &mut IndexAccum,
) -> Result<mneme_core::RecordId, crate::CliError> {
    let sym_id = symbol_record_id(plan.repo_name, file.parsed, sym);
    let sym_payload = symbol_payload(plan, file, sym)?;
    let existing_sym = existing_symbols.get(&sym_id).copied();
    if existing_sym.is_none_or(|env| env.payload != sym_payload) {
        let sym_rev = symbol_revision_id(plan, sym_id, sym);
        let draft = symbol_revision_draft(plan, sym_id, sym_rev, existing_sym, sym_payload);
        acc.drafts.push(draft);
    }
    let ids = SymbolRefIds {
        file_id: file.file_id,
        sym_id,
        repo_entity_id: plan.repo_entity_id,
    };
    insert_symbol_relations(plan, file.path, ids, sym, acc);
    Ok(sym_id)
}

fn symbol_payload(
    plan: &IndexPlan<'_>,
    file: &FileEmit<'_>,
    sym: &treesitter::ParsedSymbol,
) -> Result<mneme_core::Payload, crate::CliError> {
    build_symbol_payload(
        plan.repo_name,
        git::RepoPath(file.path),
        git::Rev(plan.new_rev),
        file.src_pin,
        sym,
    )
}

fn symbol_revision_id(
    plan: &IndexPlan<'_>,
    sym_id: mneme_core::RecordId,
    sym: &treesitter::ParsedSymbol,
) -> mneme_core::RevisionId {
    oracle::det_revision_id(&format!(
        "code:sym-rev:{sym_id}:{}:seq:{}:{}:{}",
        plan.new_rev, plan.next_sequence, sym.start_byte, sym.end_byte_inclusive
    ))
}

fn symbol_revision_draft(
    plan: &IndexPlan<'_>,
    sym_id: mneme_core::RecordId,
    sym_rev: mneme_core::RevisionId,
    existing: Option<&mneme_core::RecordEnvelope>,
    payload: mneme_core::Payload,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: sym_id,
        revision_id: sym_rev,
        predecessor: existing.map(|env| env.revision_id),
        scope: plan.scope.clone(),
        payload,
    }
}

fn insert_symbol_relations(
    plan: &IndexPlan<'_>,
    path: &str,
    ids: SymbolRefIds,
    sym: &treesitter::ParsedSymbol,
    acc: &mut IndexAccum,
) {
    insert_symbol_membership(plan, path, ids, acc);
    let def_parent = definition_parent_id(plan, path, sym, ids.file_id);
    insert_symbol_relation(plan, path, "defines", def_parent, ids.sym_id, acc);
    if sym.visibility == treesitter::Visibility::Public {
        insert_symbol_relation(plan, path, "exports", ids.file_id, ids.sym_id, acc);
    }
}

fn relation_origin<'a>(plan: &IndexPlan<'a>, path: &'a str) -> RelationOrigin<'a> {
    RelationOrigin {
        repo_name: plan.repo_name,
        origin_file: path,
    }
}

fn insert_symbol_membership(
    plan: &IndexPlan<'_>,
    path: &str,
    ids: SymbolRefIds,
    acc: &mut IndexAccum,
) {
    insert_code_relation(
        &mut acc.desired_relations,
        "in_file",
        ids.sym_id,
        ids.file_id,
        relation_origin(plan, path),
    );
    insert_code_relation(
        &mut acc.desired_relations,
        "in_repo",
        ids.sym_id,
        ids.repo_entity_id,
        relation_origin(plan, path),
    );
}

fn definition_parent_id(
    plan: &IndexPlan<'_>,
    path: &str,
    sym: &treesitter::ParsedSymbol,
    fallback: mneme_core::RecordId,
) -> mneme_core::RecordId {
    sym.parent_qualified
        .as_deref()
        .and_then(|parent| {
            plan.sym_table
                .by_file_qname
                .get(path)
                .and_then(|by_qname| by_qname.get(parent))
        })
        .map_or(fallback, |parent| parent.record_id)
}

fn insert_symbol_relation(
    plan: &IndexPlan<'_>,
    path: &str,
    relation_type: &str,
    from: mneme_core::RecordId,
    sym_id: mneme_core::RecordId,
    acc: &mut IndexAccum,
) {
    insert_code_relation(
        &mut acc.desired_relations,
        relation_type,
        from,
        sym_id,
        relation_origin(plan, path),
    );
}

fn apply_scip_overlay(
    scip: Option<&std::path::Path>,
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
    sym_table: &treesitter::RepoSymbolTable,
    repo_name: &str,
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    let Some(scip_path) = scip else {
        return Ok(());
    };
    let scip_text = read_scip_text(scip_path)?;
    let parsed_syms_by_file = parsed_symbols_by_file(parsed_files);
    let scip_edges = treesitter::extract_scip_edges(&scip_text, &parsed_syms_by_file, sym_table)
        .map_err(crate::CliError::Message)?;
    insert_scip_edges(scip_edges, repo_name, &mut acc.desired_relations);
    Ok(())
}

fn read_scip_text(path: &std::path::Path) -> Result<String, crate::CliError> {
    std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read SCIP {}: {error}", path.display()))
    })
}

fn parsed_symbols_by_file(
    parsed_files: &std::collections::BTreeMap<String, treesitter::ParsedFile>,
) -> std::collections::BTreeMap<String, Vec<treesitter::ParsedSymbol>> {
    parsed_files
        .iter()
        .map(|(path, parsed)| (path.clone(), parsed.symbols.clone()))
        .collect()
}

fn insert_scip_edges(
    edges: Vec<treesitter::ResolvedEdge>,
    repo_name: &str,
    desired: &mut std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
) {
    for edge in edges {
        insert_code_relation(
            desired,
            edge.relation_type,
            edge.from,
            edge.to,
            RelationOrigin {
                repo_name,
                origin_file: &edge.origin_file,
            },
        );
    }
}

fn reconcile_relation_drafts(plan: &IndexPlan<'_>, acc: &mut IndexAccum) {
    for (rel_id, rel_payload) in &acc.desired_relations {
        let existing_rel = plan.state.relations_by_id.get(rel_id);
        if existing_rel.is_none_or(|e| e.payload != *rel_payload) {
            let rel_rev = relation_revision_id(plan, *rel_id);
            let draft = relation_draft(plan, *rel_id, rel_rev, existing_rel, rel_payload);
            acc.drafts.push(draft);
        }
    }
}

fn relation_revision_id(
    plan: &IndexPlan<'_>,
    rel_id: mneme_core::RecordId,
) -> mneme_core::RevisionId {
    oracle::det_revision_id(&format!(
        "code:rel-rev:{rel_id}:{}:seq:{}",
        plan.new_rev, plan.next_sequence
    ))
}

fn relation_draft(
    plan: &IndexPlan<'_>,
    rel_id: mneme_core::RecordId,
    revision_id: mneme_core::RevisionId,
    existing: Option<&mneme_core::RecordEnvelope>,
    payload: &mneme_core::Payload,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: rel_id,
        revision_id,
        predecessor: existing.map(|env| env.revision_id),
        scope: plan.scope.clone(),
        payload: payload.clone(),
    }
}

fn tombstone_stale_relations(plan: &IndexPlan<'_>, acc: &mut IndexAccum) {
    let state = IndexedRelationState {
        tombstoned_entities: &acc.tombstoned_entities,
        replaced_file_origins: &acc.replaced_file_origins,
        desired_relations: &acc.desired_relations,
    };
    acc.tombstones.extend(
        plan.state
            .relations_by_id
            .iter()
            .filter(|(_, rel_env)| prop_string(rel_env, "repo") == Some(plan.repo_name))
            .filter(|(rel_id, rel_env)| relation_is_stale(rel_env, rel_id, &state))
            .map(|(rel_id, rel_env)| (*rel_id, (rel_env.revision_id, rel_env.kind))),
    );
}

struct IndexedRelationState<'a> {
    tombstoned_entities: &'a std::collections::BTreeSet<mneme_core::RecordId>,
    replaced_file_origins: &'a std::collections::BTreeSet<String>,
    desired_relations: &'a std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
}

fn relation_is_stale(
    rel_env: &mneme_core::RecordEnvelope,
    rel_id: &mneme_core::RecordId,
    state: &IndexedRelationState<'_>,
) -> bool {
    let is_from_tomb = extract_ref_target(rel_env, "from")
        .is_some_and(|id| state.tombstoned_entities.contains(&id));
    let is_to_tomb =
        extract_ref_target(rel_env, "to").is_some_and(|id| state.tombstoned_entities.contains(&id));
    let is_origin_replaced = prop_string(rel_env, "origin-file")
        .is_some_and(|origin| state.replaced_file_origins.contains(origin));
    is_from_tomb
        || is_to_tomb
        || (is_origin_replaced && !state.desired_relations.contains_key(rel_id))
}

fn build_repo_update(
    plan: &IndexPlan<'_>,
    total_tracked: usize,
) -> Option<mneme_store::RecordDraft> {
    if !repo_needs_update(plan.state, plan.new_rev) {
        return None;
    }
    let repo_payload = build_repo_payload(
        plan.repo_name,
        plan.canonical_repo,
        git::Rev(plan.new_rev),
        total_tracked,
    );
    Some(repo_update_draft(plan, repo_payload))
}

fn repo_needs_update(state: &ExistingRepoState, new_rev: &str) -> bool {
    match &state.repo_record {
        Some((_, _, prev)) => prev.as_deref() != Some(new_rev),
        None => true,
    }
}

fn repo_update_draft(
    plan: &IndexPlan<'_>,
    repo_payload: mneme_core::Payload,
) -> mneme_store::RecordDraft {
    let repo_rev = oracle::det_revision_id(&format!(
        "code:repo-rev:{}:{}:seq:{}",
        plan.repo_entity_id, plan.new_rev, plan.next_sequence
    ));
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: plan.repo_entity_id,
        revision_id: repo_rev,
        predecessor: plan.state.repo_record.as_ref().map(|(_, rev, _)| *rev),
        scope: plan.scope.clone(),
        payload: repo_payload,
    }
}

struct IndexCommitRequest<'a> {
    base: mneme_core::WorkspaceRevisionId,
    actor: String,
    scope: &'a mneme_core::ScopeId,
    idempotency_key: Option<String>,
    repo_name: &'a str,
    prev_rev: Option<&'a str>,
    new_rev: &'a str,
    next_sequence: u64,
    records: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    retention: Option<mneme_store::RetentionCommit>,
}

fn commit_index(
    workspace: &mut mneme_store::Workspace,
    mut request: IndexCommitRequest<'_>,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    let key = request
        .idempotency_key
        .take()
        .unwrap_or_else(|| index_commit_fallback_key(&request));
    let outcome = workspace
        .commit(request.into_command(key))
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(outcome.revision)
}

impl<'a> IndexCommitRequest<'a> {
    fn into_command(self, idempotency_key: String) -> mneme_store::CommitCommand {
        mneme_store::CommitCommand {
            base: self.base,
            actor: self.actor,
            scope: self.scope.clone(),
            idempotency_key,
            records: self.records,
            source_blobs: self.source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: self.retention,
        }
    }
}

fn index_commit_fallback_key(request: &IndexCommitRequest<'_>) -> String {
    if request.prev_rev == Some(request.new_rev) {
        format!(
            "code-index:{}:{}:{}:seq:{}",
            request.repo_name, request.new_rev, request.new_rev, request.next_sequence
        )
    } else {
        format!(
            "code-index:{}:{}:{}",
            request.repo_name,
            request.prev_rev.unwrap_or("initial"),
            request.new_rev
        )
    }
}

struct IndexSummary<'a> {
    repo_name: &'a str,
    scope: &'a mneme_core::ScopeId,
    prev_rev: Option<&'a str>,
    new_rev: &'a str,
    incremental: bool,
    dry_run: bool,
    committed: bool,
    base_revision: mneme_core::WorkspaceRevisionId,
    revision: mneme_core::WorkspaceRevisionId,
    files_indexed: usize,
    files_deleted: usize,
    records_written: usize,
    tombstoned_records: usize,
}

fn print_index_summary(summary: IndexSummary<'_>) -> Result<(), crate::CliError> {
    let value = serde_json::json!({
        "repo": summary.repo_name,
        "scope": summary.scope.to_string(),
        "prevRev": summary.prev_rev,
        "gitRev": summary.new_rev,
        "incremental": summary.incremental,
        "dryRun": summary.dry_run,
        "committed": summary.committed,
        "baseRevision": summary.base_revision.to_hex(),
        "revision": summary.revision.to_hex(),
        "filesIndexed": summary.files_indexed,
        "filesDeleted": summary.files_deleted,
        "recordsWritten": summary.records_written,
        "tombstonedRecords": summary.tombstoned_records,
    });
    crate::print_json(&value)
}

struct FileChanges {
    changed: Vec<String>,
    deleted: Vec<String>,
}

impl FileChanges {
    fn empty() -> Self {
        Self {
            changed: Vec::new(),
            deleted: Vec::new(),
        }
    }
}

fn plan_file_changes(
    repo_root: &std::path::Path,
    mode: IndexMode,
    prev_rev: Option<&str>,
    new_rev: &str,
    state: &ExistingRepoState,
) -> Result<(bool, Vec<String>, Vec<String>), crate::CliError> {
    if mode == IndexMode::Incremental
        && let Some(changes) = incremental_file_changes(repo_root, prev_rev, new_rev)?
    {
        return Ok((true, changes.changed, changes.deleted));
    }
    let tracked =
        git::list_tracked_files(repo_root, git::Rev(new_rev)).map_err(crate::CliError::Message)?;
    let deleted = deleted_paths(state, &tracked);
    Ok((false, tracked, deleted))
}

fn incremental_file_changes(
    repo_root: &std::path::Path,
    prev_rev: Option<&str>,
    new_rev: &str,
) -> Result<Option<FileChanges>, crate::CliError> {
    let Some(prev) = prev_rev else {
        return Ok(None);
    };
    if prev == new_rev {
        return Ok(Some(FileChanges::empty()));
    }
    let Ok(entries) = git::diff_revisions(repo_root, git::Rev(prev), git::Rev(new_rev)) else {
        return Ok(None);
    };
    Ok(Some(diff_file_changes(entries)))
}

fn diff_file_changes(entries: Vec<git::DiffEntry>) -> FileChanges {
    let mut changed = std::collections::BTreeSet::new();
    let mut deleted = std::collections::BTreeSet::new();
    for entry in entries {
        apply_diff_entry(entry, &mut changed, &mut deleted);
    }
    FileChanges {
        changed: changed.into_iter().collect(),
        deleted: deleted.into_iter().collect(),
    }
}

fn apply_diff_entry(
    entry: git::DiffEntry,
    changed: &mut std::collections::BTreeSet<String>,
    deleted: &mut std::collections::BTreeSet<String>,
) {
    match entry.kind {
        git::DiffKind::Added | git::DiffKind::Modified => {
            deleted.remove(&entry.path);
            changed.insert(entry.path);
        }
        git::DiffKind::Deleted => {
            changed.remove(&entry.path);
            deleted.insert(entry.path);
        }
    }
}

fn deleted_paths(state: &ExistingRepoState, tracked: &[String]) -> Vec<String> {
    let tracked_set: std::collections::BTreeSet<&str> =
        tracked.iter().map(String::as_str).collect();
    state
        .files_by_path
        .keys()
        .filter(|path| !tracked_set.contains(path.as_str()))
        .cloned()
        .collect()
}

/// Generation and sequence inputs for one tombstone retention commit.
struct TombstoneClock {
    current_generation: u64,
    next_sequence: u64,
}

struct RetentionOutput {
    operation_id: String,
    generation: u64,
    selectors: Vec<mneme_store::RetentionSelector>,
    suppressions: Vec<mneme_store::RetentionSuppression>,
}

impl RetentionOutput {
    fn new(operation_id: String, generation: u64, item_count: usize) -> Self {
        Self {
            operation_id,
            generation,
            selectors: Vec::with_capacity(item_count),
            suppressions: Vec::with_capacity(item_count),
        }
    }

    fn push(
        &mut self,
        ordinal: u32,
        target: mneme_core::RecordId,
        revision: mneme_core::RevisionId,
        kind: mneme_core::RecordKind,
    ) {
        self.selectors
            .push(retention_selector(ordinal, kind, target, revision));
        self.suppressions.push(retention_suppression(
            &self.operation_id,
            target,
            revision,
            kind,
            self.generation,
        ));
    }

    fn into_commit(self) -> mneme_store::RetentionCommit {
        mneme_store::RetentionCommit {
            operation_id: self.operation_id,
            operation_kind: "forget".to_owned(),
            policy_version: "code-index-tombstone/v1".to_owned(),
            selectors: self.selectors,
            suppressions: self.suppressions,
            locations: Vec::new(),
            retained_metadata: Vec::new(),
        }
    }
}

fn build_tombstone_retention(
    repo_name: &str,
    clock: TombstoneClock,
    tombstones: &std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
) -> Option<mneme_store::RetentionCommit> {
    if tombstones.is_empty() {
        return None;
    }
    let next_generation = clock.current_generation.saturating_add(1);
    let operation_id = format!("code-tombstone-{repo_name}-seq{}", clock.next_sequence);
    let mut output = RetentionOutput::new(operation_id, next_generation, tombstones.len());
    for (idx, (&target, &(revision, kind))) in tombstones.iter().enumerate() {
        let Ok(ordinal) = u32::try_from(idx) else {
            break;
        };
        output.push(ordinal, target, revision, kind);
    }
    Some(output.into_commit())
}

fn retention_selector(
    ordinal: u32,
    kind: mneme_core::RecordKind,
    target: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
) -> mneme_store::RetentionSelector {
    mneme_store::RetentionSelector {
        ordinal,
        kind: kind.symbol().to_owned(),
        target: Some(target),
        revision: Some(revision),
        digest: None,
    }
}

fn retention_suppression(
    operation_id: &str,
    target: mneme_core::RecordId,
    revision: mneme_core::RevisionId,
    kind: mneme_core::RecordKind,
    generation: u64,
) -> mneme_store::RetentionSuppression {
    mneme_store::RetentionSuppression {
        operation_id: operation_id.to_owned(),
        target,
        revision: Some(revision),
        target_kind: kind.symbol().to_owned(),
        mode: mneme_store::SuppressionMode::Forgotten,
        content_digest: None,
        generation,
    }
}

/// A raw `<class>:<local>` scope string that has not been parsed yet.
#[derive(Clone, Copy)]
struct RawScope<'a>(&'a str);

fn run_import_clones(
    vault_root: std::path::PathBuf,
    input: &str,
    scope: RawScope<'_>,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(input))?;
    import_clones_from_str(vault_root, &raw, scope, actor, idempotency_key)
}

fn import_clones_from_str(
    vault_root: std::path::PathBuf,
    raw: &str,
    scope: RawScope<'_>,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let work = prepare_clone_import(vault_root, raw, scope)?;
    let outcome = apply_clone_import(work, raw, actor, idempotency_key)?;
    print_clone_import(&outcome)?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct CloneImportWork {
    workspace: mneme_store::Workspace,
    status: mneme_store::WorkspaceStatus,
    scope: mneme_core::ScopeId,
    drafts: Vec<mneme_store::RecordDraft>,
    stats: oracle::VeinImportStats,
}

struct CloneImportOutcome {
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    records_written: usize,
    stats: oracle::VeinImportStats,
}

struct CloneImportCommit<'a> {
    base: mneme_core::WorkspaceRevisionId,
    scope: &'a mneme_core::ScopeId,
    raw: &'a str,
    actor: String,
    idempotency_key: Option<String>,
    drafts: Vec<mneme_store::RecordDraft>,
}

fn prepare_clone_import(
    vault_root: std::path::PathBuf,
    raw: &str,
    scope: RawScope<'_>,
) -> Result<CloneImportWork, crate::CliError> {
    let report = oracle::parse_vein_report(raw).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(scope.0)?;
    let workspace = crate::open_workspace(&vault_root)?;
    let status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = status.sequence.saturating_add(1);
    let existing = load_vein_existing_records(&workspace, &scope)?;
    let (drafts, stats) = oracle::build_vein_drafts(&report, &existing, &scope, next_sequence);
    Ok(CloneImportWork {
        workspace,
        status,
        scope,
        drafts,
        stats,
    })
}

fn apply_clone_import(
    work: CloneImportWork,
    raw: &str,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<CloneImportOutcome, crate::CliError> {
    if work.drafts.is_empty() {
        let base = work.status.revision;
        return Ok(work.into_outcome(base, false));
    }
    work.commit(raw, actor, idempotency_key)
}

impl CloneImportWork {
    fn into_outcome(
        self,
        revision: mneme_core::WorkspaceRevisionId,
        committed: bool,
    ) -> CloneImportOutcome {
        clone_import_outcome(
            self.scope.to_string(),
            committed,
            revision,
            self.drafts.len(),
            self.stats,
        )
    }

    fn commit(
        mut self,
        raw: &str,
        actor: String,
        idempotency_key: Option<String>,
    ) -> Result<CloneImportOutcome, crate::CliError> {
        let records_written = self.drafts.len();
        let scope_text = self.scope.to_string();
        let revision = self.apply_commit(raw, actor, idempotency_key)?;
        Ok(clone_import_outcome(
            scope_text,
            true,
            revision,
            records_written,
            self.stats,
        ))
    }

    fn apply_commit(
        &mut self,
        raw: &str,
        actor: String,
        idempotency_key: Option<String>,
    ) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
        let commit = CloneImportCommit {
            base: self.status.revision,
            scope: &self.scope,
            raw,
            actor,
            idempotency_key,
            drafts: std::mem::take(&mut self.drafts),
        };
        commit_clone_import(&mut self.workspace, commit)
    }
}

fn clone_import_outcome(
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    records_written: usize,
    stats: oracle::VeinImportStats,
) -> CloneImportOutcome {
    CloneImportOutcome {
        scope_text,
        committed,
        revision,
        records_written,
        stats,
    }
}

fn commit_clone_import(
    workspace: &mut mneme_store::Workspace,
    commit: CloneImportCommit<'_>,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    let outcome = workspace
        .commit(commit.into_command())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(outcome.revision)
}

impl<'a> CloneImportCommit<'a> {
    fn into_command(self) -> mneme_store::CommitCommand {
        let idempotency_key = self.idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(self.raw.as_bytes());
            format!("import-clones:{}:{}", self.scope, digest.to_hex())
        });
        mneme_store::CommitCommand {
            base: self.base,
            actor: self.actor,
            scope: self.scope.clone(),
            idempotency_key,
            records: self.drafts,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        }
    }
}

fn print_clone_import(outcome: &CloneImportOutcome) -> Result<(), crate::CliError> {
    crate::print_json(&serde_json::json!({
        "scope": outcome.scope_text.as_str(),
        "committed": outcome.committed,
        "revision": outcome.revision.to_hex(),
        "matchesRead": outcome.stats.matches_read,
        "proposedCloneRelations": outcome.stats.clone_relations,
        "proposals": outcome.stats.proposals,
        "recordsWritten": outcome.records_written,
    }))
}

fn load_vein_existing_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let entity_rows = query_entities_paged(workspace, Some(scope), None)?;
    let mut records = current_records(workspace, entity_rows)?;
    for rel_type in ["ast_clone_of", "in_repo"] {
        records.extend(current_relation_records(workspace, scope, rel_type)?);
    }
    Ok(records)
}

fn current_records(
    workspace: &mneme_store::Workspace,
    metas: Vec<mneme_store::EntityMetadata>,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let mut records = Vec::with_capacity(metas.len());
    for meta in metas {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            records.push(rec);
        }
    }
    Ok(records)
}

fn current_relation_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    rel_type: &str,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let mut records = Vec::with_capacity(metadata_page_capacity());
    for meta in query_relations_paged(workspace, Some(scope), Some(rel_type))? {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            if rel_type == "ast_clone_of" {
                let prop_id =
                    oracle::det_record_id(&format!("code:proposal:ast_clone_of:{}", rec.record_id));
                if let Some(prop) = lookup_current_record(workspace, prop_id)? {
                    records.push(prop);
                }
            }
            records.push(rec);
        }
    }
    Ok(records)
}

fn run_ingest_oracle(req: OracleRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(&req.input))?;
    let detected = detect_oracle_format(req.kind, &raw)?;
    if detected == oracle::InputFormat::Vein {
        return import_vein_oracle(req, &raw);
    }
    let verdicts = parse_oracle_verdicts(detected, &raw)?;
    let timestamp = oracle_timestamp(req.at.as_deref())?;
    let session = open_oracle_session(&req)?;
    let (drafts, verdict_count) = build_oracle_drafts(&req, &session, &verdicts, timestamp)?;
    let ingest = commit_oracle_ingest(session, drafts, verdict_count, &raw, req)?;
    print_oracle_ingest(&ingest)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn import_vein_oracle(
    req: OracleRequest,
    raw: &str,
) -> Result<std::process::ExitCode, crate::CliError> {
    import_clones_from_str(
        req.vault_root,
        raw,
        RawScope(req.scope.as_str()),
        req.actor,
        req.idempotency_key,
    )
}

struct OracleSession {
    workspace: mneme_store::Workspace,
    status: mneme_store::WorkspaceStatus,
    scope: mneme_core::ScopeId,
    next_sequence: u64,
}

fn open_oracle_session(req: &OracleRequest) -> Result<OracleSession, crate::CliError> {
    let scope = crate::parse_scope_id(&req.scope)?;
    let workspace = crate::open_workspace(&req.vault_root)?;
    let status = workspace_status(&workspace)?;
    let next_sequence = status.sequence.saturating_add(1);
    Ok(OracleSession {
        workspace,
        status,
        scope,
        next_sequence,
    })
}

fn build_oracle_drafts(
    req: &OracleRequest,
    session: &OracleSession,
    verdicts: &[oracle::ParsedVerdict],
    timestamp: mneme_core::Timestamp,
) -> Result<(Vec<mneme_store::RecordDraft>, u64), crate::CliError> {
    let existing = load_oracle_existing_records(
        &session.workspace,
        &session.scope,
        verdicts,
        req.repo.as_deref(),
        req.git_rev.as_deref(),
    )?;
    let context = oracle_verdict_context(req, session, timestamp);
    Ok(oracle::build_verdict_drafts(verdicts, &existing, &context))
}

fn oracle_verdict_context<'a>(
    req: &'a OracleRequest,
    session: &'a OracleSession,
    timestamp: mneme_core::Timestamp,
) -> oracle::VerdictContext<'a> {
    oracle::VerdictContext {
        scope: &session.scope,
        repo_name: req.repo.as_deref(),
        git_rev: req.git_rev.as_deref(),
        timestamp,
        next_sequence: session.next_sequence,
    }
}

struct OracleIngest {
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    verdict_count: u64,
    records_written: usize,
}

struct OracleCommitIdentity {
    actor: String,
    idempotency_key: String,
}

fn commit_oracle_ingest(
    session: OracleSession,
    drafts: Vec<mneme_store::RecordDraft>,
    verdict_count: u64,
    raw: &str,
    req: OracleRequest,
) -> Result<OracleIngest, crate::CliError> {
    let records_written = drafts.len();
    let is_committed = records_written != 0;
    let scope_text = session.scope.to_string();
    let revision = commit_oracle_if_ingested(session, drafts, raw, req)?;
    Ok(oracle_ingest_outcome(
        scope_text,
        is_committed,
        revision,
        verdict_count,
        records_written,
    ))
}

fn commit_oracle_if_ingested(
    session: OracleSession,
    drafts: Vec<mneme_store::RecordDraft>,
    raw: &str,
    req: OracleRequest,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    if drafts.is_empty() {
        return Ok(session.status.revision);
    }
    let key = oracle_ingest_key(req.idempotency_key, &session.scope, raw);
    let identity = OracleCommitIdentity {
        actor: req.actor,
        idempotency_key: key,
    };
    apply_oracle_commit(session, drafts, identity)
}

fn oracle_ingest_outcome(
    scope_text: String,
    committed: bool,
    revision: mneme_core::WorkspaceRevisionId,
    verdict_count: u64,
    records_written: usize,
) -> OracleIngest {
    OracleIngest {
        scope_text,
        committed,
        revision,
        verdict_count,
        records_written,
    }
}

fn oracle_ingest_key(
    idempotency_key: Option<String>,
    scope: &mneme_core::ScopeId,
    raw: &str,
) -> String {
    idempotency_key.unwrap_or_else(|| {
        let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
        format!("ingest-oracle:{scope}:{}", digest.to_hex())
    })
}

fn apply_oracle_commit(
    mut session: OracleSession,
    drafts: Vec<mneme_store::RecordDraft>,
    identity: OracleCommitIdentity,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    commit_oracle(
        &mut session.workspace,
        OracleCommitPlan {
            base: session.status.revision,
            actor: identity.actor,
            scope: session.scope,
            idempotency_key: identity.idempotency_key,
            records: drafts,
        },
    )
}

fn print_oracle_ingest(ingest: &OracleIngest) -> Result<(), crate::CliError> {
    crate::print_json(&serde_json::json!({
        "scope": ingest.scope_text.as_str(),
        "committed": ingest.committed,
        "revision": ingest.revision.to_hex(),
        "verdictsIngested": ingest.verdict_count,
        "recordsWritten": ingest.records_written,
    }))
}

fn detect_oracle_format(
    kind: oracle::InputFormat,
    raw: &str,
) -> Result<oracle::InputFormat, crate::CliError> {
    if kind == oracle::InputFormat::Auto {
        oracle::detect_format(raw).map_err(crate::CliError::Message)
    } else {
        Ok(kind)
    }
}

fn parse_oracle_verdicts(
    detected: oracle::InputFormat,
    raw: &str,
) -> Result<Vec<oracle::ParsedVerdict>, crate::CliError> {
    match detected {
        oracle::InputFormat::CargoTest => {
            oracle::parse_cargo_test(raw).map_err(crate::CliError::Message)
        }
        oracle::InputFormat::CargoOctet => {
            oracle::parse_cargo_octet(raw).map_err(crate::CliError::Message)
        }
        oracle::InputFormat::JustProofs => {
            let environment = oracle::ProofEnvironment::capture(std::env::var_os);
            oracle::parse_just_proofs(raw, &environment).map_err(crate::CliError::Message)
        }
        oracle::InputFormat::Auto | oracle::InputFormat::Vein => Ok(Vec::new()),
    }
}

fn oracle_timestamp(at: Option<&str>) -> Result<mneme_core::Timestamp, crate::CliError> {
    match at {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|msg| crate::CliError::Message(msg.to_owned())),
        None => crate::now_timestamp(),
    }
}

/// Inputs for one `ingest-oracle` commit decision.
struct OracleCommitPlan {
    base: mneme_core::WorkspaceRevisionId,
    actor: String,
    scope: mneme_core::ScopeId,
    idempotency_key: String,
    records: Vec<mneme_store::RecordDraft>,
}

fn commit_oracle(
    workspace: &mut mneme_store::Workspace,
    plan: OracleCommitPlan,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: plan.base,
            actor: plan.actor,
            scope: plan.scope,
            idempotency_key: plan.idempotency_key,
            records: plan.records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(outcome.revision)
}

fn load_oracle_existing_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    verdicts: &[oracle::ParsedVerdict],
    repo_name: Option<&str>,
    git_rev: Option<&str>,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let file_rows = query_entities_paged(workspace, Some(scope), Some("file"))?;
    let mut existing = OracleExistingRecords::new(file_rows.len());
    collect_oracle_file_entities(workspace, repo_name, file_rows, &mut existing)?;
    let file_entities = std::mem::take(&mut existing.file_entries)
        .into_iter()
        .collect();
    collect_oracle_verdicts(workspace, verdicts, git_rev, &file_entities, &mut existing)?;
    Ok(existing.records)
}

struct OracleExistingRecords {
    records: Vec<mneme_core::RecordEnvelope>,
    seen_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    file_entries: Vec<(String, mneme_core::RecordId)>,
}

impl OracleExistingRecords {
    fn new(file_rows: usize) -> Self {
        Self {
            records: Vec::with_capacity(file_rows.saturating_mul(2)),
            seen_ids: std::collections::BTreeSet::new(),
            file_entries: Vec::with_capacity(file_rows),
        }
    }

    fn insert_current(
        &mut self,
        workspace: &mneme_store::Workspace,
        record_id: mneme_core::RecordId,
    ) -> Result<(), crate::CliError> {
        if self.seen_ids.insert(record_id)
            && let Some(rec) = lookup_current_record(workspace, record_id)?
        {
            self.records.push(rec);
        }
        Ok(())
    }

    fn push_record(&mut self, rec: mneme_core::RecordEnvelope) {
        if self.seen_ids.insert(rec.record_id) {
            self.records.push(rec);
        }
    }
}

fn collect_oracle_file_entities(
    workspace: &mneme_store::Workspace,
    repo_name: Option<&str>,
    file_rows: Vec<mneme_store::EntityMetadata>,
    existing: &mut OracleExistingRecords,
) -> Result<(), crate::CliError> {
    for meta in file_rows {
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        collect_oracle_file_entity(workspace, repo_name, existing, rec)?;
    }
    Ok(())
}

fn collect_oracle_file_entity(
    workspace: &mneme_store::Workspace,
    repo_name: Option<&str>,
    existing: &mut OracleExistingRecords,
    rec: mneme_core::RecordEnvelope,
) -> Result<(), crate::CliError> {
    if oracle_file_matches(&rec, repo_name)
        && let Some(path) = prop_string(&rec, "path").map(str::to_owned)
        && let Some(repo) = prop_string(&rec, "repo").map(str::to_owned)
    {
        let src_id = oracle::det_record_id(&format!("code:source:{repo}:{path}"));
        existing.insert_current(workspace, src_id)?;
        existing.file_entries.push((path, rec.record_id));
    }
    existing.push_record(rec);
    Ok(())
}

fn oracle_file_matches(rec: &mneme_core::RecordEnvelope, repo_name: Option<&str>) -> bool {
    repo_name.is_none_or(|wanted| prop_string(rec, "repo") == Some(wanted))
}

fn collect_oracle_verdicts(
    workspace: &mneme_store::Workspace,
    verdicts: &[oracle::ParsedVerdict],
    git_rev: Option<&str>,
    file_entities: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    existing: &mut OracleExistingRecords,
) -> Result<(), crate::CliError> {
    let rev_tag = git_rev.unwrap_or("unpinned");
    for (idx, v) in verdicts.iter().enumerate() {
        collect_oracle_verdict(workspace, v, (rev_tag, idx), file_entities, existing)?;
    }
    Ok(())
}

fn collect_oracle_verdict(
    workspace: &mneme_store::Workspace,
    verdict: &oracle::ParsedVerdict,
    position: (&str, usize),
    file_entities: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    existing: &mut OracleExistingRecords,
) -> Result<(), crate::CliError> {
    let (rev_tag, idx) = position;
    let seed = oracle_verdict_seed(verdict, rev_tag, idx);
    let ep_id = oracle::det_record_id(&format!("ep:{seed}"));
    let ent_id = oracle::det_record_id(&format!("ent:{seed}"));
    existing.insert_current(workspace, ep_id)?;
    existing.insert_current(workspace, ent_id)?;
    if let Some(file) = verdict.file.as_deref()
        && let Some(&target_id) = file_entities.get(file)
    {
        let rel_id =
            oracle::det_record_id(&format!("code:rel:oracle_verdict:{ent_id}:{target_id}"));
        existing.insert_current(workspace, rel_id)?;
    }
    Ok(())
}

fn oracle_verdict_seed(verdict: &oracle::ParsedVerdict, rev_tag: &str, idx: usize) -> String {
    let file_tag = verdict.file.as_deref().unwrap_or("");
    let code_tag = verdict.code.as_deref().unwrap_or("");
    format!(
        "oracle:{}:{}:{rev_tag}:{file_tag}:{}:{code_tag}:{}:{idx}",
        verdict.tool,
        verdict.verdict,
        oracle::LineTag(verdict.line),
        verdict.summary
    )
}

/// Filter applied to document scopes while scanning for symbol references.
///
/// A filter is either one exact scope or one scope class,
/// and both forms are matched explicitly.
#[derive(Clone, Debug, PartialEq, Eq)]
// Exact scope and scope class must be checked separately.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum DocScopeFilter {
    Exact(mneme_core::ScopeId),
    Class(mneme_core::ScopeClass),
}

impl DocScopeFilter {
    fn matches(&self, scope: &mneme_core::ScopeId) -> bool {
        match self {
            DocScopeFilter::Exact(expected) => scope == expected,
            DocScopeFilter::Class(class) => scope.class() == *class,
        }
    }
}

fn parse_doc_scope_filters(
    primary: &mneme_core::ScopeId,
    extra: &[String],
) -> Result<Vec<DocScopeFilter>, crate::CliError> {
    let mut filters = vec![DocScopeFilter::Exact(primary.clone())];
    for raw in extra {
        let Some(filter) = parse_doc_scope_filter(raw)? else {
            continue;
        };
        if !filters.contains(&filter) {
            filters.push(filter);
        }
    }
    Ok(filters)
}

fn parse_doc_scope_filter(raw: &str) -> Result<Option<DocScopeFilter>, crate::CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if let Some(class_str) = trimmed.strip_suffix(":*") {
        let class = mneme_core::ScopeClass::parse(class_str).ok_or_else(|| {
            crate::CliError::Message(format!("unknown doc scope class {class_str:?}"))
        })?;
        return Ok(Some(DocScopeFilter::Class(class)));
    }
    Ok(Some(DocScopeFilter::Exact(crate::parse_scope_id(trimmed)?)))
}

fn query_scanned_documents(
    workspace: &mneme_store::Workspace,
    filters: &[DocScopeFilter],
) -> Result<Vec<mneme_store::DocumentMetadata>, crate::CliError> {
    let has_class_filter = filters
        .iter()
        .any(|filter| matches!(filter, DocScopeFilter::Class(_)));
    if has_class_filter {
        documents_matching_filters(workspace, filters)
    } else {
        documents_in_exact_scopes(workspace, filters)
    }
}

fn documents_matching_filters(
    workspace: &mneme_store::Workspace,
    filters: &[DocScopeFilter],
) -> Result<Vec<mneme_store::DocumentMetadata>, crate::CliError> {
    let all = query_documents_paged(workspace, None)?;
    Ok(all
        .into_iter()
        .filter(|doc| filters.iter().any(|filter| filter.matches(&doc.scope)))
        .collect())
}

fn documents_in_exact_scopes(
    workspace: &mneme_store::Workspace,
    filters: &[DocScopeFilter],
) -> Result<Vec<mneme_store::DocumentMetadata>, crate::CliError> {
    let mut docs = Vec::with_capacity(metadata_page_capacity());
    let mut seen = std::collections::BTreeSet::new();
    for filter in filters {
        if let DocScopeFilter::Exact(scope) = filter {
            for doc in query_documents_paged(workspace, Some(scope))? {
                if seen.insert(doc.record_id) {
                    docs.push(doc);
                }
            }
        }
    }
    Ok(docs)
}

fn read_document_text(
    workspace: &mneme_store::Workspace,
    doc: &mneme_store::DocumentMetadata,
) -> Option<String> {
    let src_id = doc.source_revision_id?;
    let src_rec = lookup_current_record(workspace, src_id).ok()??;
    let content_val = src_rec.payload.get("content")?;
    let mneme_core::SourceContent::Retained(retained) =
        mneme_core::SourceContent::from_value(content_val, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(workspace.root(), retained.digest()).ok()?;
    String::from_utf8(bytes).ok()
}

fn pick_fresh_record_id(
    workspace: &mneme_store::Workspace,
    base_seed: &str,
    next_sequence: u64,
) -> mneme_core::RecordId {
    let candidate = oracle::det_record_id(base_seed);
    if matches!(
        workspace.current_record(candidate),
        Err(mneme_store::Failure::RetentionSuppressed { .. })
    ) {
        oracle::det_record_id(&format!("{base_seed}:seq:{next_sequence}"))
    } else {
        candidate
    }
}

struct DocRefContext<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    next_sequence: u64,
}

type DocRefIndex = std::collections::BTreeMap<String, mneme_core::RecordEnvelope>;
type DocRelIndex = std::collections::BTreeMap<
    (mneme_core::RecordId, mneme_core::RecordId),
    mneme_core::RecordEnvelope,
>;

struct DocRefAccum {
    drafts: Vec<mneme_store::RecordDraft>,
    emitted: std::collections::BTreeSet<mneme_core::RecordId>,
    scanned_doc_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    desired_ref_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    desired_rel_ids: std::collections::BTreeSet<mneme_core::RecordId>,
    existing_refs: std::collections::BTreeMap<mneme_core::RecordId, DocRefIndex>,
    existing_rels: DocRelIndex,
}

impl DocRefAccum {
    fn new(
        existing_refs: std::collections::BTreeMap<mneme_core::RecordId, DocRefIndex>,
        existing_rels: DocRelIndex,
    ) -> Self {
        Self {
            drafts: Vec::new(),
            emitted: std::collections::BTreeSet::new(),
            scanned_doc_ids: std::collections::BTreeSet::new(),
            desired_ref_ids: std::collections::BTreeSet::new(),
            desired_rel_ids: std::collections::BTreeSet::new(),
            existing_refs,
            existing_rels,
        }
    }
}

fn link_document_symbol_refs(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    doc_filters: &[DocScopeFilter],
    next_sequence: u64,
    tombstones: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
) -> Result<Vec<mneme_store::RecordDraft>, crate::CliError> {
    let scanned_docs = query_scanned_documents(workspace, doc_filters)?;
    let context = DocRefContext {
        workspace,
        scope,
        next_sequence,
    };
    let mut accum = DocRefAccum::new(
        index_doc_symbol_refs(workspace, scope)?,
        index_doc_symbol_rels(workspace, scope)?,
    );
    for doc in &scanned_docs {
        scan_document_refs(&context, doc, &mut accum)?;
    }
    let removed_refs = tombstone_removed_refs(&context, &accum, tombstones)?;
    tombstone_removed_rels(&context, &accum, &removed_refs, tombstones)?;
    Ok(accum.drafts)
}

fn scan_document_refs(
    context: &DocRefContext<'_>,
    doc: &mneme_store::DocumentMetadata,
    accum: &mut DocRefAccum,
) -> Result<(), crate::CliError> {
    let Some(text) = read_document_text(context.workspace, doc) else {
        return Ok(());
    };
    accum.scanned_doc_ids.insert(doc.record_id);
    for token in extract_doc_symbol_tokens(&text) {
        scan_document_token(context, doc, &token, accum)?;
    }
    Ok(())
}

fn scan_document_token(
    context: &DocRefContext<'_>,
    doc: &mneme_store::DocumentMetadata,
    token: &str,
    accum: &mut DocRefAccum,
) -> Result<(), crate::CliError> {
    let ref_id = resolve_doc_ref_id(context, doc, token, accum)?;
    accum.desired_ref_ids.insert(ref_id);
    let rel_id = resolve_doc_rel_id(context, doc, ref_id, accum)?;
    accum.desired_rel_ids.insert(rel_id);
    Ok(())
}

fn resolve_doc_ref_id(
    context: &DocRefContext<'_>,
    doc: &mneme_store::DocumentMetadata,
    token: &str,
    accum: &mut DocRefAccum,
) -> Result<mneme_core::RecordId, crate::CliError> {
    if let Some(existing) = existing_doc_ref_id(accum, doc.record_id, token) {
        return Ok(existing);
    }
    Ok(fresh_doc_ref_id(context, doc, token, accum))
}

fn existing_doc_ref_id(
    accum: &DocRefAccum,
    doc_id: mneme_core::RecordId,
    token: &str,
) -> Option<mneme_core::RecordId> {
    accum
        .existing_refs
        .get(&doc_id)
        .and_then(|refs| refs.get(token))
        .map(|env| env.record_id)
}

fn fresh_doc_ref_id(
    context: &DocRefContext<'_>,
    doc: &mneme_store::DocumentMetadata,
    token: &str,
    accum: &mut DocRefAccum,
) -> mneme_core::RecordId {
    let fresh_id = pick_fresh_record_id(
        context.workspace,
        &format!("code:docref:{}:{token}", doc.record_id),
        context.next_sequence,
    );
    if accum.emitted.insert(fresh_id) {
        let draft = doc_ref_draft(doc, token, context.scope, fresh_id, context.next_sequence);
        accum.drafts.push(draft);
    }
    fresh_id
}

fn resolve_doc_rel_id(
    context: &DocRefContext<'_>,
    doc: &mneme_store::DocumentMetadata,
    ref_id: mneme_core::RecordId,
    accum: &mut DocRefAccum,
) -> Result<mneme_core::RecordId, crate::CliError> {
    if let Some(existing) = existing_doc_rel_id(accum, doc.record_id, ref_id) {
        return Ok(existing);
    }
    Ok(fresh_doc_rel_id(context, doc, ref_id, accum))
}

fn existing_doc_rel_id(
    accum: &DocRefAccum,
    doc_id: mneme_core::RecordId,
    ref_id: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    accum
        .existing_rels
        .get(&(doc_id, ref_id))
        .map(|env| env.record_id)
}

fn fresh_doc_rel_id(
    context: &DocRefContext<'_>,
    doc: &mneme_store::DocumentMetadata,
    ref_id: mneme_core::RecordId,
    accum: &mut DocRefAccum,
) -> mneme_core::RecordId {
    let fresh_rel = pick_fresh_record_id(
        context.workspace,
        &format!("code:rel:references_symbol:{}:{ref_id}", doc.record_id),
        context.next_sequence,
    );
    if accum.emitted.insert(fresh_rel) {
        let draft = doc_rel_draft(doc, ref_id, context.scope, fresh_rel, context.next_sequence);
        accum.drafts.push(draft);
    }
    fresh_rel
}

fn tombstone_removed_refs(
    context: &DocRefContext<'_>,
    accum: &DocRefAccum,
    tombstones: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
) -> Result<std::collections::BTreeSet<mneme_core::RecordId>, crate::CliError> {
    let mut removed = std::collections::BTreeSet::new();
    for (doc_id, refs) in &accum.existing_refs {
        for ref_env in refs.values() {
            if accum.desired_ref_ids.contains(&ref_env.record_id) {
                continue;
            }
            if document_ref_removed(context.workspace, *doc_id, accum)? {
                removed.insert(ref_env.record_id);
                tombstones.insert(ref_env.record_id, (ref_env.revision_id, ref_env.kind));
            }
        }
    }
    Ok(removed)
}

fn document_ref_removed(
    workspace: &mneme_store::Workspace,
    doc_id: mneme_core::RecordId,
    accum: &DocRefAccum,
) -> Result<bool, crate::CliError> {
    let is_doc_removed = !accum.scanned_doc_ids.contains(&doc_id)
        && lookup_current_record(workspace, doc_id)?.is_none();
    Ok(accum.scanned_doc_ids.contains(&doc_id) || is_doc_removed)
}

fn tombstone_removed_rels(
    context: &DocRefContext<'_>,
    accum: &DocRefAccum,
    removed_refs: &std::collections::BTreeSet<mneme_core::RecordId>,
    tombstones: &mut std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
) -> Result<(), crate::CliError> {
    for ((doc_id, ref_id), rel_env) in &accum.existing_rels {
        if accum.desired_rel_ids.contains(&rel_env.record_id) {
            continue;
        }
        let is_doc_removed = !accum.scanned_doc_ids.contains(doc_id)
            && lookup_current_record(context.workspace, *doc_id)?.is_none();
        if removed_refs.contains(ref_id) || accum.scanned_doc_ids.contains(doc_id) || is_doc_removed
        {
            tombstones.insert(rel_env.record_id, (rel_env.revision_id, rel_env.kind));
        }
    }
    Ok(())
}

fn index_doc_symbol_refs(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<std::collections::BTreeMap<mneme_core::RecordId, DocRefIndex>, crate::CliError> {
    let mut refs: std::collections::BTreeMap<mneme_core::RecordId, DocRefIndex> =
        std::collections::BTreeMap::new();
    for meta in query_entities_paged(workspace, Some(scope), Some("symbol_ref"))? {
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        let Some((doc_id, symbol)) = doc_symbol_ref_key(&rec) else {
            continue;
        };
        refs.entry(doc_id).or_default().insert(symbol, rec);
    }
    Ok(refs)
}

fn doc_symbol_ref_key(rec: &mneme_core::RecordEnvelope) -> Option<(mneme_core::RecordId, String)> {
    let doc_id =
        prop_string(rec, "document").and_then(|hex| mneme_core::RecordId::from_hex(hex).ok())?;
    let symbol = prop_string(rec, "symbol")?.to_owned();
    Some((doc_id, symbol))
}

fn index_doc_symbol_rels(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<
    std::collections::BTreeMap<
        (mneme_core::RecordId, mneme_core::RecordId),
        mneme_core::RecordEnvelope,
    >,
    crate::CliError,
> {
    let rels = query_relations_paged(workspace, Some(scope), Some("references_symbol"))?
        .into_iter()
        .map(|meta| lookup_current_record(workspace, meta.record_id))
        .collect::<Result<Vec<_>, crate::CliError>>()?
        .into_iter()
        .flatten()
        .filter_map(|rec| {
            let doc_id = extract_ref_target(&rec, "from")?;
            let ref_id = extract_ref_target(&rec, "to")?;
            Some(((doc_id, ref_id), rec))
        })
        .collect();
    Ok(rels)
}

fn doc_ref_draft(
    doc: &mneme_store::DocumentMetadata,
    token: &str,
    scope: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
    next_sequence: u64,
) -> mneme_store::RecordDraft {
    let payload = doc_ref_payload(doc, token);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id,
        revision_id: oracle::det_revision_id(&format!(
            "code:docref-rev:{record_id}:seq:{next_sequence}"
        )),
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn doc_ref_payload(doc: &mneme_store::DocumentMetadata, token: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("symbol_ref"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(token),
        ),
        (
            mneme_core::Symbol::from("properties"),
            doc_ref_properties(doc, token),
        ),
    ])
}

fn doc_ref_properties(doc: &mneme_store::DocumentMetadata, token: &str) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("document"),
            mneme_core::Value::string(doc.record_id.to_hex()),
        ),
        (
            mneme_core::Symbol::from("document-scope"),
            mneme_core::Value::string(doc.scope.to_string()),
        ),
        (
            mneme_core::Symbol::from("symbol"),
            mneme_core::Value::string(token),
        ),
    ])
}

fn doc_rel_draft(
    doc: &mneme_store::DocumentMetadata,
    ref_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
    next_sequence: u64,
) -> mneme_store::RecordDraft {
    let payload = doc_rel_payload(doc, ref_id);
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id,
        revision_id: oracle::det_revision_id(&format!(
            "code:rel-rev:{record_id}:seq:{next_sequence}"
        )),
        predecessor: None,
        scope: scope.clone(),
        payload,
    }
}

fn doc_rel_payload(
    doc: &mneme_store::DocumentMetadata,
    ref_id: mneme_core::RecordId,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol("references_symbol"),
        ),
        (mneme_core::Symbol::from("from"), doc_rel_source(doc)),
        (
            mneme_core::Symbol::from("to"),
            oracle::local_entity_ref(ref_id),
        ),
        (mneme_core::Symbol::from("properties"), doc_rel_properties()),
    ])
}

fn doc_rel_source(doc: &mneme_store::DocumentMetadata) -> mneme_core::Value {
    mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![
            doc.record_id.to_value(),
            mneme_core::Value::symbol("document"),
        ],
    )
}

fn doc_rel_properties() -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("status"),
        mneme_core::Value::symbol("observed"),
    )])
}

/// Classification of one inline backtick span at a scan position.
///
/// The scanner must distinguish a complete span, an
/// unterminated tail, and ordinary text for every scanned position.
// The reference scanner must consume or stop on each token kind.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum InlineSpan<'a> {
    Complete { end: usize, content: &'a str },
    Unterminated,
    NotSpan,
}

fn inline_span(text: &str, idx: usize) -> InlineSpan<'_> {
    let span_start = idx.saturating_add(1);
    let Some(rest) = text.get(span_start..) else {
        return InlineSpan::Unterminated;
    };
    let Some(end) = rest.find('`') else {
        return InlineSpan::NotSpan;
    };
    let span_end = span_start.saturating_add(end);
    let Some(content) = text.get(span_start..span_end) else {
        return InlineSpan::Unterminated;
    };
    InlineSpan::Complete {
        end: span_end.saturating_add(1),
        content,
    }
}

fn fenced_block_end(bytes: &[u8], text: &str, idx: usize) -> Option<Option<usize>> {
    let fence_start = idx.saturating_add(3);
    if bytes.get(idx..fence_start) != Some(b"```") {
        return None;
    }
    let Some(rest) = text.get(fence_start..) else {
        return Some(None);
    };
    let Some(end) = rest.find("```") else {
        return Some(None);
    };
    Some(Some(fence_start.saturating_add(end).saturating_add(3)))
}

/// Control-flow step returned by backtick scanning.
///
/// The scan loop consumes exactly these three decisions,
/// so a new step must be handled by the loop rather than fall through.
// Each scanner step selects a distinct cursor transition.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ScanStep {
    Continue(usize),
    Stop,
    Advance,
}

fn scan_backtick(
    bytes: &[u8],
    text: &str,
    idx: usize,
    tokens: &mut std::collections::BTreeSet<String>,
) -> ScanStep {
    if let Some(end) = fenced_block_end(bytes, text, idx) {
        return match end {
            Some(next) => ScanStep::Continue(next),
            None => ScanStep::Stop,
        };
    }
    match inline_span(text, idx) {
        InlineSpan::Complete { end, content } => {
            admit_inline_span(content, tokens);
            ScanStep::Continue(end)
        }
        InlineSpan::Unterminated => ScanStep::Stop,
        InlineSpan::NotSpan => ScanStep::Advance,
    }
}

fn admit_inline_span(content: &str, tokens: &mut std::collections::BTreeSet<String>) {
    let clean = content.trim().trim_end_matches("()");
    if is_code_symbol_token(clean) {
        tokens.insert(clean.to_owned());
    }
}

fn extract_doc_symbol_tokens(text: &str) -> std::collections::BTreeSet<String> {
    let mut tokens = std::collections::BTreeSet::new();
    let bytes = text.as_bytes();
    let mut idx = 0_usize;
    while idx < bytes.len() {
        if bytes[idx] == b'`' {
            match scan_backtick(bytes, text, idx, &mut tokens) {
                ScanStep::Continue(next) => {
                    idx = next;
                    continue;
                }
                ScanStep::Stop => break,
                ScanStep::Advance => {}
            }
        }
        idx = idx.saturating_add(1);
    }
    tokens
}

fn is_code_symbol_token(token: &str) -> bool {
    if token.is_empty() || token.len() > 128 || token.contains(char::is_whitespace) {
        return false;
    }
    token.contains('_')
        || token.contains("::")
        || treesitter::LanguageKind::is_doc_symbol_token(token)
}

fn symbol_record_id(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    sym: &treesitter::ParsedSymbol,
) -> mneme_core::RecordId {
    oracle::det_record_id(&format!(
        "code:sym:{repo_name}:{}:{}:{}",
        parsed.path,
        sym.kind.as_str(),
        sym.qualified_name
    ))
}

fn build_repo_payload(
    repo_name: &str,
    repo_root: &std::path::Path,
    git_rev: git::Rev<'_>,
    file_count: usize,
) -> mneme_core::Payload {
    let props = repo_properties(repo_name, repo_root, git_rev, file_count);
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("repo"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn repo_properties(
    repo_name: &str,
    repo_root: &std::path::Path,
    git_rev: git::Rev<'_>,
    file_count: usize,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("code:repo:{repo_name}")),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("indexed-files"),
            mneme_core::Value::string(file_count.to_string()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo-root"),
            mneme_core::Value::string(repo_root.display().to_string()),
        ),
    ])
}

fn build_file_payload(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Payload {
    let path = parsed.path.as_str();
    let props = file_properties(repo_name, parsed, git_rev, src_pin, digest);
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("file"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(path.to_owned()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ])
}

fn file_properties(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(
        file_identity_properties(repo_name, parsed, git_rev, digest)
            .into_iter()
            .chain(file_source_properties(src_pin)),
    )
}

fn file_identity_properties(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    digest: mneme_core::ContentDigest,
) -> [(mneme_core::Symbol, mneme_core::Value); 6] {
    [
        (
            mneme_core::Symbol::from("content-digest"),
            mneme_core::Value::string(digest.to_hex()),
        ),
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("code:file:{repo_name}:{}", parsed.path.as_str())),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("language"),
            mneme_core::Value::string(parsed.language.as_str().to_owned()),
        ),
        (
            mneme_core::Symbol::from("path"),
            mneme_core::Value::string(parsed.path.as_str().to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
    ]
}

fn file_source_properties(
    src_pin: mneme_core::SourcePin,
) -> [(mneme_core::Symbol, mneme_core::Value); 1] {
    [(mneme_core::Symbol::from("source"), src_pin.to_value())]
}

struct SymbolBounds {
    span: mneme_core::SourceSpan,
    end_byte: i64,
    start_byte: i64,
    start_line: i64,
    end_line: i64,
}

struct SymbolLocation<'a> {
    path: git::RepoPath<'a>,
    git_rev: git::Rev<'a>,
}

fn build_symbol_payload(
    repo_name: &str,
    path: git::RepoPath<'_>,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
) -> Result<mneme_core::Payload, crate::CliError> {
    let props = symbol_payload_properties(repo_name, path, git_rev, src_pin, sym)?;
    Ok(mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol(sym.kind.as_str()),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(sym.qualified_name.clone()),
        ),
        (mneme_core::Symbol::from("properties"), props),
    ]))
}

fn symbol_payload_properties(
    repo_name: &str,
    path: git::RepoPath<'_>,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
) -> Result<mneme_core::Value, crate::CliError> {
    let bounds = symbol_bounds(sym)?;
    Ok(symbol_properties(
        repo_name,
        SymbolLocation { path, git_rev },
        src_pin,
        sym,
        &bounds,
    ))
}

fn symbol_bounds(sym: &treesitter::ParsedSymbol) -> Result<SymbolBounds, crate::CliError> {
    Ok(SymbolBounds {
        span: mneme_core::SourceSpan::new(sym.start_byte, sym.end_byte_inclusive)
            .map_err(|msg| crate::CliError::Message(msg.to_owned()))?,
        end_byte: try_symbol_i64(sym.end_byte_inclusive, "byte offset")?,
        start_byte: try_symbol_i64(sym.start_byte, "byte offset")?,
        start_line: try_symbol_i64(sym.start_line, "line")?,
        end_line: try_symbol_i64(sym.end_line, "line")?,
    })
}

fn symbol_external_id(
    repo_name: &str,
    path: git::RepoPath<'_>,
    sym: &treesitter::ParsedSymbol,
) -> String {
    format!(
        "code:sym:{repo_name}:{}:{}:{}",
        path.0,
        sym.kind.as_str(),
        sym.qualified_name
    )
}

fn symbol_properties(
    repo_name: &str,
    location: SymbolLocation<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
    bounds: &SymbolBounds,
) -> mneme_core::Value {
    let identity = symbol_identity_properties(repo_name, location, sym, bounds);
    mneme_core::Value::symbol_dictionary(
        identity
            .into_iter()
            .chain(symbol_value_properties(repo_name, src_pin, sym, bounds)),
    )
}

fn symbol_identity_properties(
    repo_name: &str,
    location: SymbolLocation<'_>,
    sym: &treesitter::ParsedSymbol,
    bounds: &SymbolBounds,
) -> [(mneme_core::Symbol, mneme_core::Value); 7] {
    [
        (
            mneme_core::Symbol::from("end-byte"),
            mneme_core::Value::integer(bounds.end_byte),
        ),
        (
            mneme_core::Symbol::from("end-line"),
            mneme_core::Value::integer(bounds.end_line),
        ),
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(symbol_external_id(repo_name, location.path, sym)),
        ),
        (
            mneme_core::Symbol::from("file"),
            mneme_core::Value::string(location.path.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(location.git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("name"),
            mneme_core::Value::string(sym.name.clone()),
        ),
        (
            mneme_core::Symbol::from("qualified-name"),
            mneme_core::Value::string(sym.qualified_name.clone()),
        ),
    ]
}

fn symbol_value_properties(
    repo_name: &str,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
    bounds: &SymbolBounds,
) -> [(mneme_core::Symbol, mneme_core::Value); 6] {
    [
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (mneme_core::Symbol::from("source"), src_pin.to_value()),
        (mneme_core::Symbol::from("span"), bounds.span.to_value()),
        (
            mneme_core::Symbol::from("start-byte"),
            mneme_core::Value::integer(bounds.start_byte),
        ),
        (
            mneme_core::Symbol::from("start-line"),
            mneme_core::Value::integer(bounds.start_line),
        ),
        (
            mneme_core::Symbol::from("visibility"),
            mneme_core::Value::symbol(sym.visibility.as_str()),
        ),
    ]
}

fn try_symbol_i64(value: u64, field: &str) -> Result<i64, crate::CliError> {
    i64::try_from(value)
        .map_err(|_| crate::CliError::Message(format!("symbol {field} exceeds i64")))
}

struct RelationOrigin<'a> {
    repo_name: &'a str,
    origin_file: &'a str,
}

fn insert_code_relation(
    out: &mut std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    origin: RelationOrigin<'_>,
) {
    let rel_id = oracle::det_record_id(&format!("code:rel:{rel_type}:{from}:{to}"));
    out.insert(rel_id, relation_payload(rel_type, from, to, origin));
}

fn relation_payload(
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    origin: RelationOrigin<'_>,
) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(rel_type),
        ),
        (
            mneme_core::Symbol::from("from"),
            oracle::local_entity_ref(from),
        ),
        (mneme_core::Symbol::from("to"), oracle::local_entity_ref(to)),
        (
            mneme_core::Symbol::from("properties"),
            relation_properties(&origin),
        ),
    ])
}

fn relation_properties(origin: &RelationOrigin<'_>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("origin-file"),
            mneme_core::Value::string(origin.origin_file.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(origin.repo_name.to_owned()),
        ),
    ])
}

fn indexed_symbol_from_envelope(
    path: &str,
    env: &mneme_core::RecordEnvelope,
) -> Option<treesitter::IndexedSymbolRef> {
    let kind_str = env
        .payload
        .get("entity-type")
        .and_then(mneme_core::Value::as_symbol)?;
    let kind = indexed_symbol_kind(kind_str.as_str())?;
    let name = prop_string(env, "name")?.to_owned();
    let qualified_name = prop_string(env, "qualified-name")?.to_owned();
    Some(treesitter::IndexedSymbolRef {
        record_id: env.record_id,
        file_path: path.to_owned(),
        kind,
        name,
        qualified_name,
    })
}

fn indexed_symbol_kind(kind_str: &str) -> Option<treesitter::SymbolKind> {
    match kind_str {
        "module" => Some(treesitter::SymbolKind::Module),
        "fn" => Some(treesitter::SymbolKind::Fn),
        "struct" => Some(treesitter::SymbolKind::Struct),
        "trait" => Some(treesitter::SymbolKind::Trait),
        "enum" => Some(treesitter::SymbolKind::Enum),
        "type" => Some(treesitter::SymbolKind::Type),
        "test" => Some(treesitter::SymbolKind::Test),
        _ => None,
    }
}

fn prop_string<'a>(env: &'a mneme_core::RecordEnvelope, key: &str) -> Option<&'a str> {
    env.payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|props| props.get(&mneme_core::Value::symbol(key)))
        .and_then(mneme_core::Value::as_string)
}

fn retained_digest_of(env: &mneme_core::RecordEnvelope) -> Option<mneme_core::ContentDigest> {
    let content = env.payload.get("content").and_then(|val| {
        mneme_core::SourceContent::from_value(val, &mneme_core::Path::root()).ok()
    })?;
    match content {
        mneme_core::SourceContent::Retained(retained) => Some(retained.digest()),
        mneme_core::SourceContent::Unavailable { .. } => None,
    }
}

fn extract_ref_target(
    env: &mneme_core::RecordEnvelope,
    field: &str,
) -> Option<mneme_core::RecordId> {
    let val = env.payload.get(field)?;
    let reference = mneme_core::Reference::from_value(val, &mneme_core::Path::root()).ok()?;
    reference.target()
}
