//! First-class code indexing, clone/oracle ingest, and standing Datalog
//! analysis (`mneme code index`, `mneme code import-clones`,
//! `mneme code ingest-oracle`).

pub(crate) mod git;
pub(crate) mod oracle;
pub(crate) mod treesitter;

use std::collections::{BTreeMap, BTreeSet};

/// Code indexing and analysis subcommands.
#[derive(clap::Subcommand)]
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum IndexMode {
    Incremental,
    Full,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CommitMode {
    Apply,
    DryRun,
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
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
        } => {
            let mode = if full {
                IndexMode::Full
            } else {
                IndexMode::Incremental
            };
            let commit_mode = if dry_run {
                CommitMode::DryRun
            } else {
                CommitMode::Apply
            };
            run_index(IndexRequest {
                vault_root,
                repo_root,
                scope,
                repo,
                rev,
                actor,
                idempotency_key,
                scip,
                doc_scopes,
                mode,
                commit_mode,
            })
        }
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
    }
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
    files_by_path: BTreeMap<String, mneme_core::RecordEnvelope>,
    sources_by_path: BTreeMap<String, mneme_core::RecordEnvelope>,
    symbols_by_file: BTreeMap<String, Vec<mneme_core::RecordEnvelope>>,
    relations_by_id: BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    bound_digests: BTreeSet<mneme_core::ContentDigest>,
}

fn lookup_current_record(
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
    let mut query = mneme_store::RelationQuery {
        scope: scope.cloned(),
        relation_type: relation_type.map(str::to_owned),
        from_id: None,
        to_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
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
    let mut state = ExistingRepoState {
        repo_record: None,
        files_by_path: BTreeMap::new(),
        sources_by_path: BTreeMap::new(),
        symbols_by_file: BTreeMap::new(),
        relations_by_id: BTreeMap::new(),
        bound_digests: BTreeSet::new(),
    };
    let prefix = format!("{repo_name}/");

    if let Some(repo_rec) = lookup_current_record(workspace, repo_entity_id)?
        && repo_rec.scope == *scope
        && repo_rec.kind == mneme_core::RecordKind::Entity
    {
        let prev_rev = prop_string(&repo_rec, "git-rev").map(str::to_owned);
        state.repo_record = Some((repo_rec.record_id, repo_rec.revision_id, prev_rev));
    }

    for meta in query_entities_paged(workspace, Some(scope), None)? {
        if meta.record_id == repo_entity_id
            || matches!(
                meta.entity_type.as_str(),
                "repo" | "paper" | "symbol_ref" | "oracle_verdict"
            )
        {
            continue;
        }
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        if prop_string(&rec, "repo") != Some(repo_name) {
            continue;
        }
        if meta.entity_type == "file" {
            let Some(path) = prop_string(&rec, "path").map(str::to_owned) else {
                continue;
            };
            let src_id = oracle::det_record_id(&format!("code:source:{repo_name}:{path}"));
            if let Some(src_rec) = lookup_current_record(workspace, src_id)?
                && src_rec.scope == *scope
                && src_rec.kind == mneme_core::RecordKind::SourceRevision
            {
                if let Some(digest) = retained_digest_of(&src_rec) {
                    state.bound_digests.insert(digest);
                }
                let rel = src_rec
                    .payload
                    .get("path-hint")
                    .and_then(mneme_core::Value::as_string)
                    .and_then(|hint| hint.strip_prefix(&prefix))
                    .unwrap_or(&path)
                    .to_owned();
                state.sources_by_path.insert(rel, src_rec);
            }
            state.files_by_path.insert(path, rec);
            continue;
        }
        if let Some(file_path) = prop_string(&rec, "file") {
            state
                .symbols_by_file
                .entry(file_path.to_owned())
                .or_default()
                .push(rec);
        }
    }

    for meta in query_relations_paged(workspace, Some(scope), None)? {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            state.relations_by_id.insert(rec.record_id, rec);
        }
    }

    Ok(state)
}

#[allow(unknown_lints)] // Octet structural exception: orchestrates git diff + AST index + atomic commit
fn run_index(req: IndexRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let inputs = prepare_index_inputs(&req)?;
    let mut opened = open_index_workspace(&req, &inputs.scope, &inputs.repo_name)?;
    let loaded = load_index_changes(&inputs, &opened, &req)?;
    let sym_table = build_repo_symbol_table(
        &inputs.repo_name,
        &opened.state,
        &loaded.parsed_files,
        &loaded.deleted_files,
    );
    let acc = build_index_accum(&inputs, &opened, &loaded, &sym_table, req.scip.as_deref())?;
    let retention = build_tombstone_retention(
        &inputs.repo_name,
        TombstoneClock {
            current_generation: opened.ws_status.eligibility_generation,
            next_sequence: opened.next_sequence,
        },
        &acc.tombstones,
    );
    let has_changes = !acc.drafts.is_empty() || retention.is_some();
    let records_written = acc.drafts.len();
    let is_dry_run = req.commit_mode == CommitMode::DryRun;
    let (is_committed, final_revision) = if req.commit_mode == CommitMode::Apply && has_changes {
        let revision = commit_index(
            &mut opened.workspace,
            IndexCommitRequest {
                base: opened.ws_status.revision,
                actor: req.actor,
                scope: &inputs.scope,
                idempotency_key: req.idempotency_key,
                repo_name: &inputs.repo_name,
                prev_rev: opened.prev_rev.as_deref(),
                new_rev: &inputs.new_rev,
                next_sequence: opened.next_sequence,
                records: acc.drafts,
                source_blobs: acc.source_blobs,
                retention,
            },
        )?;
        (true, revision)
    } else {
        (false, opened.ws_status.revision)
    };
    print_index_summary(IndexSummary {
        repo_name: &inputs.repo_name,
        scope: &inputs.scope,
        prev_rev: opened.prev_rev.as_deref(),
        new_rev: &inputs.new_rev,
        incremental: loaded.incremental,
        dry_run: is_dry_run,
        committed: is_committed,
        base_revision: opened.ws_status.revision,
        revision: final_revision,
        files_indexed: loaded.parsed_files.len(),
        files_deleted: loaded.deleted_files.len(),
        records_written,
        tombstoned_records: acc.tombstones.len(),
    })?;
    Ok(std::process::ExitCode::SUCCESS)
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
    let canonical_repo = std::fs::canonicalize(&req.repo_root).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot resolve repo root {}: {error}",
            req.repo_root.display()
        ))
    })?;
    let repo_name = req.repo.clone().unwrap_or_else(|| {
        canonical_repo
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("repo")
            .to_owned()
    });
    let new_rev = git::rev_parse(&canonical_repo, &req.rev).map_err(crate::CliError::Message)?;
    Ok(IndexInputs {
        scope,
        doc_scope_filters,
        canonical_repo,
        repo_name,
        new_rev,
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
    let workspace = if req.commit_mode == CommitMode::DryRun {
        mneme_store::Workspace::open_read_only(&req.vault_root, crate::workspace_config())
            .map_err(|error| crate::CliError::Message(error.to_string()))?
    } else {
        crate::open_workspace(&req.vault_root)?
    };
    let ws_status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = ws_status.sequence.saturating_add(1);
    let repo_entity_id = oracle::det_record_id(&format!("code:repo:{repo_name}"));
    let state = collect_existing_state_indexed(&workspace, scope, repo_name, repo_entity_id)?;
    let prev_rev = state
        .repo_record
        .as_ref()
        .and_then(|(_, _, rev)| rev.clone());
    Ok(OpenedIndex {
        workspace,
        ws_status,
        next_sequence,
        repo_entity_id,
        state,
        prev_rev,
    })
}

struct LoadedIndex {
    incremental: bool,
    deleted_files: Vec<String>,
    file_bytes: BTreeMap<String, Vec<u8>>,
    parsed_files: BTreeMap<String, treesitter::ParsedFile>,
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
    let (file_bytes, parsed_files) =
        load_changed_files(&inputs.canonical_repo, &inputs.new_rev, &changed_files)?;
    Ok(LoadedIndex {
        incremental,
        deleted_files,
        file_bytes,
        parsed_files,
    })
}

fn load_changed_files(
    canonical_repo: &std::path::Path,
    new_rev: &str,
    changed_files: &[String],
) -> Result<
    (
        BTreeMap<String, Vec<u8>>,
        BTreeMap<String, treesitter::ParsedFile>,
    ),
    crate::CliError,
> {
    let loaded = changed_files
        .iter()
        .map(|rel_path| {
            let bytes = git::read_blob_at_rev(
                canonical_repo,
                git::Rev(new_rev),
                git::RepoPath(rel_path.as_str()),
            )
            .map_err(crate::CliError::Message)?;
            let parsed =
                treesitter::parse_file(rel_path, &bytes).map_err(crate::CliError::Message)?;
            Ok::<_, crate::CliError>((rel_path.clone(), bytes, parsed))
        })
        .collect::<Result<Vec<_>, crate::CliError>>()?;
    let (byte_pairs, parsed_pairs): (
        Vec<(String, Vec<u8>)>,
        Vec<(String, treesitter::ParsedFile)>,
    ) = loaded
        .into_iter()
        .map(|(path, bytes, parsed)| ((path.clone(), bytes), (path, parsed)))
        .unzip();
    Ok((
        byte_pairs.into_iter().collect(),
        parsed_pairs.into_iter().collect(),
    ))
}

fn build_repo_symbol_table(
    repo_name: &str,
    state: &ExistingRepoState,
    parsed_files: &BTreeMap<String, treesitter::ParsedFile>,
    deleted_files: &[String],
) -> treesitter::RepoSymbolTable {
    let deleted_set: BTreeSet<&str> = deleted_files.iter().map(String::as_str).collect();
    let parsed_symbol_count = parsed_files
        .values()
        .map(|parsed| parsed.symbols.len())
        .sum::<usize>();
    let retained_symbol_count = state
        .symbols_by_file
        .iter()
        .filter(|(path, _)| {
            !deleted_set.contains(path.as_str()) && !parsed_files.contains_key(*path)
        })
        .map(|(_, envs)| envs.len())
        .sum::<usize>();
    let indexed_symbol_count = retained_symbol_count.saturating_add(parsed_symbol_count);
    let mut all_symbols: Vec<treesitter::IndexedSymbolRef> =
        Vec::with_capacity(indexed_symbol_count);
    let mut all_files: BTreeMap<String, mneme_core::RecordId> = state
        .files_by_path
        .iter()
        .filter(|(path, _)| {
            !deleted_set.contains(path.as_str()) && !parsed_files.contains_key(*path)
        })
        .map(|(path, env)| (path.clone(), env.record_id))
        .collect();
    all_files.extend(parsed_files.keys().map(|path| {
        (
            path.clone(),
            oracle::det_record_id(&format!("code:file:{repo_name}:{path}")),
        )
    }));
    for (path, envs) in &state.symbols_by_file {
        if deleted_set.contains(path.as_str()) || parsed_files.contains_key(path) {
            continue;
        }
        for env in envs {
            if let Some(sym_ref) = indexed_symbol_from_envelope(path, env) {
                all_symbols.push(sym_ref);
            }
        }
    }
    for (path, parsed) in parsed_files {
        for sym in &parsed.symbols {
            let sym_id = symbol_record_id(repo_name, parsed, sym);
            all_symbols.push(treesitter::IndexedSymbolRef {
                record_id: sym_id,
                file_path: path.clone(),
                kind: sym.kind,
                name: sym.name.clone(),
                qualified_name: sym.qualified_name.clone(),
            });
        }
    }
    treesitter::RepoSymbolTable::build(all_files, all_symbols)
}

struct IndexAccum {
    drafts: Vec<mneme_store::RecordDraft>,
    source_blobs: Vec<mneme_store::SourceBlobDraft>,
    staged_digests: BTreeSet<mneme_core::ContentDigest>,
    desired_relations: BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    replaced_file_origins: BTreeSet<String>,
    tombstones: BTreeMap<mneme_core::RecordId, (mneme_core::RevisionId, mneme_core::RecordKind)>,
    tombstoned_entities: BTreeSet<mneme_core::RecordId>,
}

struct IndexCapacity {
    symbols: usize,
    files: usize,
}

impl IndexAccum {
    fn new(staged_digests: BTreeSet<mneme_core::ContentDigest>, capacity: IndexCapacity) -> Self {
        Self {
            drafts: Vec::with_capacity(
                capacity
                    .symbols
                    .saturating_add(capacity.files.saturating_mul(2)),
            ),
            source_blobs: Vec::with_capacity(capacity.files),
            staged_digests,
            desired_relations: BTreeMap::new(),
            replaced_file_origins: BTreeSet::new(),
            tombstones: BTreeMap::new(),
            tombstoned_entities: BTreeSet::new(),
        }
    }
}

fn tombstone_deleted_files(
    state: &ExistingRepoState,
    deleted_files: &[String],
    acc: &mut IndexAccum,
) {
    acc.tombstoned_entities.extend(
        deleted_files
            .iter()
            .filter_map(|path| state.files_by_path.get(path))
            .map(|env| env.record_id),
    );
    acc.tombstoned_entities.extend(
        deleted_files
            .iter()
            .filter_map(|path| state.symbols_by_file.get(path))
            .flatten()
            .map(|env| env.record_id),
    );
    acc.tombstones.extend(
        deleted_files
            .iter()
            .flat_map(|path| {
                state
                    .files_by_path
                    .get(path)
                    .into_iter()
                    .chain(state.sources_by_path.get(path))
                    .chain(state.symbols_by_file.get(path).into_iter().flatten())
            })
            .map(|env| (env.record_id, (env.revision_id, env.kind))),
    );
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
    let parsed_symbol_count = loaded
        .parsed_files
        .values()
        .map(|parsed| parsed.symbols.len())
        .sum::<usize>();
    let mut acc = IndexAccum::new(
        opened.state.bound_digests.clone(),
        IndexCapacity {
            symbols: parsed_symbol_count,
            files: loaded.parsed_files.len(),
        },
    );
    tombstone_deleted_files(&opened.state, &loaded.deleted_files, &mut acc);
    let plan = IndexPlan {
        repo_name: &inputs.repo_name,
        scope: &inputs.scope,
        new_rev: &inputs.new_rev,
        next_sequence: opened.next_sequence,
        repo_entity_id: opened.repo_entity_id,
        canonical_repo: inputs.canonical_repo.as_path(),
        state: &opened.state,
        sym_table,
    };
    for (path, parsed) in &loaded.parsed_files {
        let bytes = loaded
            .file_bytes
            .get(path)
            .ok_or_else(|| crate::CliError::Message(format!("missing bytes for {path}")))?;
        emit_parsed_file(&plan, path, parsed, bytes, &mut acc)?;
    }
    apply_scip_overlay(
        scip,
        &loaded.parsed_files,
        sym_table,
        &inputs.repo_name,
        &mut acc,
    )?;
    reconcile_relation_drafts(&plan, &mut acc);
    tombstone_stale_relations(&plan, &mut acc);
    let doc_refs = link_document_symbol_refs(
        &opened.workspace,
        &inputs.scope,
        &inputs.doc_scope_filters,
        opened.next_sequence,
        &mut acc.tombstones,
    )?;
    acc.drafts.extend(doc_refs);
    let total_tracked = git::list_tracked_files(&inputs.canonical_repo, git::Rev(&inputs.new_rev))
        .map_err(crate::CliError::Message)?
        .len();
    if let Some(draft) = build_repo_update(&plan, total_tracked) {
        acc.drafts.push(draft);
    }
    Ok(acc)
}

fn emit_parsed_file(
    plan: &IndexPlan<'_>,
    path: &str,
    parsed: &treesitter::ParsedFile,
    bytes: &[u8],
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    acc.replaced_file_origins.insert(path.to_owned());
    let (src_pin, src_rev_for_file, digest) = emit_source_revision(plan, path, parsed, bytes, acc)?;
    let file_id = oracle::det_record_id(&format!("code:file:{}:{path}", plan.repo_name));
    let file_payload = build_file_payload(
        plan.repo_name,
        parsed,
        git::Rev(plan.new_rev),
        src_pin,
        digest,
    );
    let existing_file = plan.state.files_by_path.get(path);
    if existing_file.is_none_or(|e| e.payload != file_payload) {
        let file_rev = oracle::det_revision_id(&format!(
            "code:file-rev:{file_id}:{}:seq:{}:{src_rev_for_file}",
            plan.new_rev, plan.next_sequence
        ));
        acc.drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: file_id,
            revision_id: file_rev,
            predecessor: existing_file.map(|e| e.revision_id),
            scope: plan.scope.clone(),
            payload: file_payload,
        });
    }
    let file = FileEmit {
        path,
        parsed,
        file_id,
        src_pin,
    };
    emit_file_symbols(plan, &file, acc)?;
    insert_code_relation(
        &mut acc.desired_relations,
        "in_repo",
        file_id,
        plan.repo_entity_id,
        RelationOrigin {
            repo_name: plan.repo_name,
            origin_file: path,
        },
    );
    for edge in plan.sym_table.resolve_file_references(parsed) {
        insert_code_relation(
            &mut acc.desired_relations,
            edge.relation_type,
            edge.from,
            edge.to,
            RelationOrigin {
                repo_name: plan.repo_name,
                origin_file: &edge.origin_file,
            },
        );
    }
    Ok(())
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
    let file_id = oracle::det_record_id(&format!("code:file:{}:{path}", plan.repo_name));
    let src_id = oracle::det_record_id(&format!("code:source:{}:{path}", plan.repo_name));
    let existing_src = plan.state.sources_by_path.get(path);
    let is_src_unchanged = existing_src.is_some_and(|env| retained_digest_of(env) == Some(digest));
    if is_src_unchanged {
        let env = existing_src
            .ok_or_else(|| crate::CliError::Message("internal source cache mismatch".to_owned()))?;
        return Ok((
            mneme_core::SourcePin::new(env.record_id, env.revision_id),
            env.revision_id,
            digest,
        ));
    }
    let src_rev = oracle::det_revision_id(&format!(
        "code:source-rev:{}:{path}:{}:seq:{}:{}",
        plan.repo_name,
        plan.new_rev,
        plan.next_sequence,
        digest.to_hex()
    ));
    let media_sym = mneme_core::Symbol::from(parsed.language.media_type());
    let byte_len = u64::try_from(bytes.len())
        .map_err(|_| crate::CliError::Message(format!("source file {path} length exceeds u64")))?;
    let retained = mneme_core::RetainedSource::new(digest, byte_len, media_sym.clone())
        .map_err(|msg| crate::CliError::Message(msg.to_owned()))?;
    let src_payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("content"),
            mneme_core::SourceContent::Retained(retained).to_value(),
        ),
        (
            mneme_core::Symbol::from("acquisition"),
            mneme_core::Acquisition::Imported.to_value(),
        ),
        (
            mneme_core::Symbol::from("entity"),
            oracle::local_entity_ref(file_id),
        ),
        (
            mneme_core::Symbol::from("path-hint"),
            mneme_core::Value::string(format!("{}/{path}", plan.repo_name)),
        ),
    ]);
    acc.drafts.push(mneme_store::RecordDraft {
        schema_version: 5,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: src_id,
        revision_id: src_rev,
        predecessor: existing_src.map(|e| e.revision_id),
        scope: plan.scope.clone(),
        payload: src_payload,
    });
    if acc.staged_digests.insert(digest) {
        acc.source_blobs.push(mneme_store::SourceBlobDraft::inline(
            bytes.to_vec(),
            media_sym,
        ));
    }
    Ok((mneme_core::SourcePin::new(src_id, src_rev), src_rev, digest))
}

fn emit_file_symbols(
    plan: &IndexPlan<'_>,
    file: &FileEmit<'_>,
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    let mut kept_symbol_ids = BTreeSet::new();
    let existing_symbols: BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope> = plan
        .state
        .symbols_by_file
        .get(file.path)
        .map(|list| list.iter().map(|e| (e.record_id, e)).collect())
        .unwrap_or_default();
    for sym in &file.parsed.symbols {
        let sym_id = emit_symbol(plan, file, &existing_symbols, sym, acc)?;
        kept_symbol_ids.insert(sym_id);
    }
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
    Ok(())
}

fn emit_symbol(
    plan: &IndexPlan<'_>,
    file: &FileEmit<'_>,
    existing_symbols: &BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
    sym: &treesitter::ParsedSymbol,
    acc: &mut IndexAccum,
) -> Result<mneme_core::RecordId, crate::CliError> {
    let sym_id = symbol_record_id(plan.repo_name, file.parsed, sym);
    let sym_payload = build_symbol_payload(
        plan.repo_name,
        git::RepoPath(file.path),
        git::Rev(plan.new_rev),
        file.src_pin,
        sym,
    )?;
    let existing_sym = existing_symbols.get(&sym_id).copied();
    if existing_sym.is_none_or(|e| e.payload != sym_payload) {
        let sym_rev = oracle::det_revision_id(&format!(
            "code:sym-rev:{sym_id}:{}:seq:{}:{}:{}",
            plan.new_rev, plan.next_sequence, sym.start_byte, sym.end_byte_inclusive
        ));
        acc.drafts.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: sym_id,
            revision_id: sym_rev,
            predecessor: existing_sym.map(|e| e.revision_id),
            scope: plan.scope.clone(),
            payload: sym_payload,
        });
    }
    insert_symbol_relations(
        plan,
        file.path,
        SymbolRefIds {
            file_id: file.file_id,
            sym_id,
            repo_entity_id: plan.repo_entity_id,
        },
        sym,
        acc,
    );
    Ok(sym_id)
}

fn insert_symbol_relations(
    plan: &IndexPlan<'_>,
    path: &str,
    ids: SymbolRefIds,
    sym: &treesitter::ParsedSymbol,
    acc: &mut IndexAccum,
) {
    insert_code_relation(
        &mut acc.desired_relations,
        "in_file",
        ids.sym_id,
        ids.file_id,
        RelationOrigin {
            repo_name: plan.repo_name,
            origin_file: path,
        },
    );
    insert_code_relation(
        &mut acc.desired_relations,
        "in_repo",
        ids.sym_id,
        ids.repo_entity_id,
        RelationOrigin {
            repo_name: plan.repo_name,
            origin_file: path,
        },
    );
    let def_parent = sym
        .parent_qualified
        .as_deref()
        .and_then(|parent| {
            plan.sym_table
                .by_file_qname
                .get(path)
                .and_then(|by_qname| by_qname.get(parent))
        })
        .map_or(ids.file_id, |parent| parent.record_id);
    insert_code_relation(
        &mut acc.desired_relations,
        "defines",
        def_parent,
        ids.sym_id,
        RelationOrigin {
            repo_name: plan.repo_name,
            origin_file: path,
        },
    );
    if sym.visibility == treesitter::Visibility::Public {
        insert_code_relation(
            &mut acc.desired_relations,
            "exports",
            ids.file_id,
            ids.sym_id,
            RelationOrigin {
                repo_name: plan.repo_name,
                origin_file: path,
            },
        );
    }
}

fn apply_scip_overlay(
    scip: Option<&std::path::Path>,
    parsed_files: &BTreeMap<String, treesitter::ParsedFile>,
    sym_table: &treesitter::RepoSymbolTable,
    repo_name: &str,
    acc: &mut IndexAccum,
) -> Result<(), crate::CliError> {
    let Some(scip_path) = scip else {
        return Ok(());
    };
    let scip_text = std::fs::read_to_string(scip_path).map_err(|error| {
        crate::CliError::Message(format!("cannot read SCIP {}: {error}", scip_path.display()))
    })?;
    let parsed_syms_by_file: BTreeMap<String, Vec<treesitter::ParsedSymbol>> = parsed_files
        .iter()
        .map(|(path, parsed)| (path.clone(), parsed.symbols.clone()))
        .collect();
    let scip_edges = treesitter::extract_scip_edges(&scip_text, &parsed_syms_by_file, sym_table)
        .map_err(crate::CliError::Message)?;
    for edge in scip_edges {
        insert_code_relation(
            &mut acc.desired_relations,
            edge.relation_type,
            edge.from,
            edge.to,
            RelationOrigin {
                repo_name,
                origin_file: &edge.origin_file,
            },
        );
    }
    Ok(())
}

fn reconcile_relation_drafts(plan: &IndexPlan<'_>, acc: &mut IndexAccum) {
    for (rel_id, rel_payload) in &acc.desired_relations {
        let existing_rel = plan.state.relations_by_id.get(rel_id);
        if existing_rel.is_none_or(|e| e.payload != *rel_payload) {
            let rel_rev = oracle::det_revision_id(&format!(
                "code:rel-rev:{rel_id}:{}:seq:{}",
                plan.new_rev, plan.next_sequence
            ));
            acc.drafts.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: *rel_id,
                revision_id: rel_rev,
                predecessor: existing_rel.map(|e| e.revision_id),
                scope: plan.scope.clone(),
                payload: rel_payload.clone(),
            });
        }
    }
}

fn tombstone_stale_relations(plan: &IndexPlan<'_>, acc: &mut IndexAccum) {
    let tombstoned_entities = &acc.tombstoned_entities;
    let replaced_file_origins = &acc.replaced_file_origins;
    let desired_relations = &acc.desired_relations;
    acc.tombstones.extend(
        plan.state
            .relations_by_id
            .iter()
            .filter(|(_, rel_env)| prop_string(*rel_env, "repo") == Some(plan.repo_name))
            .filter(|(rel_id, rel_env)| {
                let is_from_tomb = extract_ref_target(*rel_env, "from")
                    .is_some_and(|id| tombstoned_entities.contains(&id));
                let is_to_tomb = extract_ref_target(*rel_env, "to")
                    .is_some_and(|id| tombstoned_entities.contains(&id));
                let is_origin_replaced = prop_string(*rel_env, "origin-file")
                    .is_some_and(|origin| replaced_file_origins.contains(origin));
                is_from_tomb
                    || is_to_tomb
                    || (is_origin_replaced && !desired_relations.contains_key(*rel_id))
            })
            .map(|(rel_id, rel_env)| (*rel_id, (rel_env.revision_id, rel_env.kind))),
    );
}

fn build_repo_update(
    plan: &IndexPlan<'_>,
    total_tracked: usize,
) -> Option<mneme_store::RecordDraft> {
    let repo_payload = build_repo_payload(
        plan.repo_name,
        plan.canonical_repo,
        git::Rev(plan.new_rev),
        total_tracked,
    );
    let needs_update = match &plan.state.repo_record {
        Some((_, _, prev)) => prev.as_deref() != Some(plan.new_rev),
        None => true,
    };
    if !needs_update {
        return None;
    }
    let repo_rev = oracle::det_revision_id(&format!(
        "code:repo-rev:{}:{}:seq:{}",
        plan.repo_entity_id, plan.new_rev, plan.next_sequence
    ));
    Some(mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: plan.repo_entity_id,
        revision_id: repo_rev,
        predecessor: plan.state.repo_record.as_ref().map(|(_, rev, _)| *rev),
        scope: plan.scope.clone(),
        payload: repo_payload,
    })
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
    request: IndexCommitRequest<'_>,
) -> Result<mneme_core::WorkspaceRevisionId, crate::CliError> {
    let key = request.idempotency_key.unwrap_or_else(|| {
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
    });
    let outcome = workspace
        .commit(mneme_store::CommitCommand {
            base: request.base,
            actor: request.actor,
            scope: request.scope.clone(),
            idempotency_key: key,
            records: request.records,
            source_blobs: request.source_blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: request.retention,
        })
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(outcome.revision)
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

fn plan_file_changes(
    repo_root: &std::path::Path,
    mode: IndexMode,
    prev_rev: Option<&str>,
    new_rev: &str,
    state: &ExistingRepoState,
) -> Result<(bool, Vec<String>, Vec<String>), crate::CliError> {
    if mode == IndexMode::Incremental
        && let Some(prev) = prev_rev
    {
        if prev == new_rev {
            return Ok((true, Vec::new(), Vec::new()));
        }
        if let Ok(entries) = git::diff_revisions(repo_root, git::Rev(prev), git::Rev(new_rev)) {
            let mut changed = BTreeSet::new();
            let mut deleted = BTreeSet::new();
            for entry in entries {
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
            return Ok((
                true,
                changed.into_iter().collect(),
                deleted.into_iter().collect(),
            ));
        }
    }

    let tracked =
        git::list_tracked_files(repo_root, git::Rev(new_rev)).map_err(crate::CliError::Message)?;
    let tracked_set: BTreeSet<&str> = tracked.iter().map(String::as_str).collect();
    let deleted: Vec<String> = state
        .files_by_path
        .keys()
        .filter(|path| !tracked_set.contains(path.as_str()))
        .cloned()
        .collect();
    Ok((false, tracked, deleted))
}

/// Generation and sequence inputs for one tombstone retention commit.
struct TombstoneClock {
    current_generation: u64,
    next_sequence: u64,
}

fn build_tombstone_retention(
    repo_name: &str,
    clock: TombstoneClock,
    tombstones: &BTreeMap<mneme_core::RecordId, (mneme_core::RevisionId, mneme_core::RecordKind)>,
) -> Option<mneme_store::RetentionCommit> {
    if tombstones.is_empty() {
        return None;
    }
    let next_generation = clock.current_generation.saturating_add(1);
    let operation_id = format!("code-tombstone-{repo_name}-seq{}", clock.next_sequence);
    let mut selectors = Vec::with_capacity(tombstones.len());
    let mut suppressions = Vec::with_capacity(tombstones.len());

    for (idx, (&target, &(revision, kind))) in tombstones.iter().enumerate() {
        let Ok(ordinal) = u32::try_from(idx) else {
            break;
        };
        selectors.push(mneme_store::RetentionSelector {
            ordinal,
            kind: kind.symbol().to_owned(),
            target: Some(target),
            revision: Some(revision),
            digest: None,
        });
        suppressions.push(mneme_store::RetentionSuppression {
            operation_id: operation_id.clone(),
            target,
            revision: Some(revision),
            target_kind: kind.symbol().to_owned(),
            mode: mneme_store::SuppressionMode::Forgotten,
            content_digest: None,
            generation: next_generation,
        });
    }

    Some(mneme_store::RetentionCommit {
        operation_id,
        operation_kind: "forget".to_owned(),
        policy_version: "code-index-tombstone/v1".to_owned(),
        selectors,
        suppressions,
        locations: Vec::new(),
        retained_metadata: Vec::new(),
    })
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
    let report = oracle::parse_vein_report(raw).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(scope.0)?;
    let mut workspace = crate::open_workspace(&vault_root)?;
    let ws_status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = ws_status.sequence.saturating_add(1);
    let existing = load_vein_existing_records(&workspace, &scope)?;
    let (drafts, stats) = oracle::build_vein_drafts(&report, &existing, &scope, next_sequence);

    let mut is_committed = false;
    let mut revision = ws_status.revision;
    if !drafts.is_empty() {
        let key = idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
            format!("import-clones:{}:{}", scope, digest.to_hex())
        });
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: ws_status.revision,
                actor,
                scope: scope.clone(),
                idempotency_key: key,
                records: drafts.clone(),
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        is_committed = true;
        revision = outcome.revision;
    }

    crate::print_json(&serde_json::json!({
        "scope": scope.to_string(),
        "committed": is_committed,
        "revision": revision.to_hex(),
        "matchesRead": stats.matches_read,
        "proposedCloneRelations": stats.clone_relations,
        "proposals": stats.proposals,
        "recordsWritten": drafts.len(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn load_vein_existing_records(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<Vec<mneme_core::RecordEnvelope>, crate::CliError> {
    let entity_rows = query_entities_paged(workspace, Some(scope), None)?;
    let mut records = Vec::with_capacity(entity_rows.len());
    for meta in entity_rows {
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            records.push(rec);
        }
    }
    for rel_type in ["ast_clone_of", "in_repo"] {
        for meta in query_relations_paged(workspace, Some(scope), Some(rel_type))? {
            if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
                if rel_type == "ast_clone_of" {
                    let prop_id = oracle::det_record_id(&format!(
                        "code:proposal:ast_clone_of:{}",
                        rec.record_id
                    ));
                    if let Some(prop) = lookup_current_record(workspace, prop_id)? {
                        records.push(prop);
                    }
                }
                records.push(rec);
            }
        }
    }
    Ok(records)
}

fn run_ingest_oracle(req: OracleRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(&req.input))?;
    let detected = detect_oracle_format(req.kind, &raw)?;
    if detected == oracle::InputFormat::Vein {
        return import_clones_from_str(
            req.vault_root,
            &raw,
            RawScope(req.scope.as_str()),
            req.actor,
            req.idempotency_key,
        );
    }

    let verdicts = parse_oracle_verdicts(detected, &raw)?;
    let timestamp = oracle_timestamp(req.at.as_deref())?;
    let scope = crate::parse_scope_id(&req.scope)?;
    let mut workspace = crate::open_workspace(&req.vault_root)?;
    let ws_status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = ws_status.sequence.saturating_add(1);
    let existing = load_oracle_existing_records(
        &workspace,
        &scope,
        &verdicts,
        req.repo.as_deref(),
        req.git_rev.as_deref(),
    )?;

    let (drafts, verdict_count) = oracle::build_verdict_drafts(
        &verdicts,
        &existing,
        &oracle::VerdictContext {
            scope: &scope,
            repo_name: req.repo.as_deref(),
            git_rev: req.git_rev.as_deref(),
            timestamp,
            next_sequence,
        },
    );

    let records_written = drafts.len();
    let is_committed = records_written != 0;
    let scope_text = scope.to_string();
    let revision = if is_committed {
        let key = req.idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
            format!("ingest-oracle:{scope_text}:{}", digest.to_hex())
        });
        commit_oracle(
            &mut workspace,
            OracleCommitPlan {
                base: ws_status.revision,
                actor: req.actor,
                scope,
                idempotency_key: key,
                records: drafts,
            },
        )?
    } else {
        ws_status.revision
    };

    crate::print_json(&serde_json::json!({
        "scope": scope_text,
        "committed": is_committed,
        "revision": revision.to_hex(),
        "verdictsIngested": verdict_count,
        "recordsWritten": records_written,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn detect_oracle_format(
    kind: oracle::InputFormat,
    raw: &str,
) -> Result<oracle::InputFormat, crate::CliError> {
    match kind {
        oracle::InputFormat::Auto => oracle::detect_format(raw).map_err(crate::CliError::Message),
        explicit => Ok(explicit),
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
            oracle::parse_just_proofs(raw).map_err(crate::CliError::Message)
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
    let mut records = Vec::with_capacity(file_rows.len().saturating_mul(2));
    let mut seen_ids = BTreeSet::new();
    let mut file_entries: Vec<(String, mneme_core::RecordId)> = Vec::with_capacity(file_rows.len());

    for meta in file_rows {
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        let is_repo_match =
            repo_name.is_none_or(|wanted| prop_string(&rec, "repo") == Some(wanted));
        if is_repo_match
            && let Some(path) = prop_string(&rec, "path").map(str::to_owned)
            && let Some(repo) = prop_string(&rec, "repo").map(str::to_owned)
        {
            let src_id = oracle::det_record_id(&format!("code:source:{repo}:{path}"));
            if seen_ids.insert(src_id)
                && let Some(src_rec) = lookup_current_record(workspace, src_id)?
            {
                records.push(src_rec);
            }
            file_entries.push((path, rec.record_id));
        }
        if seen_ids.insert(rec.record_id) {
            records.push(rec);
        }
    }
    let file_entities: BTreeMap<String, mneme_core::RecordId> = file_entries.into_iter().collect();

    let rev_tag = git_rev.unwrap_or("unpinned");
    for (idx, v) in verdicts.iter().enumerate() {
        let file_tag = v.file.as_deref().unwrap_or("");
        let code_tag = v.code.as_deref().unwrap_or("");
        let seed = format!(
            "oracle:{}:{}:{rev_tag}:{file_tag}:{}:{code_tag}:{}:{idx}",
            v.tool,
            v.verdict,
            oracle::LineTag(v.line),
            v.summary
        );
        let ep_id = oracle::det_record_id(&format!("ep:{seed}"));
        let ent_id = oracle::det_record_id(&format!("ent:{seed}"));
        for candidate in [ep_id, ent_id] {
            if seen_ids.insert(candidate)
                && let Some(rec) = lookup_current_record(workspace, candidate)?
            {
                records.push(rec);
            }
        }
        if let Some(file) = v.file.as_deref()
            && let Some(&target_id) = file_entities.get(file)
        {
            let rel_id =
                oracle::det_record_id(&format!("code:rel:oracle_verdict:{ent_id}:{target_id}"));
            if seen_ids.insert(rel_id)
                && let Some(rec) = lookup_current_record(workspace, rel_id)?
            {
                records.push(rec);
            }
        }
    }

    Ok(records)
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let filter = if let Some(class_str) = trimmed.strip_suffix(":*") {
            let class = mneme_core::ScopeClass::parse(class_str).ok_or_else(|| {
                crate::CliError::Message(format!("unknown doc scope class {class_str:?}"))
            })?;
            DocScopeFilter::Class(class)
        } else {
            DocScopeFilter::Exact(crate::parse_scope_id(trimmed)?)
        };
        if !filters.contains(&filter) {
            filters.push(filter);
        }
    }
    Ok(filters)
}

fn query_scanned_documents(
    workspace: &mneme_store::Workspace,
    filters: &[DocScopeFilter],
) -> Result<Vec<mneme_store::DocumentMetadata>, crate::CliError> {
    if filters
        .iter()
        .any(|filter| matches!(filter, DocScopeFilter::Class(_)))
    {
        let all = query_documents_paged(workspace, None)?;
        return Ok(all
            .into_iter()
            .filter(|doc| filters.iter().any(|filter| filter.matches(&doc.scope)))
            .collect());
    }
    let mut docs = Vec::with_capacity(metadata_page_capacity());
    let mut seen = BTreeSet::new();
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

fn link_document_symbol_refs(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    doc_filters: &[DocScopeFilter],
    next_sequence: u64,
    tombstones: &mut BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
) -> Result<Vec<mneme_store::RecordDraft>, crate::CliError> {
    let scanned_docs = query_scanned_documents(workspace, doc_filters)?;

    let existing_refs = index_doc_symbol_refs(workspace, scope)?;
    let existing_rels = index_doc_symbol_rels(workspace, scope)?;

    let mut drafts = Vec::with_capacity(scanned_docs.len());
    let mut emitted = BTreeSet::new();
    let mut scanned_doc_ids = BTreeSet::new();
    let mut desired_ref_ids = BTreeSet::new();
    let mut desired_rel_ids = BTreeSet::new();

    for doc in &scanned_docs {
        let Some(text) = read_document_text(workspace, doc) else {
            continue;
        };
        scanned_doc_ids.insert(doc.record_id);
        for token in extract_doc_symbol_tokens(&text) {
            let ref_id =
                if let Some(existing_ref) = existing_refs.get(&(doc.record_id, token.clone())) {
                    existing_ref.record_id
                } else {
                    let fresh_id = pick_fresh_record_id(
                        workspace,
                        &format!("code:docref:{}:{token}", doc.record_id),
                        next_sequence,
                    );
                    if emitted.insert(fresh_id) {
                        drafts.push(doc_ref_draft(doc, &token, scope, fresh_id, next_sequence));
                    }
                    fresh_id
                };
            desired_ref_ids.insert(ref_id);

            let rel_id = if let Some(existing_rel) = existing_rels.get(&(doc.record_id, ref_id)) {
                existing_rel.record_id
            } else {
                let fresh_rel = pick_fresh_record_id(
                    workspace,
                    &format!("code:rel:references_symbol:{}:{ref_id}", doc.record_id),
                    next_sequence,
                );
                if emitted.insert(fresh_rel) {
                    drafts.push(doc_rel_draft(doc, ref_id, scope, fresh_rel, next_sequence));
                }
                fresh_rel
            };
            desired_rel_ids.insert(rel_id);
        }
    }

    // Tombstone removed backticked doc-symbol refs (and refs from deleted documents).
    let mut tombstoned_refs = BTreeSet::new();
    for ((doc_id, _), ref_env) in &existing_refs {
        if desired_ref_ids.contains(&ref_env.record_id) {
            continue;
        }
        let is_doc_removed = !scanned_doc_ids.contains(doc_id)
            && lookup_current_record(workspace, *doc_id)?.is_none();
        if scanned_doc_ids.contains(doc_id) || is_doc_removed {
            tombstoned_refs.insert(ref_env.record_id);
            tombstones.insert(ref_env.record_id, (ref_env.revision_id, ref_env.kind));
        }
    }
    for ((doc_id, ref_id), rel_env) in &existing_rels {
        if desired_rel_ids.contains(&rel_env.record_id) {
            continue;
        }
        let is_doc_removed = !scanned_doc_ids.contains(doc_id)
            && lookup_current_record(workspace, *doc_id)?.is_none();
        if tombstoned_refs.contains(ref_id) || scanned_doc_ids.contains(doc_id) || is_doc_removed {
            tombstones.insert(rel_env.record_id, (rel_env.revision_id, rel_env.kind));
        }
    }

    Ok(drafts)
}

fn index_doc_symbol_refs(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<BTreeMap<(mneme_core::RecordId, String), mneme_core::RecordEnvelope>, crate::CliError> {
    let refs = query_entities_paged(workspace, Some(scope), Some("symbol_ref"))?
        .into_iter()
        .map(|meta| lookup_current_record(workspace, meta.record_id))
        .collect::<Result<Vec<_>, crate::CliError>>()?
        .into_iter()
        .flatten()
        .filter_map(|rec| {
            let doc_hex = prop_string(&rec, "document")?;
            let doc_id = mneme_core::RecordId::from_hex(doc_hex).ok()?;
            let sym = prop_string(&rec, "symbol")?;
            Some(((doc_id, sym.to_owned()), rec))
        })
        .collect();
    Ok(refs)
}

fn index_doc_symbol_rels(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
) -> Result<
    BTreeMap<(mneme_core::RecordId, mneme_core::RecordId), mneme_core::RecordEnvelope>,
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
    let payload = mneme_core::Payload::new([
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
            ]),
        ),
    ]);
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

fn doc_rel_draft(
    doc: &mneme_store::DocumentMetadata,
    ref_id: mneme_core::RecordId,
    scope: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
    next_sequence: u64,
) -> mneme_store::RecordDraft {
    let doc_ref = mneme_core::Value::record(
        mneme_core::Value::symbol("local-ref"),
        vec![
            doc.record_id.to_value(),
            mneme_core::Value::symbol("document"),
        ],
    );
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol("references_symbol"),
        ),
        (mneme_core::Symbol::from("from"), doc_ref),
        (
            mneme_core::Symbol::from("to"),
            oracle::local_entity_ref(ref_id),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::symbol_dictionary([(
                mneme_core::Symbol::from("status"),
                mneme_core::Value::symbol("observed"),
            )]),
        ),
    ]);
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

fn extract_doc_symbol_tokens(text: &str) -> BTreeSet<String> {
    let mut tokens = BTreeSet::new();
    let bytes = text.as_bytes();
    let mut idx = 0_usize;
    while idx < bytes.len() {
        if bytes[idx] == b'`' {
            // Skip fenced ``` blocks.
            let fence_start = idx.saturating_add(3);
            if bytes.get(idx..fence_start) == Some(b"```") {
                let Some(rest) = text.get(fence_start..) else {
                    break;
                };
                if let Some(end) = rest.find("```") {
                    idx = fence_start.saturating_add(end).saturating_add(3);
                    continue;
                }
                break;
            }
            let span_start = idx.saturating_add(1);
            let Some(rest) = text.get(span_start..) else {
                break;
            };
            if let Some(end) = rest.find('`') {
                let span_end = span_start.saturating_add(end);
                let Some(candidate) = text.get(span_start..span_end) else {
                    break;
                };
                let candidate = candidate.trim();
                let clean = candidate.trim_end_matches("()");
                if is_code_symbol_token(clean) {
                    tokens.insert(clean.to_owned());
                }
                idx = span_end.saturating_add(1);
                continue;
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
        || token.ends_with(".rs")
        || token.ends_with(".ts")
        || token.ends_with(".tsx")
        || token.ends_with(".js")
        || token.ends_with(".py")
        || token.ends_with(".nix")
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
    let props = mneme_core::Value::symbol_dictionary([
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
    ]);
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

fn build_file_payload(
    repo_name: &str,
    parsed: &treesitter::ParsedFile,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Payload {
    let path = parsed.path.as_str();
    let language = parsed.language;
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("content-digest"),
            mneme_core::Value::string(digest.to_hex()),
        ),
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("code:file:{repo_name}:{path}")),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("language"),
            mneme_core::Value::string(language.as_str().to_owned()),
        ),
        (
            mneme_core::Symbol::from("path"),
            mneme_core::Value::string(path.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (mneme_core::Symbol::from("source"), src_pin.to_value()),
    ]);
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

fn build_symbol_payload(
    repo_name: &str,
    path: git::RepoPath<'_>,
    git_rev: git::Rev<'_>,
    src_pin: mneme_core::SourcePin,
    sym: &treesitter::ParsedSymbol,
) -> Result<mneme_core::Payload, crate::CliError> {
    let span = mneme_core::SourceSpan::new(sym.start_byte, sym.end_byte_inclusive)
        .map_err(|msg| crate::CliError::Message(msg.to_owned()))?;
    let end_byte = try_symbol_i64(sym.end_byte_inclusive, "byte offset")?;
    let start_byte = try_symbol_i64(sym.start_byte, "byte offset")?;
    let start_line = try_symbol_i64(sym.start_line, "line")?;
    let end_line = try_symbol_i64(sym.end_line, "line")?;
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("end-byte"),
            mneme_core::Value::integer(end_byte),
        ),
        (
            mneme_core::Symbol::from("end-line"),
            mneme_core::Value::integer(end_line),
        ),
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!(
                "code:sym:{repo_name}:{}:{}:{}",
                path.0,
                sym.kind.as_str(),
                sym.qualified_name
            )),
        ),
        (
            mneme_core::Symbol::from("file"),
            mneme_core::Value::string(path.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.0.to_owned()),
        ),
        (
            mneme_core::Symbol::from("name"),
            mneme_core::Value::string(sym.name.clone()),
        ),
        (
            mneme_core::Symbol::from("qualified-name"),
            mneme_core::Value::string(sym.qualified_name.clone()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
        ),
        (mneme_core::Symbol::from("source"), src_pin.to_value()),
        (mneme_core::Symbol::from("span"), span.to_value()),
        (
            mneme_core::Symbol::from("start-byte"),
            mneme_core::Value::integer(start_byte),
        ),
        (
            mneme_core::Symbol::from("start-line"),
            mneme_core::Value::integer(start_line),
        ),
        (
            mneme_core::Symbol::from("visibility"),
            mneme_core::Value::symbol(sym.visibility.as_str()),
        ),
    ]);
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

fn try_symbol_i64(value: u64, field: &str) -> Result<i64, crate::CliError> {
    i64::try_from(value)
        .map_err(|_| crate::CliError::Message(format!("symbol {field} exceeds i64")))
}

struct RelationOrigin<'a> {
    repo_name: &'a str,
    origin_file: &'a str,
}

fn insert_code_relation(
    out: &mut BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    origin: RelationOrigin<'_>,
) {
    let rel_id = oracle::det_record_id(&format!("code:rel:{rel_type}:{from}:{to}"));
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("origin-file"),
            mneme_core::Value::string(origin.origin_file.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(origin.repo_name.to_owned()),
        ),
    ]);
    let payload = mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol(rel_type),
        ),
        (
            mneme_core::Symbol::from("from"),
            oracle::local_entity_ref(from),
        ),
        (mneme_core::Symbol::from("to"), oracle::local_entity_ref(to)),
        (mneme_core::Symbol::from("properties"), props),
    ]);
    out.insert(rel_id, payload);
}

fn indexed_symbol_from_envelope(
    path: &str,
    env: &mneme_core::RecordEnvelope,
) -> Option<treesitter::IndexedSymbolRef> {
    let kind_str = env
        .payload
        .get("entity-type")
        .and_then(mneme_core::Value::as_symbol)?
        .as_str();
    let kind = match kind_str {
        "module" => treesitter::SymbolKind::Module,
        "fn" => treesitter::SymbolKind::Fn,
        "struct" => treesitter::SymbolKind::Struct,
        "trait" => treesitter::SymbolKind::Trait,
        "enum" => treesitter::SymbolKind::Enum,
        "type" => treesitter::SymbolKind::Type,
        "test" => treesitter::SymbolKind::Test,
        _ => return None,
    };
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
