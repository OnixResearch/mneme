//! Repository indexing orchestration, incremental diff planning, and tombstone retention.

use super::docrefs::{DocScopeFilter, link_document_symbol_refs, parse_doc_scope_filters};
use super::emit::{
    apply_scip_overlay, emit_parsed_file, reconcile_relation_drafts, tombstone_stale_relations,
};
use super::payloads::{build_repo_payload, indexed_symbol_from_envelope, symbol_record_id};
use super::state::{
    ExistingRepoState, RepoRecordMeta, collect_existing_state_indexed, collect_repo_record,
};
use super::{CommitMode, IndexMode, IndexRequest, git, oracle, treesitter};

pub(super) fn run_index(req: IndexRequest) -> Result<std::process::ExitCode, crate::CliError> {
    let inputs = prepare_index_inputs(&req)?;
    let head = open_repo_head(&req, &inputs)?;
    let prev_rev = head
        .repo_record
        .as_ref()
        .and_then(|(_, _, rev)| rev.as_deref());
    if is_incremental_noop(&req, &inputs, prev_rev) {
        print_index_summary(noop_index_summary(
            &inputs,
            head.ws_status.revision,
            req.commit_mode,
        ))?;
        return Ok(std::process::ExitCode::SUCCESS);
    }
    let mut opened = open_index_workspace(head, &inputs)?;
    let loaded = load_index_changes(&inputs, &opened, &req)?;
    let build = assemble_index(&inputs, &opened, &loaded, req.scip.as_deref())?;
    let is_dry_run = req.commit_mode == CommitMode::DryRun;
    let outcome = commit_index_if_requested(req, &inputs, &mut opened, build)?;
    print_index_summary(index_summary(
        &inputs, &opened, &loaded, is_dry_run, outcome,
    ))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn is_incremental_noop(req: &IndexRequest, inputs: &IndexInputs, prev_rev: Option<&str>) -> bool {
    req.mode == IndexMode::Incremental
        && prev_rev == Some(inputs.new_rev.as_str())
        && req.scip.is_none()
        && req.doc_scopes.is_empty()
}

fn noop_index_summary<'a>(
    inputs: &'a IndexInputs,
    base_revision: mneme_core::WorkspaceRevisionId,
    commit_mode: CommitMode,
) -> IndexSummary<'a> {
    IndexSummary {
        repo_name: &inputs.repo_name,
        scope: &inputs.scope,
        prev_rev: Some(inputs.new_rev.as_str()),
        new_rev: &inputs.new_rev,
        incremental: true,
        dry_run: commit_mode == CommitMode::DryRun,
        committed: false,
        base_revision,
        revision: base_revision,
        files_indexed: 0,
        files_deleted: 0,
        records_written: 0,
        tombstoned_records: 0,
    }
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

struct RepoWorkspaceHead {
    workspace: mneme_store::Workspace,
    ws_status: mneme_store::WorkspaceStatus,
    repo_entity_id: mneme_core::RecordId,
    repo_record: Option<RepoRecordMeta>,
}

fn open_repo_head(
    req: &IndexRequest,
    inputs: &IndexInputs,
) -> Result<RepoWorkspaceHead, crate::CliError> {
    let workspace = open_index_storage(req)?;
    let ws_status = workspace_status(&workspace)?;
    let repo_entity_id = oracle::det_record_id(&format!("code:repo:{}", inputs.repo_name));
    let repo_record = collect_repo_record(&workspace, &inputs.scope, repo_entity_id)?;
    Ok(RepoWorkspaceHead {
        workspace,
        ws_status,
        repo_entity_id,
        repo_record,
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
    head: RepoWorkspaceHead,
    inputs: &IndexInputs,
) -> Result<OpenedIndex, crate::CliError> {
    let next_sequence = head.ws_status.sequence.saturating_add(1);
    let state = collect_existing_state_indexed(
        &head.workspace,
        &inputs.scope,
        &inputs.repo_name,
        head.repo_entity_id,
        head.repo_record,
    )?;
    let prev_rev = previous_repo_revision(&state);
    Ok(OpenedIndex {
        workspace: head.workspace,
        ws_status: head.ws_status,
        next_sequence,
        repo_entity_id: head.repo_entity_id,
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

pub(super) fn workspace_status(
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

pub(super) struct IndexAccum {
    pub(super) drafts: Vec<mneme_store::RecordDraft>,
    pub(super) source_blobs: Vec<mneme_store::SourceBlobDraft>,
    pub(super) staged_digests:
        std::collections::BTreeMap<mneme_core::ContentDigest, mneme_core::Symbol>,
    pub(super) desired_relations:
        std::collections::BTreeMap<mneme_core::RecordId, mneme_core::Payload>,
    pub(super) replaced_file_origins: std::collections::BTreeSet<String>,
    pub(super) tombstones: std::collections::BTreeMap<
        mneme_core::RecordId,
        (mneme_core::RevisionId, mneme_core::RecordKind),
    >,
    pub(super) tombstoned_entities: std::collections::BTreeSet<mneme_core::RecordId>,
}

struct IndexCapacity {
    symbols: usize,
    files: usize,
}

impl IndexAccum {
    fn new(
        staged_digests: std::collections::BTreeMap<mneme_core::ContentDigest, mneme_core::Symbol>,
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

pub(super) struct IndexPlan<'a> {
    pub(super) repo_name: &'a str,
    pub(super) scope: &'a mneme_core::ScopeId,
    pub(super) new_rev: &'a str,
    pub(super) next_sequence: u64,
    pub(super) repo_entity_id: mneme_core::RecordId,
    pub(super) canonical_repo: &'a std::path::Path,
    pub(super) state: &'a ExistingRepoState,
    pub(super) sym_table: &'a treesitter::RepoSymbolTable,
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

#[cfg(test)]
mod tests {
    use super::*;

    struct ParsedTableFixture {
        parsed_map: std::collections::BTreeMap<String, treesitter::ParsedFile>,
        table: treesitter::RepoSymbolTable,
        ids: std::collections::BTreeMap<(String, String), mneme_core::RecordId>,
    }

    fn build_parsed_table(sources: &[(&str, &str)]) -> Result<ParsedTableFixture, String> {
        let mut parsed_map = std::collections::BTreeMap::new();
        let mut file_ids = std::collections::BTreeMap::new();
        let mut symbols = Vec::new();
        let mut ids = std::collections::BTreeMap::new();
        for &(path, src) in sources {
            let parsed = treesitter::parse_file(path, src.as_bytes())?;
            file_ids.insert(
                path.to_owned(),
                oracle::det_record_id(&format!("code:file:test:{path}")),
            );
            for sym in &parsed.symbols {
                let record_id = symbol_record_id("test", &parsed, sym);
                ids.insert((path.to_owned(), sym.qualified_name.clone()), record_id);
                symbols.push(treesitter::IndexedSymbolRef {
                    record_id,
                    file_path: path.to_owned(),
                    kind: sym.kind,
                    name: sym.name.clone(),
                    qualified_name: sym.qualified_name.clone(),
                });
            }
            parsed_map.insert(path.to_owned(), parsed);
        }
        let table = treesitter::RepoSymbolTable::build(file_ids, symbols);
        Ok(ParsedTableFixture {
            parsed_map,
            table,
            ids,
        })
    }

    #[test]
    fn treesitter_resolve_symbol_blocks_false_method_and_qualified_calls() -> Result<(), String> {
        let sources = [
            (
                "src/lib.rs",
                "mod caller;\nmod delivery;\nmod helper;\nmod keys;\nmod nested;\nmod rec;\nmod cursor;\nmod unique;\n",
            ),
            (
                "src/keys.rs",
                "pub struct ZeroizingTopicKeys;\nimpl ZeroizingTopicKeys {\n    pub fn with_capacity(_n: usize) -> Self { Self }\n}\n",
            ),
            (
                "src/rec.rs",
                "pub struct Recording;\nimpl Recording {\n    pub fn format(&self) {}\n}\npub fn dup_free() {}\n",
            ),
            (
                "src/delivery.rs",
                "pub struct Delivery;\nimpl Delivery {\n    pub fn clone(&self) -> Self { Self }\n}\n",
            ),
            (
                "src/cursor.rs",
                "pub struct Cursor;\nimpl Cursor {\n    pub fn expect(&self, _m: &str) {}\n}\n",
            ),
            (
                "src/nested.rs",
                "pub mod inner {\n    pub struct Codec;\n    impl Codec {\n        pub fn decode() {}\n    }\n}\n",
            ),
            (
                "src/helper.rs",
                "pub fn compute() {}\npub fn imported_free() {}\n",
            ),
            (
                "src/unique.rs",
                "pub fn unique_repo_free() {}\npub fn imported_free() {}\npub fn dup_free() {}\n",
            ),
            (
                "src/caller.rs",
                concat!(
                    "use crate::delivery;\n",
                    "use crate::helper::{self, imported_free};\n",
                    "fn local_helper() {}\n",
                    "pub fn bad_calls(opt: Option<u8>, s: String) {\n",
                    "    let _ = Vec::with_capacity(8);\n",
                    "    let _ = std::fmt::format(format_args!(\"ok\"));\n",
                    "    let _ = s.clone();\n",
                    "    let _ = s.format();\n",
                    "    let _ = opt.expect(\"msg\");\n",
                    "    dup_free();\n",
                    "}\n",
                    "pub fn good_calls() {\n",
                    "    local_helper();\n",
                    "    imported_free();\n",
                    "    helper::compute();\n",
                    "    unique_repo_free();\n",
                    "    let _ = ZeroizingTopicKeys::with_capacity(4);\n",
                    "    Codec::decode();\n",
                    "}\n",
                ),
            ),
        ];

        let ParsedTableFixture {
            parsed_map,
            table,
            ids,
        } = build_parsed_table(&sources)?;
        let caller = parsed_map
            .get("src/caller.rs")
            .ok_or_else(|| "missing src/caller.rs".to_owned())?;
        let edges = table.resolve_file_references(caller);

        let bad_id = ids
            .get(&("src/caller.rs".to_owned(), "bad_calls".to_owned()))
            .copied()
            .ok_or_else(|| "missing bad_calls".to_owned())?;
        let bad_call_targets: Vec<mneme_core::RecordId> = edges
            .iter()
            .filter(|e| e.relation_type == "calls" && e.from == bad_id)
            .map(|e| e.to)
            .collect();
        assert!(
            bad_call_targets.is_empty(),
            "external qualified calls and bare method calls must emit zero bogus edges, got {bad_call_targets:?}"
        );

        let good_id = ids
            .get(&("src/caller.rs".to_owned(), "good_calls".to_owned()))
            .copied()
            .ok_or_else(|| "missing good_calls".to_owned())?;
        let good_targets: std::collections::BTreeSet<mneme_core::RecordId> = edges
            .iter()
            .filter(|e| e.relation_type == "calls" && e.from == good_id)
            .map(|e| e.to)
            .collect();
        for expected in [
            ("src/caller.rs", "local_helper"),
            ("src/helper.rs", "imported_free"),
            ("src/helper.rs", "compute"),
            ("src/unique.rs", "unique_repo_free"),
            ("src/keys.rs", "ZeroizingTopicKeys::with_capacity"),
            ("src/nested.rs", "inner::Codec::decode"),
        ] {
            let target_id = ids
                .get(&(expected.0.to_owned(), expected.1.to_owned()))
                .copied()
                .ok_or_else(|| format!("missing {expected:?}"))?;
            assert!(
                good_targets.contains(&target_id),
                "expected legitimate call edge to {expected:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn incremental_noop_guard_checks_mode_rev_scip_and_doc_scopes() -> Result<(), crate::CliError> {
        let scope = crate::parse_scope_id("project:code")?;
        let inputs = IndexInputs {
            scope,
            doc_scope_filters: Vec::new(),
            canonical_repo: std::path::PathBuf::from("/tmp/repo"),
            repo_name: "demo".to_owned(),
            new_rev: "abc123".to_owned(),
        };
        let mut req = IndexRequest {
            vault_root: std::path::PathBuf::from("/tmp/vault"),
            repo_root: std::path::PathBuf::from("/tmp/repo"),
            scope: "project:code".to_owned(),
            repo: Some("demo".to_owned()),
            rev: "HEAD".to_owned(),
            actor: "code-indexer".to_owned(),
            idempotency_key: None,
            scip: None,
            doc_scopes: Vec::new(),
            mode: IndexMode::Incremental,
            commit_mode: CommitMode::Apply,
        };
        assert!(is_incremental_noop(&req, &inputs, Some("abc123")));
        assert!(!is_incremental_noop(&req, &inputs, Some("def456")));
        assert!(!is_incremental_noop(&req, &inputs, None));

        req.mode = IndexMode::Full;
        assert!(!is_incremental_noop(&req, &inputs, Some("abc123")));
        req.mode = IndexMode::Incremental;

        req.scip = Some(std::path::PathBuf::from("/tmp/index.scip.json"));
        assert!(!is_incremental_noop(&req, &inputs, Some("abc123")));
        req.scip = None;

        req.doc_scopes = vec!["user:*".to_owned()];
        assert!(!is_incremental_noop(&req, &inputs, Some("abc123")));
        Ok(())
    }
}
