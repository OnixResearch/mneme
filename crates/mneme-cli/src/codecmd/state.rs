//! Workspace metadata queries and existing indexed-repository state.

use super::oracle;
use super::payloads::{prop_string, retained_source_of};

pub(super) type RepoRecordMeta = (mneme_core::RecordId, mneme_core::RevisionId, Option<String>);

pub(super) struct ExistingRepoState {
    pub(super) repo_record: Option<RepoRecordMeta>,
    pub(super) files_by_path: std::collections::BTreeMap<String, mneme_core::RecordEnvelope>,
    pub(super) sources_by_path: std::collections::BTreeMap<String, mneme_core::RecordEnvelope>,
    pub(super) symbols_by_file: std::collections::BTreeMap<String, Vec<mneme_core::RecordEnvelope>>,
    pub(super) relations_by_id:
        std::collections::BTreeMap<mneme_core::RecordId, mneme_core::RecordEnvelope>,
    pub(super) bound_digests:
        std::collections::BTreeMap<mneme_core::ContentDigest, mneme_core::Symbol>,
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

pub(super) fn store_error(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

/// Capacity for one bounded metadata page; the projection never returns more.
pub(super) fn metadata_page_capacity() -> usize {
    usize::try_from(mneme_store::MAX_METADATA_PAGE_SIZE).unwrap_or(1)
}

pub(super) fn query_entities_paged(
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

pub(super) fn query_relations_paged(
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

pub(super) fn query_documents_paged(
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

pub(super) fn collect_existing_state_indexed(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    repo_name: &str,
    repo_entity_id: mneme_core::RecordId,
    repo_record: Option<RepoRecordMeta>,
) -> Result<ExistingRepoState, crate::CliError> {
    let is_unindexed = repo_record.is_none();
    let mut state = empty_existing_state(repo_record);
    if is_unindexed {
        return Ok(state);
    }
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
    collect_existing_relations(workspace, scope, repo_entity_id, &mut state)?;
    Ok(state)
}

fn empty_existing_state(repo_record: Option<RepoRecordMeta>) -> ExistingRepoState {
    ExistingRepoState {
        repo_record,
        files_by_path: std::collections::BTreeMap::new(),
        sources_by_path: std::collections::BTreeMap::new(),
        symbols_by_file: std::collections::BTreeMap::new(),
        relations_by_id: std::collections::BTreeMap::new(),
        bound_digests: std::collections::BTreeMap::new(),
    }
}

pub(super) fn collect_repo_record(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    repo_entity_id: mneme_core::RecordId,
) -> Result<Option<RepoRecordMeta>, crate::CliError> {
    let Some(repo_rec) = lookup_current_record(workspace, repo_entity_id)? else {
        return Ok(None);
    };
    if repo_rec.scope != *scope || repo_rec.kind != mneme_core::RecordKind::Entity {
        return Ok(None);
    }
    let prev_rev = prop_string(&repo_rec, "git-rev").map(str::to_owned);
    Ok(Some((repo_rec.record_id, repo_rec.revision_id, prev_rev)))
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
    if let Some((digest, media)) = retained_source_of(&src_rec) {
        state.bound_digests.entry(digest).or_insert(media);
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
    repo_entity_id: mneme_core::RecordId,
    state: &mut ExistingRepoState,
) -> Result<(), crate::CliError> {
    let repo_entity_ids = collect_repo_entity_ids(repo_entity_id, state);
    for meta in query_relations_paged(workspace, Some(scope), None)? {
        let touches_repo = meta.from_id.is_some_and(|id| repo_entity_ids.contains(&id))
            || meta.to_id.is_some_and(|id| repo_entity_ids.contains(&id));
        if !touches_repo {
            continue;
        }
        if let Some(rec) = lookup_current_record(workspace, meta.record_id)? {
            state.relations_by_id.insert(rec.record_id, rec);
        }
    }
    Ok(())
}

fn collect_repo_entity_ids(
    repo_entity_id: mneme_core::RecordId,
    state: &ExistingRepoState,
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let mut ids = std::collections::BTreeSet::new();
    ids.insert(repo_entity_id);
    for env in state.files_by_path.values() {
        ids.insert(env.record_id);
    }
    for envs in state.symbols_by_file.values() {
        for env in envs {
            ids.insert(env.record_id);
        }
    }
    ids
}
