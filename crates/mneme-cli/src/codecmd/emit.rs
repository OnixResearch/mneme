//! File, source-revision, symbol, SCIP overlay, and relation draft emission.

use super::index::{IndexAccum, IndexPlan};
use super::payloads::{
    RelationOrigin, build_file_payload, build_symbol_payload, extract_ref_target,
    insert_code_relation, prop_string, retained_digest_of, symbol_record_id,
};
use super::{git, oracle, treesitter};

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

struct EmittedFile {
    file_id: mneme_core::RecordId,
    src_pin: mneme_core::SourcePin,
}

struct FileRecord {
    file_id: mneme_core::RecordId,
    src_rev: mneme_core::RevisionId,
    payload: mneme_core::Payload,
}

pub(super) fn emit_parsed_file(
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
    let staged = new_source_revision(plan, path, parsed, bytes, digest, &acc.staged_digests)?;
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
    staged_digests: &std::collections::BTreeMap<mneme_core::ContentDigest, mneme_core::Symbol>,
) -> Result<StagedSource, crate::CliError> {
    let (record_id, revision_id) = source_record_ids(plan, path, digest);
    let media_sym = staged_digests
        .get(&digest)
        .cloned()
        .unwrap_or_else(|| mneme_core::Symbol::from(parsed.language.media_type()));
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
    if let std::collections::btree_map::Entry::Vacant(slot) = acc.staged_digests.entry(digest) {
        slot.insert(media.clone());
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

pub(super) fn apply_scip_overlay(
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

pub(super) fn reconcile_relation_drafts(plan: &IndexPlan<'_>, acc: &mut IndexAccum) {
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

pub(super) fn tombstone_stale_relations(plan: &IndexPlan<'_>, acc: &mut IndexAccum) {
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
