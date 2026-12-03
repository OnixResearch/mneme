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
        } => run_import_clones(vault_root, &input, &scope, actor, idempotency_key),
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

    let mut workspace = if req.commit_mode == CommitMode::DryRun {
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
    let state = collect_existing_state_indexed(&workspace, &scope, &repo_name, repo_entity_id)?;
    let prev_rev = state
        .repo_record
        .as_ref()
        .and_then(|(_, _, rev)| rev.clone());

    let (use_incremental, changed_files, deleted_files) = plan_file_changes(
        &canonical_repo,
        req.mode,
        prev_rev.as_deref(),
        &new_rev,
        &state,
    )?;

    let mut parsed_files: BTreeMap<String, treesitter::ParsedFile> = BTreeMap::new();
    let mut file_bytes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for rel_path in &changed_files {
        let bytes = git::read_blob_at_rev(&canonical_repo, &new_rev, rel_path)
            .map_err(crate::CliError::Message)?;
        let parsed = treesitter::parse_file(rel_path, &bytes).map_err(crate::CliError::Message)?;
        file_bytes.insert(rel_path.clone(), bytes);
        parsed_files.insert(rel_path.clone(), parsed);
    }

    // Build combined file + symbol table for cross-file reference resolution.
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
    all_files.extend(parsed_files.iter().map(|(path, _)| {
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
    for (path, parsed) in &parsed_files {
        for sym in &parsed.symbols {
            let sym_id = symbol_record_id(&repo_name, parsed, sym);
            all_symbols.push(treesitter::IndexedSymbolRef {
                record_id: sym_id,
                file_path: path.clone(),
                kind: sym.kind,
                name: sym.name.clone(),
                qualified_name: sym.qualified_name.clone(),
            });
        }
    }

    let sym_table = treesitter::RepoSymbolTable::build(all_files, all_symbols);

    let mut records_to_commit: Vec<mneme_store::RecordDraft> = Vec::with_capacity(
        parsed_symbol_count.saturating_add(parsed_files.len().saturating_mul(2)),
    );
    let mut source_blobs: Vec<mneme_store::SourceBlobDraft> =
        Vec::with_capacity(parsed_files.len());
    let mut staged_digests: BTreeSet<mneme_core::ContentDigest> = state.bound_digests.clone();
    let mut tombstones: BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    > = BTreeMap::new();
    let mut tombstoned_entities: BTreeSet<mneme_core::RecordId> = BTreeSet::new();

    // Tombstone deleted files and all symbols in them.
    for path in &deleted_files {
        if let Some(file_env) = state.files_by_path.get(path) {
            tombstoned_entities.insert(file_env.record_id);
            tombstones.insert(file_env.record_id, (file_env.revision_id, file_env.kind));
        }
        if let Some(src_env) = state.sources_by_path.get(path) {
            tombstones.insert(src_env.record_id, (src_env.revision_id, src_env.kind));
        }
        if let Some(sym_envs) = state.symbols_by_file.get(path) {
            for env in sym_envs {
                tombstoned_entities.insert(env.record_id);
                tombstones.insert(env.record_id, (env.revision_id, env.kind));
            }
        }
    }

    // Emit updated/added SourceRevisions, file entities, symbol entities, and structural relations.
    let mut desired_relations: BTreeMap<mneme_core::RecordId, mneme_core::Payload> =
        BTreeMap::new();
    let mut replaced_file_origins: BTreeSet<String> = BTreeSet::new();

    for (path, parsed) in &parsed_files {
        replaced_file_origins.insert(path.clone());
        let bytes = file_bytes
            .get(path)
            .ok_or_else(|| crate::CliError::Message(format!("missing bytes for {path}")))?;
        let digest = mneme_core::ContentDigest::of_source_bytes(bytes);
        let file_id = oracle::det_record_id(&format!("code:file:{repo_name}:{path}"));
        let src_id = oracle::det_record_id(&format!("code:source:{repo_name}:{path}"));

        let existing_src = state.sources_by_path.get(path);
        let is_src_unchanged =
            existing_src.is_some_and(|env| retained_digest_of(env) == Some(digest));
        let (src_pin, src_rev_for_file) = if is_src_unchanged {
            let env = existing_src.ok_or_else(|| {
                crate::CliError::Message("internal source cache mismatch".to_owned())
            })?;
            (
                mneme_core::SourcePin::new(env.record_id, env.revision_id),
                env.revision_id,
            )
        } else {
            let src_rev = oracle::det_revision_id(&format!(
                "code:source-rev:{repo_name}:{path}:{new_rev}:seq:{next_sequence}:{}",
                digest.to_hex()
            ));
            let media_sym = mneme_core::Symbol::from(parsed.language.media_type());
            let byte_len = u64::try_from(bytes.len()).map_err(|_| {
                crate::CliError::Message(format!("source file {path} length exceeds u64"))
            })?;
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
                    mneme_core::Value::string(format!("{repo_name}/{path}")),
                ),
            ]);
            records_to_commit.push(mneme_store::RecordDraft {
                schema_version: 5,
                kind: mneme_core::RecordKind::SourceRevision,
                record_id: src_id,
                revision_id: src_rev,
                predecessor: existing_src.map(|e| e.revision_id),
                scope: scope.clone(),
                payload: src_payload,
            });
            if staged_digests.insert(digest) {
                source_blobs.push(mneme_store::SourceBlobDraft::inline(
                    bytes.clone(),
                    media_sym,
                ));
            }
            (mneme_core::SourcePin::new(src_id, src_rev), src_rev)
        };

        // File Entity
        let file_payload = build_file_payload(&repo_name, parsed, &new_rev, src_pin, digest);
        let existing_file = state.files_by_path.get(path);
        if existing_file.is_none_or(|e| e.payload != file_payload) {
            let file_rev = oracle::det_revision_id(&format!(
                "code:file-rev:{file_id}:{new_rev}:seq:{next_sequence}:{src_rev_for_file}"
            ));
            records_to_commit.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: file_id,
                revision_id: file_rev,
                predecessor: existing_file.map(|e| e.revision_id),
                scope: scope.clone(),
                payload: file_payload,
            });
        }

        // Track existing symbols in this modified file so removed symbols are tombstoned.
        let mut kept_symbol_ids = BTreeSet::new();
        let existing_syms_map: BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope> = state
            .symbols_by_file
            .get(path)
            .map(|list| list.iter().map(|e| (e.record_id, e)).collect())
            .unwrap_or_default();

        for sym in &parsed.symbols {
            let sym_id = symbol_record_id(&repo_name, parsed, sym);
            kept_symbol_ids.insert(sym_id);
            let sym_payload = build_symbol_payload(&repo_name, path, &new_rev, src_pin, sym)?;
            let existing_sym = existing_syms_map.get(&sym_id).copied();
            if existing_sym.is_none_or(|e| e.payload != sym_payload) {
                let sym_rev = oracle::det_revision_id(&format!(
                    "code:sym-rev:{sym_id}:{new_rev}:seq:{next_sequence}:{}:{}",
                    sym.start_byte, sym.end_byte_inclusive
                ));
                records_to_commit.push(mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: sym_id,
                    revision_id: sym_rev,
                    predecessor: existing_sym.map(|e| e.revision_id),
                    scope: scope.clone(),
                    payload: sym_payload,
                });
            }

            // in_file(sym, file)
            insert_code_relation(
                &mut desired_relations,
                "in_file",
                sym_id,
                file_id,
                RelationOrigin {
                    repo_name: &repo_name,
                    origin_file: path,
                },
            );
            // in_repo(sym, repo)
            insert_code_relation(
                &mut desired_relations,
                "in_repo",
                sym_id,
                repo_entity_id,
                RelationOrigin {
                    repo_name: &repo_name,
                    origin_file: path,
                },
            );
            // defines(parent_or_file, sym)
            let def_parent = sym
                .parent_qualified
                .as_deref()
                .and_then(|pq| {
                    sym_table
                        .by_file_qname
                        .get(path)
                        .and_then(|by_qname| by_qname.get(pq))
                })
                .map_or(file_id, |p| p.record_id);
            insert_code_relation(
                &mut desired_relations,
                "defines",
                def_parent,
                sym_id,
                RelationOrigin {
                    repo_name: &repo_name,
                    origin_file: path,
                },
            );
            // exports(file, sym) for public symbols
            if sym.visibility == treesitter::Visibility::Public {
                insert_code_relation(
                    &mut desired_relations,
                    "exports",
                    file_id,
                    sym_id,
                    RelationOrigin {
                        repo_name: &repo_name,
                        origin_file: path,
                    },
                );
            }
        }

        // Tombstone symbols that used to live in `path` but were deleted.
        for (old_id, old_env) in existing_syms_map {
            if !kept_symbol_ids.contains(&old_id) {
                tombstoned_entities.insert(old_id);
                tombstones.insert(old_id, (old_env.revision_id, old_env.kind));
            }
        }

        // in_repo(file, repo)
        insert_code_relation(
            &mut desired_relations,
            "in_repo",
            file_id,
            repo_entity_id,
            RelationOrigin {
                repo_name: &repo_name,
                origin_file: path,
            },
        );

        // Cross-file / intra-file resolved references (imports, calls, implements, tests).
        for edge in sym_table.resolve_file_references(parsed) {
            insert_code_relation(
                &mut desired_relations,
                edge.relation_type,
                edge.from,
                edge.to,
                RelationOrigin {
                    repo_name: &repo_name,
                    origin_file: &edge.origin_file,
                },
            );
        }
    }

    // Optional SCIP JSON overlay.
    if let Some(scip_path) = &req.scip {
        let scip_text = std::fs::read_to_string(scip_path).map_err(|error| {
            crate::CliError::Message(format!("cannot read SCIP {}: {error}", scip_path.display()))
        })?;
        let parsed_syms_by_file: BTreeMap<String, Vec<treesitter::ParsedSymbol>> = parsed_files
            .iter()
            .map(|(k, v)| (k.clone(), v.symbols.clone()))
            .collect();
        let scip_edges =
            treesitter::extract_scip_edges(&scip_text, &parsed_syms_by_file, &sym_table)
                .map_err(crate::CliError::Message)?;
        for edge in scip_edges {
            insert_code_relation(
                &mut desired_relations,
                edge.relation_type,
                edge.from,
                edge.to,
                RelationOrigin {
                    repo_name: &repo_name,
                    origin_file: &edge.origin_file,
                },
            );
        }
    }

    // Reconcile relations: emit new/changed ones, tombstone dangling or stale ones.
    for (rel_id, rel_payload) in &desired_relations {
        let existing_rel = state.relations_by_id.get(rel_id);
        if existing_rel.is_none_or(|e| e.payload != *rel_payload) {
            let rel_rev = oracle::det_revision_id(&format!(
                "code:rel-rev:{rel_id}:{new_rev}:seq:{next_sequence}"
            ));
            records_to_commit.push(mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Relation,
                record_id: *rel_id,
                revision_id: rel_rev,
                predecessor: existing_rel.map(|e| e.revision_id),
                scope: scope.clone(),
                payload: rel_payload.clone(),
            });
        }
    }

    for (rel_id, rel_env) in &state.relations_by_id {
        if prop_string(rel_env, "repo") != Some(repo_name.as_str()) {
            continue;
        }
        let is_from_tomb =
            extract_ref_target(rel_env, "from").is_some_and(|id| tombstoned_entities.contains(&id));
        let is_to_tomb =
            extract_ref_target(rel_env, "to").is_some_and(|id| tombstoned_entities.contains(&id));
        let is_origin_replaced = prop_string(rel_env, "origin-file")
            .is_some_and(|origin| replaced_file_origins.contains(origin));
        let is_stale_in_replaced = is_origin_replaced && !desired_relations.contains_key(rel_id);
        if is_from_tomb || is_to_tomb || is_stale_in_replaced {
            tombstones.insert(*rel_id, (rel_env.revision_id, rel_env.kind));
        }
    }

    // Link backticked symbol references from Documents in scanned scopes (`stale_doc_ref`),
    // tombstoning any removed doc-symbol references.
    let doc_refs = link_document_symbol_refs(
        &workspace,
        &scope,
        &doc_scope_filters,
        next_sequence,
        &mut tombstones,
    )?;
    records_to_commit.extend(doc_refs);

    // Update repo entity if new_rev changed or repo entity doesn't exist yet or changes were made.
    let total_tracked = git::list_tracked_files(&canonical_repo, &new_rev)
        .map_err(crate::CliError::Message)?
        .len();
    let repo_payload = build_repo_payload(
        &repo_name,
        &canonical_repo.to_string_lossy(),
        &new_rev,
        total_tracked,
    );
    let needs_repo_update = match &state.repo_record {
        Some((_, _, prev)) => prev.as_deref() != Some(new_rev.as_str()),
        None => true,
    };
    if needs_repo_update {
        let repo_rev = oracle::det_revision_id(&format!(
            "code:repo-rev:{repo_entity_id}:{new_rev}:seq:{next_sequence}"
        ));
        records_to_commit.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: repo_entity_id,
            revision_id: repo_rev,
            predecessor: state.repo_record.as_ref().map(|(_, rev, _)| *rev),
            scope: scope.clone(),
            payload: repo_payload,
        });
    }

    let retention = build_tombstone_retention(
        &repo_name,
        ws_status.eligibility_generation,
        next_sequence,
        &tombstones,
    );

    let has_changes = !records_to_commit.is_empty() || retention.is_some();
    let mut is_committed = false;
    let mut final_revision = ws_status.revision;

    if req.commit_mode == CommitMode::Apply && has_changes {
        let key = req.idempotency_key.unwrap_or_else(|| {
            if prev_rev.as_deref() == Some(new_rev.as_str()) {
                format!("code-index:{repo_name}:{new_rev}:{new_rev}:seq:{next_sequence}")
            } else {
                format!(
                    "code-index:{repo_name}:{}:{new_rev}",
                    prev_rev.as_deref().unwrap_or("initial")
                )
            }
        });
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: ws_status.revision,
                actor: req.actor,
                scope: scope.clone(),
                idempotency_key: key,
                records: records_to_commit.clone(),
                source_blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention,
            })
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        is_committed = true;
        final_revision = outcome.revision;
    }

    let summary = serde_json::json!({
        "repo": repo_name,
        "scope": scope.to_string(),
        "prevRev": prev_rev,
        "gitRev": new_rev,
        "incremental": use_incremental,
        "dryRun": req.commit_mode == CommitMode::DryRun,
        "committed": is_committed,
        "baseRevision": ws_status.revision.to_hex(),
        "revision": final_revision.to_hex(),
        "filesIndexed": parsed_files.len(),
        "filesDeleted": deleted_files.len(),
        "recordsWritten": records_to_commit.len(),
        "tombstonedRecords": tombstones.len(),
    });
    crate::print_json(&summary)?;
    Ok(std::process::ExitCode::SUCCESS)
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
        if let Ok(entries) = git::diff_revisions(repo_root, prev, new_rev) {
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

    let tracked = git::list_tracked_files(repo_root, new_rev).map_err(crate::CliError::Message)?;
    let tracked_set: BTreeSet<&str> = tracked.iter().map(String::as_str).collect();
    let deleted: Vec<String> = state
        .files_by_path
        .keys()
        .filter(|path| !tracked_set.contains(path.as_str()))
        .cloned()
        .collect();
    Ok((false, tracked, deleted))
}

fn build_tombstone_retention(
    repo_name: &str,
    current_generation: u64,
    next_sequence: u64,
    tombstones: &BTreeMap<mneme_core::RecordId, (mneme_core::RevisionId, mneme_core::RecordKind)>,
) -> Option<mneme_store::RetentionCommit> {
    if tombstones.is_empty() {
        return None;
    }
    let next_generation = current_generation.saturating_add(1);
    let operation_id = format!("code-tombstone-{repo_name}-seq{next_sequence}");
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

fn run_import_clones(
    vault_root: std::path::PathBuf,
    input: &str,
    scope_str: &str,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(input))?;
    import_clones_from_str(vault_root, &raw, scope_str, actor, idempotency_key)
}

fn import_clones_from_str(
    vault_root: std::path::PathBuf,
    raw: &str,
    scope_str: &str,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let report = oracle::parse_vein_report(raw).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(scope_str)?;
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
    let detected = match req.kind {
        oracle::InputFormat::Auto => {
            oracle::detect_format(&raw).map_err(crate::CliError::Message)?
        }
        explicit => explicit,
    };
    if detected == oracle::InputFormat::Vein {
        return import_clones_from_str(
            req.vault_root,
            &raw,
            &req.scope,
            req.actor,
            req.idempotency_key,
        );
    }

    let verdicts = match detected {
        oracle::InputFormat::CargoTest => {
            oracle::parse_cargo_test(&raw).map_err(crate::CliError::Message)?
        }
        oracle::InputFormat::CargoOctet => {
            oracle::parse_cargo_octet(&raw).map_err(crate::CliError::Message)?
        }
        oracle::InputFormat::JustProofs => {
            oracle::parse_just_proofs(&raw).map_err(crate::CliError::Message)?
        }
        oracle::InputFormat::Auto | oracle::InputFormat::Vein => Vec::new(),
    };

    let timestamp = match req.at.as_deref() {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|msg| crate::CliError::Message(msg.to_owned()))?,
        None => crate::now_timestamp()?,
    };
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
        &scope,
        req.repo.as_deref(),
        req.git_rev.as_deref(),
        timestamp,
        next_sequence,
    );

    let mut is_committed = false;
    let mut revision = ws_status.revision;
    if !drafts.is_empty() {
        let key = req.idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
            format!("ingest-oracle:{}:{}", scope, digest.to_hex())
        });
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: ws_status.revision,
                actor: req.actor,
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
        "verdictsIngested": verdict_count,
        "recordsWritten": drafts.len(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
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
    let mut file_entities: BTreeMap<String, mneme_core::RecordId> = BTreeMap::new();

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
            file_entities.insert(path.clone(), rec.record_id);
            let src_id = oracle::det_record_id(&format!("code:source:{repo}:{path}"));
            if seen_ids.insert(src_id)
                && let Some(src_rec) = lookup_current_record(workspace, src_id)?
            {
                records.push(src_rec);
            }
        }
        if seen_ids.insert(rec.record_id) {
            records.push(rec);
        }
    }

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

    let mut existing_refs: BTreeMap<(mneme_core::RecordId, String), mneme_core::RecordEnvelope> =
        BTreeMap::new();
    for meta in query_entities_paged(workspace, Some(scope), Some("symbol_ref"))? {
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        if let Some(doc_hex) = prop_string(&rec, "document")
            && let Ok(doc_id) = mneme_core::RecordId::from_hex(doc_hex)
            && let Some(sym) = prop_string(&rec, "symbol")
        {
            existing_refs.insert((doc_id, sym.to_owned()), rec);
        }
    }

    let mut existing_rels: BTreeMap<
        (mneme_core::RecordId, mneme_core::RecordId),
        mneme_core::RecordEnvelope,
    > = BTreeMap::new();
    for meta in query_relations_paged(workspace, Some(scope), Some("references_symbol"))? {
        let Some(rec) = lookup_current_record(workspace, meta.record_id)? else {
            continue;
        };
        if let (Some(doc_id), Some(ref_id)) = (
            extract_ref_target(&rec, "from"),
            extract_ref_target(&rec, "to"),
        ) {
            existing_rels.insert((doc_id, ref_id), rec);
        }
    }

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
                        let payload = mneme_core::Payload::new([
                            (
                                mneme_core::Symbol::from("entity-type"),
                                mneme_core::Value::symbol("symbol_ref"),
                            ),
                            (
                                mneme_core::Symbol::from("label"),
                                mneme_core::Value::string(token.clone()),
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
                                        mneme_core::Value::string(token.clone()),
                                    ),
                                ]),
                            ),
                        ]);
                        drafts.push(mneme_store::RecordDraft {
                            schema_version: 1,
                            kind: mneme_core::RecordKind::Entity,
                            record_id: fresh_id,
                            revision_id: oracle::det_revision_id(&format!(
                                "code:docref-rev:{fresh_id}:seq:{next_sequence}"
                            )),
                            predecessor: None,
                            scope: scope.clone(),
                            payload,
                        });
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
                    drafts.push(mneme_store::RecordDraft {
                        schema_version: 1,
                        kind: mneme_core::RecordKind::Relation,
                        record_id: fresh_rel,
                        revision_id: oracle::det_revision_id(&format!(
                            "code:rel-rev:{fresh_rel}:seq:{next_sequence}"
                        )),
                        predecessor: None,
                        scope: scope.clone(),
                        payload,
                    });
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
    repo_root: &str,
    git_rev: &str,
    file_count: usize,
) -> mneme_core::Payload {
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("external-id"),
            mneme_core::Value::string(format!("code:repo:{repo_name}")),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.to_owned()),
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
            mneme_core::Value::string(repo_root.to_owned()),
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
    git_rev: &str,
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
            mneme_core::Value::string(git_rev.to_owned()),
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
    path: &str,
    git_rev: &str,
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
                "code:sym:{repo_name}:{path}:{}:{}",
                sym.kind.as_str(),
                sym.qualified_name
            )),
        ),
        (
            mneme_core::Symbol::from("file"),
            mneme_core::Value::string(path.to_owned()),
        ),
        (
            mneme_core::Symbol::from("git-rev"),
            mneme_core::Value::string(git_rev.to_owned()),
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
