//! Document backtick-token scanning and document-to-symbol reference linking.

use super::payloads::{extract_ref_target, prop_string};
use super::state::{
    lookup_current_record, metadata_page_capacity, query_documents_paged, query_entities_paged,
    query_relations_paged,
};
use super::{oracle, treesitter};

/// Filter applied to document scopes while scanning for symbol references.
///
/// A filter is either one exact scope or one scope class,
/// and both forms are matched explicitly.
#[derive(Clone, Debug, PartialEq, Eq)]
// Exact scope and scope class must be checked separately.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum DocScopeFilter {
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

pub(super) fn parse_doc_scope_filters(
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

pub(super) fn link_document_symbol_refs(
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

