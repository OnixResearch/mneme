//! Indexed read-only record loader for [`super::platonic`] on large multi-repo code vaults.
//!
//! Avoids calling `Workspace::snapshot()` on million-record code vaults (such as
//! a 7-repo fleet code graph) by querying only Platonic-relevant entity types and
//! relation types through the SQLite projection index and fetching current records
//! exclusively for those matching IDs and their endpoints.

use std::collections::BTreeSet;

use mneme_core::{RecordEnvelope, RecordId, ScopeId};
use mneme_store::{EntityQuery, MAX_METADATA_PAGE_SIZE, RelationQuery, Workspace};

/// Threshold above which [`super::platonic::analyze_platonic`] switches from full
/// workspace snapshot to SQLite-indexed selective record loading.
pub(super) const INDEXED_PLATONIC_THRESHOLD: usize = 50_000;

const PLATONIC_ENTITY_TYPES: &[&str] = &[
    "seam_cluster",
    "type_shape",
    "platonic_cluster",
    "vein_unit",
    "oracle_verdict",
    "repo",
    "document",
    "note",
    "paper",
    "adr",
    "spec",
    "design_doc",
];

const PLATONIC_RELATION_TYPES: &[&str] = &[
    "member_of",
    "isomorphic_type_shape",
    "ast_clone_of",
    "similar_structure",
    "oracle_verdict",
    "documents",
    "governs",
    "decides",
    "explains",
    "binds",
];

/// Load the compact subset of records needed by `CodeEpistemicGraph::build`
/// without deserializing millions of call-graph edges or source revisions.
pub(super) fn load_platonic_records(
    workspace: &Workspace,
    scope: Option<&ScopeId>,
) -> Result<Vec<RecordEnvelope>, String> {
    let mut ids = BTreeSet::<RecordId>::new();
    collect_platonic_entity_ids(workspace, scope, &mut ids)?;
    collect_platonic_relation_ids(workspace, scope, &mut ids)?;
    fetch_scoped_records(workspace, scope, ids)
}

fn collect_platonic_entity_ids(
    workspace: &Workspace,
    scope: Option<&ScopeId>,
    ids: &mut BTreeSet<RecordId>,
) -> Result<(), String> {
    for entity_type in PLATONIC_ENTITY_TYPES {
        let mut query = EntityQuery {
            scope: scope.cloned(),
            entity_type: Some((*entity_type).to_owned()),
            external_id: None,
            after: None,
            limit: Some(MAX_METADATA_PAGE_SIZE),
        };
        loop {
            let page = workspace
                .query_entities(&query)
                .map_err(|err| format!("indexed entity query failed: {err}"))?;
            ids.extend(page.items.into_iter().map(|item| item.record_id));
            if !page.has_more {
                break;
            }
            query.after = page.next_after;
        }
    }
    Ok(())
}

fn collect_platonic_relation_ids(
    workspace: &Workspace,
    scope: Option<&ScopeId>,
    ids: &mut BTreeSet<RecordId>,
) -> Result<(), String> {
    for rel_type in PLATONIC_RELATION_TYPES {
        let mut query = RelationQuery {
            scope: scope.cloned(),
            relation_type: Some((*rel_type).to_owned()),
            from_id: None,
            to_id: None,
            after: None,
            limit: Some(MAX_METADATA_PAGE_SIZE),
        };
        loop {
            let page = workspace
                .query_relations(&query)
                .map_err(|err| format!("indexed relation query failed: {err}"))?;
            for item in page.items {
                ids.insert(item.record_id);
                ids.extend(item.from_id);
                ids.extend(item.to_id);
            }
            if !page.has_more {
                break;
            }
            query.after = page.next_after;
        }
    }
    Ok(())
}

pub(super) fn read_retained_snippet(
    vault_path: &std::path::Path,
    src: &RecordEnvelope,
    max_bytes: usize,
) -> Option<String> {
    let val = src.payload.get("content")?;
    let mneme_core::SourceContent::Retained(ret) =
        mneme_core::SourceContent::from_value(val, &mneme_core::Path::root()).ok()?
    else {
        return None;
    };
    let bytes = mneme_store::payload::read(vault_path, ret.digest()).ok()?;
    Some(String::from_utf8_lossy(&bytes[..bytes.len().min(max_bytes)]).into_owned())
}

pub(super) fn entity_summary_text(rec: &RecordEnvelope) -> String {
    let Some(props) = rec
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
    else {
        return String::new();
    };
    props
        .iter()
        .filter_map(|(k, v)| {
            matches!(
                k.as_symbol().map(mneme_core::Symbol::as_str),
                Some("summary" | "description" | "notes" | "topic" | "abstract")
            )
            .then(|| v.as_string())
            .flatten()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fetch_scoped_records(
    workspace: &Workspace,
    scope: Option<&ScopeId>,
    ids: BTreeSet<RecordId>,
) -> Result<Vec<RecordEnvelope>, String> {
    let mut records = Vec::with_capacity(ids.len());
    for record_id in ids {
        match workspace.current_record(record_id) {
            Ok(Some(rec)) if scope.is_none_or(|s| rec.scope == *s) => records.push(rec),
            Ok(Some(_) | None) | Err(mneme_store::Failure::RetentionSuppressed { .. }) => {}
            Err(err) => return Err(format!("indexed record lookup failed: {err}")),
        }
    }
    Ok(records)
}
