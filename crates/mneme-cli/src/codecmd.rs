//! First-class code indexing, clone/oracle ingest, and standing Datalog
//! analysis (`mneme code index`, `mneme code import-clones`,
//! `mneme code ingest-oracle`).

pub(crate) mod git;
pub(crate) mod oracle;
pub(crate) mod treesitter;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// Code indexing and analysis subcommands.
#[derive(clap::Subcommand)]
pub(crate) enum Command {
    /// Index a Git repository into Mneme source blobs, symbol entities, and
    /// typed code-graph relations via Tree-sitter (with incremental git diff).
    Index {
        /// Path to the Mneme workspace root.
        vault_root: PathBuf,
        /// Path to the Git repository root to index.
        repo_root: PathBuf,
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
        scip: Option<PathBuf>,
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
        vault_root: PathBuf,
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
        vault_root: PathBuf,
        /// Path to oracle JSON output (`-` for stdin).
        input: String,
        /// Oracle JSON format (`auto` detects from payload).
        #[arg(long, value_enum, default_value_t = oracle::OracleFormat::Auto)]
        kind: oracle::OracleFormat,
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
    vault_root: PathBuf,
    repo_root: PathBuf,
    scope: String,
    repo: Option<String>,
    rev: String,
    actor: String,
    idempotency_key: Option<String>,
    scip: Option<PathBuf>,
    mode: IndexMode,
    commit_mode: CommitMode,
}

struct OracleRequest {
    vault_root: PathBuf,
    input: String,
    kind: oracle::OracleFormat,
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

fn collect_existing_state(
    records: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    repo_name: &str,
    repo_entity_id: mneme_core::RecordId,
) -> ExistingRepoState {
    let mut state = ExistingRepoState {
        repo_record: None,
        files_by_path: BTreeMap::new(),
        sources_by_path: BTreeMap::new(),
        symbols_by_file: BTreeMap::new(),
        relations_by_id: BTreeMap::new(),
        bound_digests: BTreeSet::new(),
    };
    let prefix = format!("{repo_name}/");

    for rec in records {
        if rec.scope != *scope {
            continue;
        }
        match rec.kind {
            mneme_core::RecordKind::Entity => {
                if rec.record_id == repo_entity_id {
                    let prev_rev = prop_string(rec, "git-rev").map(str::to_owned);
                    state.repo_record = Some((rec.record_id, rec.revision_id, prev_rev));
                    continue;
                }
                if prop_string(rec, "repo") != Some(repo_name) {
                    continue;
                }
                let etype = rec
                    .payload
                    .get("entity-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str);
                if etype == Some("file") {
                    if let Some(path) = prop_string(rec, "path") {
                        state.files_by_path.insert(path.to_owned(), rec.clone());
                    }
                } else if let Some(file_path) = prop_string(rec, "file") {
                    state
                        .symbols_by_file
                        .entry(file_path.to_owned())
                        .or_default()
                        .push(rec.clone());
                }
            }
            mneme_core::RecordKind::SourceRevision => {
                if let Some(content) = rec.payload.get("content").and_then(|val| {
                    mneme_core::SourceContent::from_value(val, &mneme_core::Path::root()).ok()
                }) && let mneme_core::SourceContent::Retained(retained) = content
                {
                    state.bound_digests.insert(retained.digest());
                }
                if let Some(hint) = rec
                    .payload
                    .get("path-hint")
                    .and_then(mneme_core::Value::as_string)
                    && let Some(rel) = hint.strip_prefix(&prefix)
                {
                    state.sources_by_path.insert(rel.to_owned(), rec.clone());
                }
            }
            mneme_core::RecordKind::Relation => {
                state.relations_by_id.insert(rec.record_id, rec.clone());
            }
            _ => {}
        }
    }
    state
}

#[allow(unknown_lints)] // Octet structural exception: orchestrates git diff + AST index + atomic commit
fn run_index(req: IndexRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&req.scope)?;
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

    let mut workspace = crate::open_workspace(&req.vault_root)?;
    let snapshot = workspace
        .snapshot()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = snapshot.sequence.saturating_add(1);
    let repo_entity_id = oracle::det_record_id(&format!("code:repo:{repo_name}"));
    let state = collect_existing_state(&snapshot.records, &scope, &repo_name, repo_entity_id);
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
    let mut all_files: BTreeMap<String, mneme_core::RecordId> = BTreeMap::new();
    let mut all_symbols: Vec<treesitter::IndexedSymbolRef> = Vec::new();
    let deleted_set: BTreeSet<&str> = deleted_files.iter().map(String::as_str).collect();

    for (path, env) in &state.files_by_path {
        if !deleted_set.contains(path.as_str()) && !parsed_files.contains_key(path) {
            all_files.insert(path.clone(), env.record_id);
        }
    }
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
        let file_id = oracle::det_record_id(&format!("code:file:{repo_name}:{path}"));
        all_files.insert(path.clone(), file_id);
        for sym in &parsed.symbols {
            let sym_id = symbol_record_id(&repo_name, path, sym);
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

    let mut records_to_commit: Vec<mneme_store::RecordDraft> = Vec::new();
    let mut source_blobs: Vec<mneme_store::SourceBlobDraft> = Vec::new();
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
        let src_unchanged = existing_src.is_some_and(|env| retained_digest_of(env) == Some(digest));
        let (src_pin, src_rev_for_file) = if src_unchanged {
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
                source_blobs.push(mneme_store::SourceBlobDraft {
                    bytes: bytes.clone(),
                    media_type: media_sym,
                });
            }
            (mneme_core::SourcePin::new(src_id, src_rev), src_rev)
        };

        // File Entity
        let file_payload =
            build_file_payload(&repo_name, path, parsed.language, &new_rev, src_pin, digest);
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
            let sym_id = symbol_record_id(&repo_name, path, sym);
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
                &repo_name,
                path,
            );
            // in_repo(sym, repo)
            insert_code_relation(
                &mut desired_relations,
                "in_repo",
                sym_id,
                repo_entity_id,
                &repo_name,
                path,
            );
            // defines(parent_or_file, sym)
            let def_parent = sym
                .parent_qualified
                .as_deref()
                .and_then(|pq| sym_table.by_file_qname.get(&(path.clone(), pq.to_owned())))
                .map_or(file_id, |p| p.record_id);
            insert_code_relation(
                &mut desired_relations,
                "defines",
                def_parent,
                sym_id,
                &repo_name,
                path,
            );
            // exports(file, sym) for public symbols
            if sym.visibility == treesitter::Visibility::Public {
                insert_code_relation(
                    &mut desired_relations,
                    "exports",
                    file_id,
                    sym_id,
                    &repo_name,
                    path,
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
            &repo_name,
            path,
        );

        // Cross-file / intra-file resolved references (imports, calls, implements, tests).
        for edge in sym_table.resolve_file_references(parsed) {
            insert_code_relation(
                &mut desired_relations,
                edge.relation_type,
                edge.from,
                edge.to,
                &repo_name,
                &edge.origin_file,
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
                &repo_name,
                &edge.origin_file,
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
        let from_tomb =
            extract_ref_target(rel_env, "from").is_some_and(|id| tombstoned_entities.contains(&id));
        let to_tomb =
            extract_ref_target(rel_env, "to").is_some_and(|id| tombstoned_entities.contains(&id));
        let origin_replaced = prop_string(rel_env, "origin-file")
            .is_some_and(|origin| replaced_file_origins.contains(origin));
        let stale_in_replaced = origin_replaced && !desired_relations.contains_key(rel_id);
        if from_tomb || to_tomb || stale_in_replaced {
            tombstones.insert(*rel_id, (rel_env.revision_id, rel_env.kind));
        }
    }

    // Link backticked symbol references from Documents in this scope (`stale_doc_ref`).
    let doc_refs =
        link_document_symbol_refs(&mut workspace, &snapshot.records, &scope, next_sequence)?;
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
    let repo_needs_update = match &state.repo_record {
        Some((_, _, prev)) => prev.as_deref() != Some(new_rev.as_str()),
        None => true,
    };
    if repo_needs_update {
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
        snapshot.eligibility_generation,
        next_sequence,
        &tombstones,
    );

    let has_changes = !records_to_commit.is_empty() || retention.is_some();
    let mut committed = false;
    let mut final_revision = snapshot.revision;

    if req.commit_mode == CommitMode::Apply && has_changes {
        let key = req.idempotency_key.unwrap_or_else(|| {
            format!(
                "code-index:{repo_name}:{}:{new_rev}",
                prev_rev.as_deref().unwrap_or("initial")
            )
        });
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: snapshot.revision,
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
        committed = true;
        final_revision = outcome.revision;
    }

    let summary = serde_json::json!({
        "repo": repo_name,
        "scope": scope.to_string(),
        "prevRev": prev_rev,
        "gitRev": new_rev,
        "incremental": use_incremental,
        "dryRun": req.commit_mode == CommitMode::DryRun,
        "committed": committed,
        "baseRevision": snapshot.revision.to_hex(),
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
    let mut selectors = Vec::new();
    let mut suppressions = Vec::with_capacity(tombstones.len());

    for (idx, (&target, &(revision, kind))) in tombstones.iter().enumerate() {
        if selectors.is_empty() {
            let Ok(ordinal) = u32::try_from(idx) else {
                continue;
            };
            selectors.push(mneme_store::RetentionSelector {
                ordinal,
                kind: kind.symbol().to_owned(),
                target: Some(target),
                revision: Some(revision),
                digest: None,
            });
        }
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
    vault_root: PathBuf,
    input: &str,
    scope_str: &str,
    actor: String,
    idempotency_key: Option<String>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(input))?;
    let report = oracle::parse_vein_report(&raw).map_err(crate::CliError::Message)?;
    let scope = crate::parse_scope_id(scope_str)?;
    let mut workspace = crate::open_workspace(&vault_root)?;
    let snapshot = workspace
        .snapshot()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = snapshot.sequence.saturating_add(1);
    let (drafts, stats) =
        oracle::build_vein_drafts(&report, &snapshot.records, &scope, next_sequence);

    let mut committed = false;
    let mut revision = snapshot.revision;
    if !drafts.is_empty() {
        let key = idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
            format!("import-clones:{}:{}", scope, digest.to_hex())
        });
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: snapshot.revision,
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
        committed = true;
        revision = outcome.revision;
    }

    crate::print_json(&serde_json::json!({
        "scope": scope.to_string(),
        "committed": committed,
        "revision": revision.to_hex(),
        "matchesRead": stats.matches_read,
        "proposedCloneRelations": stats.clone_relations,
        "proposals": stats.proposals,
        "recordsWritten": drafts.len(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_ingest_oracle(req: OracleRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let raw = crate::read_input(Some(&req.input))?;
    let detected = match req.kind {
        oracle::OracleFormat::Auto => {
            oracle::detect_format(&raw).map_err(crate::CliError::Message)?
        }
        explicit => explicit,
    };
    if detected == oracle::OracleFormat::Vein {
        return run_import_clones(
            req.vault_root,
            &req.input,
            &req.scope,
            req.actor,
            req.idempotency_key,
        );
    }

    let verdicts = match detected {
        oracle::OracleFormat::CargoTest => {
            oracle::parse_cargo_test(&raw).map_err(crate::CliError::Message)?
        }
        oracle::OracleFormat::CargoOctet => {
            oracle::parse_cargo_octet(&raw).map_err(crate::CliError::Message)?
        }
        oracle::OracleFormat::JustProofs => {
            oracle::parse_just_proofs(&raw).map_err(crate::CliError::Message)?
        }
        oracle::OracleFormat::Auto | oracle::OracleFormat::Vein => Vec::new(),
    };

    let timestamp = match req.at.as_deref() {
        Some(text) => mneme_core::Timestamp::parse(text)
            .map_err(|msg| crate::CliError::Message(msg.to_owned()))?,
        None => crate::now_timestamp()?,
    };
    let scope = crate::parse_scope_id(&req.scope)?;
    let mut workspace = crate::open_workspace(&req.vault_root)?;
    let snapshot = workspace
        .snapshot()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let next_sequence = snapshot.sequence.saturating_add(1);

    let (drafts, verdict_count) = oracle::build_oracle_verdict_drafts(
        &verdicts,
        &snapshot.records,
        &scope,
        req.repo.as_deref(),
        req.git_rev.as_deref(),
        timestamp,
        next_sequence,
    );

    let mut committed = false;
    let mut revision = snapshot.revision;
    if !drafts.is_empty() {
        let key = req.idempotency_key.unwrap_or_else(|| {
            let digest = mneme_core::ContentDigest::of_source_bytes(raw.as_bytes());
            format!("ingest-oracle:{}:{}", scope, digest.to_hex())
        });
        let outcome = workspace
            .commit(mneme_store::CommitCommand {
                base: snapshot.revision,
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
        committed = true;
        revision = outcome.revision;
    }

    crate::print_json(&serde_json::json!({
        "scope": scope.to_string(),
        "committed": committed,
        "revision": revision.to_hex(),
        "verdictsIngested": verdict_count,
        "recordsWritten": drafts.len(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn link_document_symbol_refs(
    workspace: &mut mneme_store::Workspace,
    records: &[mneme_core::RecordEnvelope],
    scope: &mneme_core::ScopeId,
    next_sequence: u64,
) -> Result<Vec<mneme_store::RecordDraft>, crate::CliError> {
    let docs_present = records
        .iter()
        .any(|r| r.scope == *scope && r.kind == mneme_core::RecordKind::Document);
    if !docs_present {
        return Ok(Vec::new());
    }
    let existing_ids: BTreeSet<mneme_core::RecordId> = records
        .iter()
        .filter(|r| r.scope == *scope)
        .map(|r| r.record_id)
        .collect();
    let reads = mneme_doc::Documents::new(workspace)
        .current_reads()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let mut drafts = Vec::new();
    let mut emitted = BTreeSet::new();

    for rec in records {
        if rec.scope != *scope || rec.kind != mneme_core::RecordKind::Document {
            continue;
        }
        let Ok(bytes) = reads.source_bytes(rec.record_id) else {
            continue;
        };
        let Ok(text) = std::str::from_utf8(&bytes) else {
            continue;
        };
        for token in extract_doc_symbol_tokens(text) {
            let ref_id = oracle::det_record_id(&format!("code:docref:{}:{token}", rec.record_id));
            if !existing_ids.contains(&ref_id) && emitted.insert(ref_id) {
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
                                mneme_core::Value::string(rec.record_id.to_hex()),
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
                    record_id: ref_id,
                    revision_id: oracle::det_revision_id(&format!(
                        "code:docref-rev:{ref_id}:seq:{next_sequence}"
                    )),
                    predecessor: None,
                    scope: scope.clone(),
                    payload,
                });
            }

            let rel_id = oracle::det_record_id(&format!(
                "code:rel:references_symbol:{}:{ref_id}",
                rec.record_id
            ));
            if !existing_ids.contains(&rel_id) && emitted.insert(rel_id) {
                let doc_ref = mneme_core::Value::record(
                    mneme_core::Value::symbol("local-ref"),
                    vec![
                        rec.record_id.to_value(),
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
                    record_id: rel_id,
                    revision_id: oracle::det_revision_id(&format!(
                        "code:rel-rev:{rel_id}:seq:{next_sequence}"
                    )),
                    predecessor: None,
                    scope: scope.clone(),
                    payload,
                });
            }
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
            if bytes.get(idx..idx + 3) == Some(b"```") {
                if let Some(end) = text[idx + 3..].find("```") {
                    idx = idx + 3 + end + 3;
                    continue;
                }
                break;
            }
            if let Some(end) = text[idx + 1..].find('`') {
                let candidate = text[idx + 1..idx + 1 + end].trim();
                let clean = candidate.trim_end_matches("()");
                if is_code_symbol_token(clean) {
                    tokens.insert(clean.to_owned());
                }
                idx = idx + 1 + end + 1;
                continue;
            }
        }
        idx += 1;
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
    path: &str,
    sym: &treesitter::ParsedSymbol,
) -> mneme_core::RecordId {
    oracle::det_record_id(&format!(
        "code:sym:{repo_name}:{path}:{}:{}",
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
    path: &str,
    language: treesitter::LanguageKind,
    git_rev: &str,
    src_pin: mneme_core::SourcePin,
    digest: mneme_core::ContentDigest,
) -> mneme_core::Payload {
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
    let end_byte = i64::try_from(sym.end_byte_inclusive)
        .map_err(|_| crate::CliError::Message("symbol byte offset exceeds i64".to_owned()))?;
    let start_byte = i64::try_from(sym.start_byte)
        .map_err(|_| crate::CliError::Message("symbol byte offset exceeds i64".to_owned()))?;
    let start_line = i64::try_from(sym.start_line)
        .map_err(|_| crate::CliError::Message("symbol line exceeds i64".to_owned()))?;
    let end_line = i64::try_from(sym.end_line)
        .map_err(|_| crate::CliError::Message("symbol line exceeds i64".to_owned()))?;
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

fn insert_code_relation(
    out: &mut BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    rel_type: &str,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    repo_name: &str,
    origin_file: &str,
) {
    let rel_id = oracle::det_record_id(&format!("code:rel:{rel_type}:{from}:{to}"));
    let props = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("origin-file"),
            mneme_core::Value::string(origin_file.to_owned()),
        ),
        (
            mneme_core::Symbol::from("repo"),
            mneme_core::Value::string(repo_name.to_owned()),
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
