//! Bounded remote query, curator, and barrier RPC (`mneme.aspen-query-rpc.v1`).
//!
//! Every request names one `scope` and carries `authorityRefs`; the relay
//! admits it only when every reference names a grant bound to the connecting
//! peer's user, the grants cover the operation, and the scope is one of theirs
//! (see [`super::access`]). Nothing in a request widens that grant: unknown
//! fields, duplicate keys, and fields the named operation does not read are
//! refused, even when sent as `null`. Recall and Datalog reads are read-only;
//! curator dispatch commits only proposed records through
//! `memory discover-relations`, pinned to the base revision the relay sampled,
//! and runs only when the workspace revision moved past the last curated one.
//! A barrier advances only to a head whose lineage provably descends from the
//! recorded barrier's (see [`super::state`]). Wire integers are fixed-width
//! (`u32`/`u64`) and converted with checks where they bound collections.

pub(crate) const QUERY_SCHEMA: &str = "mneme.aspen-query-rpc.v1";

const MAX_QUERY_BYTES: usize = 4_096;
const DEFAULT_RECALL_ITEMS: u32 = 8;
const MAX_RECALL_ITEMS: u32 = 64;
const DEFAULT_RECALL_BYTES: u32 = 16 * 1024;
const MAX_RECALL_BYTES: u32 = 256 * 1024;
const MAX_QUOTE_BYTES: usize = 4_096;
const RECALL_TIME_MS: u128 = 2_000;
const MAX_RULES_BYTES: usize = 1024 * 1024;
const MAX_RELATION_BYTES: usize = 128;
const DEFAULT_QUERY_ROWS: u32 = 100;
const MAX_QUERY_ROWS: u32 = 1_000;
const DEFAULT_MAX_WORK: u64 = 100_000;
const MAX_MAX_WORK: u64 = 1_000_000;
const DEFAULT_RESULT_ROWS: u32 = 1_000;
const MAX_RESULT_ROWS: u32 = 10_000;
const DEFAULT_QUERY_TIMEOUT_MS: u64 = 5_000;
const MAX_QUERY_TIMEOUT_MS: u64 = 30_000;
const DEFAULT_CURATOR_TIMEOUT_MS: u64 = 30_000;
const MAX_CURATOR_TIMEOUT_MS: u64 = 120_000;
/// Process start-up allowance on top of an engine time budget.
const CHILD_STARTUP_SLACK_MS: u64 = 5_000;
const MAX_CHILD_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
const RELAY_ACTOR: &str = "aspen-relay";
const CURATOR_ACTOR: &str = "aspen-curator";
/// Fields every query request carries.
const COMMON_FIELDS: [&str; 4] = ["schema", "op", "authorityRefs", "scope"];
/// The optional fields each operation reads.
const OPERATION_FIELDS: [(&str, &[&str]); 5] = [
    (
        "recall-lexical",
        &["query", "limit", "maxBytes", "revision"],
    ),
    (
        "query-datalog",
        &[
            "rulesJson",
            "relation",
            "limit",
            "maxWork",
            "maxRows",
            "timeoutMs",
            "revision",
        ],
    ),
    ("dispatch-curator", &["timeoutMs"]),
    (
        "put-barrier",
        &["eligibilityGeneration", "headDigest", "lineage", "ancestry"],
    ),
    ("get-barrier", &[]),
];

/// One query RPC request.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct QueryRequest {
    pub(crate) schema: String,
    pub(crate) op: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) authority_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) limit: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_bytes: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rules_json: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) relation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_work: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) max_rows: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) eligibility_generation: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) head_digest: Option<String>,
    /// A published barrier head's history lineage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) lineage: Option<super::lineage::Lineage>,
    /// The proof that a published barrier descends from the recorded one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ancestry: Option<super::lineage::Ancestry>,
}

impl QueryRequest {
    /// A request for `op` on `scope` under `authority_refs`.
    pub(crate) fn new(op: &str, scope: &str, authority_refs: &[String]) -> Self {
        Self {
            schema: QUERY_SCHEMA.to_owned(),
            op: op.to_owned(),
            authority_refs: authority_refs.to_vec(),
            scope: Some(scope.to_owned()),
            ..Self::default()
        }
    }
}

/// One query RPC receipt.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QueryResponse {
    pub(crate) schema: String,
    pub(crate) decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) result: Option<serde_json::Value>,
}

fn admitted(result: serde_json::Value) -> QueryResponse {
    QueryResponse {
        schema: QUERY_SCHEMA.to_owned(),
        decision: "admitted".to_owned(),
        detail: None,
        result: Some(result),
    }
}

fn refused(detail: String) -> QueryResponse {
    QueryResponse {
        schema: QUERY_SCHEMA.to_owned(),
        decision: "refused".to_owned(),
        detail: Some(detail),
        result: None,
    }
}

/// Serve one query RPC frame whose top-level keys are `keys`.
pub(super) fn handle(
    relay: &super::Relay,
    peer_uid: Option<u32>,
    frame: &str,
    keys: &std::collections::BTreeSet<String>,
) -> QueryResponse {
    let request = match serde_json::from_str::<QueryRequest>(frame) {
        Ok(request) => request,
        Err(error) => return refused(format!("malformed query request: {error}")),
    };
    match dispatch(relay, peer_uid, &request, keys) {
        Ok(result) => admitted(result),
        Err(detail) => refused(detail),
    }
}

fn dispatch(
    relay: &super::Relay,
    peer_uid: Option<u32>,
    request: &QueryRequest,
    keys: &std::collections::BTreeSet<String>,
) -> Result<serde_json::Value, String> {
    if request.schema != QUERY_SCHEMA {
        return Err(format!("unsupported schema {:?}", request.schema));
    }
    let (_, fields) = OPERATION_FIELDS
        .iter()
        .find(|(operation, _)| *operation == request.op)
        .ok_or_else(|| format!("unknown query operation {:?}", request.op))?;
    let access = relay
        .policy
        .authorize(peer_uid, &request.authority_refs, &request.op)?;
    let text = request
        .scope
        .as_deref()
        .ok_or_else(|| "missing scope".to_owned())?;
    let scope = crate::parse_scope_id(text).map_err(|error| error.to_string())?;
    access.require(&scope.to_string())?;
    only_fields(&request.op, keys, fields)?;
    match request.op.as_str() {
        "recall-lexical" => recall(relay, &scope, request),
        "query-datalog" => query_datalog(relay, &scope, request),
        "dispatch-curator" => dispatch_curator(relay, &scope, request),
        "put-barrier" => put_barrier(relay, &scope, request),
        "get-barrier" => get_barrier(relay, &scope),
        other => Err(format!("unknown query operation {other:?}")),
    }
}

/// Refuse any field, present even as `null`, that the operation does not read.
fn only_fields(
    operation: &str,
    keys: &std::collections::BTreeSet<String>,
    allowed: &[&str],
) -> Result<(), String> {
    match keys
        .iter()
        .find(|key| !COMMON_FIELDS.contains(&key.as_str()) && !allowed.contains(&key.as_str()))
    {
        Some(field) => Err(format!("field {field:?} is not accepted by {operation}")),
        None => Ok(()),
    }
}

/// An optional bound, defaulted, refused above its maximum or at zero.
fn bounded<T: Copy + PartialOrd + Default + std::fmt::Display>(
    value: Option<T>,
    default: T,
    maximum: T,
    name: &str,
) -> Result<T, String> {
    let value = value.unwrap_or(default);
    if value <= T::default() || value > maximum {
        return Err(format!(
            "{name} must be between 1 and {maximum}, got {value}"
        ));
    }
    Ok(value)
}

fn parse_revision(text: &str) -> Result<mneme_core::WorkspaceRevisionId, String> {
    mneme_core::WorkspaceRevisionId::from_hex(text)
        .map_err(|_| format!("revision {text:?} is not a 32-digit workspace revision"))
}

/// A wire count as a collection bound.
fn count_bound(value: u32, name: &str) -> Result<usize, String> {
    usize::try_from(value).map_err(|error| format!("{name} {value}: {error}"))
}

fn open_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| format!("open workspace: {error}"))
}

fn recall(
    relay: &super::Relay,
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<serde_json::Value, String> {
    let root = relay.workspace()?;
    let query = request.query.as_deref().unwrap_or_default().trim();
    if query.is_empty() || query.len() > MAX_QUERY_BYTES {
        return Err(format!(
            "query must be non-empty and at most {MAX_QUERY_BYTES} bytes"
        ));
    }
    let limit = bounded(
        request.limit,
        DEFAULT_RECALL_ITEMS,
        MAX_RECALL_ITEMS,
        "limit",
    )?;
    let max_bytes = bounded(
        request.max_bytes,
        DEFAULT_RECALL_BYTES,
        MAX_RECALL_BYTES,
        "maxBytes",
    )?;
    let limit = count_bound(limit, "limit")?;
    let max_bytes = count_bound(max_bytes, "maxBytes")?;
    let mut workspace = open_workspace(root)?;
    let revision = match request.revision.as_deref() {
        Some(text) => parse_revision(text)?,
        None => workspace
            .current_revision()
            .map_err(|error| format!("workspace revision: {error}"))?,
    };
    let at = crate::now_timestamp().map_err(|error| error.to_string())?;
    let mut recall_request =
        mneme_recall::Request::lexical(RELAY_ACTOR, scope.clone(), revision, at, query);
    recall_request.max_items = limit;
    recall_request.max_context_bytes = max_bytes;
    recall_request.max_quote_bytes = max_bytes.min(MAX_QUOTE_BYTES);
    recall_request.max_time_ms = RECALL_TIME_MS;
    let response = mneme_recall::Service::new(&mut workspace)
        .recall(recall_request)
        .map_err(|error| format!("recall: {error}"))?;
    let (hits, dropped) = verified_hits(&workspace, scope, &response.candidates)?;
    Ok(serde_json::json!({
        "scope": scope.to_string(),
        "query": query,
        "status": response.status.name(),
        "requestedRevision": response.context.requested_revision.to_hex(),
        "servedRevision": response.context.served_revision.to_hex(),
        "currentRevision": response.context.current_revision.to_hex(),
        "eligibilityGeneration": response.context.eligibility_generation,
        "stale": response.context.stale,
        "exhaustive": response.exhaustive,
        "truncated": response.truncated,
        "hits": hits,
        "outOfScopeDropped": dropped,
    }))
}

/// Keep only hits whose every referenced record is current and in `scope`.
fn verified_hits(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    candidates: &[mneme_recall::Candidate],
) -> Result<(Vec<serde_json::Value>, usize), String> {
    let mut hits = Vec::with_capacity(candidates.len());
    let mut dropped = 0_usize;
    for candidate in candidates {
        if hit_in_scope(workspace, scope, candidate)? {
            hits.push(hit_json(candidate));
        } else {
            dropped = dropped.saturating_add(1);
        }
    }
    Ok((hits, dropped))
}

fn hit_in_scope(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    candidate: &mneme_recall::Candidate,
) -> Result<bool, String> {
    let referenced = [
        candidate.entity,
        candidate.source,
        candidate.assertion,
        candidate.episode,
    ];
    let mut any = false;
    for record_id in referenced.into_iter().flatten() {
        any = true;
        let record = workspace
            .current_record(record_id)
            .map_err(|error| format!("verify recall hit: {error}"))?;
        if record.is_none_or(|record| &record.scope != scope) {
            return Ok(false);
        }
    }
    Ok(any)
}

fn hit_json(candidate: &mneme_recall::Candidate) -> serde_json::Value {
    let hex = |id: Option<mneme_core::RecordId>| id.map(mneme_core::RecordId::to_hex);
    serde_json::json!({
        "id": candidate.id,
        "contentKind": candidate.content_kind.name(),
        "fieldPath": candidate.field_path,
        "text": candidate.text,
        "textTruncated": candidate.text_truncated,
        "score": candidate.score,
        "entity": hex(candidate.entity),
        "source": hex(candidate.source),
        "assertion": hex(candidate.assertion),
        "episode": hex(candidate.episode),
    })
}

fn valid_relation(relation: Option<&str>) -> Result<&str, String> {
    let relation = relation.ok_or_else(|| "missing relation".to_owned())?;
    let valid = !relation.is_empty()
        && relation.len() <= MAX_RELATION_BYTES
        && relation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if !valid {
        return Err(format!("invalid relation name {relation:?}"));
    }
    Ok(relation)
}

fn query_datalog(
    relay: &super::Relay,
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<serde_json::Value, String> {
    let root = relay.workspace()?;
    let relation = valid_relation(request.relation.as_deref())?;
    let rules = request
        .rules_json
        .as_ref()
        .ok_or_else(|| "missing rulesJson".to_owned())?;
    let encoded =
        serde_json::to_vec(rules).map_err(|error| format!("encode rulesJson: {error}"))?;
    if encoded.len() > MAX_RULES_BYTES {
        return Err(format!("rulesJson exceeds {MAX_RULES_BYTES} bytes"));
    }
    let limit = bounded(request.limit, DEFAULT_QUERY_ROWS, MAX_QUERY_ROWS, "limit")?;
    let max_work = bounded(request.max_work, DEFAULT_MAX_WORK, MAX_MAX_WORK, "maxWork")?;
    let max_rows = bounded(
        request.max_rows,
        DEFAULT_RESULT_ROWS,
        MAX_RESULT_ROWS,
        "maxRows",
    )?;
    let timeout_ms = bounded(
        request.timeout_ms,
        DEFAULT_QUERY_TIMEOUT_MS,
        MAX_QUERY_TIMEOUT_MS,
        "timeoutMs",
    )?;
    let revision = request
        .revision
        .as_deref()
        .map(parse_revision)
        .transpose()?;
    let staging = tempfile::tempdir().map_err(|error| format!("rules staging: {error}"))?;
    let rules_path = staging.path().join("rules.json");
    std::fs::write(&rules_path, &encoded).map_err(|error| format!("stage rules: {error}"))?;
    let mut args = os_args(&["memory", "query"]);
    args.push(root.as_os_str().to_owned());
    args.extend(os_args(&["--scope", &scope.to_string(), "--rules"]));
    args.push(rules_path.as_os_str().to_owned());
    args.extend(os_args(&[
        "--relation",
        relation,
        "--actor",
        RELAY_ACTOR,
        "--limit",
        &limit.to_string(),
        "--max-work",
        &max_work.to_string(),
        "--max-result-rows",
        &max_rows.to_string(),
        "--max-time-ms",
        &timeout_ms.to_string(),
    ]));
    if let Some(revision) = revision {
        args.extend(os_args(&["--at", &revision.to_hex()]));
    }
    let mut result = super::child::run_json(&args, child_bounds(timeout_ms))
        .map_err(|diagnostic| format!("query-datalog: {diagnostic}"))?;
    if result.get("relation").and_then(serde_json::Value::as_str) != Some(relation) {
        return Err("datalog child answered a different relation".to_owned());
    }
    sort_rows(&mut result, count_bound(limit, "limit")?)?;
    Ok(serde_json::json!({ "scope": scope.to_string(), "query": result }))
}

/// Order rows by their encoded values so every peer sees the same sequence,
/// and refuse a child answer that returned more rows than were asked for.
fn sort_rows(result: &mut serde_json::Value, limit: usize) -> Result<(), String> {
    let rows = result
        .get_mut("rows")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| "datalog child answer has no rows".to_owned())?;
    if rows.len() > limit {
        return Err(format!(
            "datalog child returned {} rows, above the limit {limit}",
            rows.len()
        ));
    }
    rows.sort_by_cached_key(|row| row.get("values").map(ToString::to_string));
    Ok(())
}

fn child_bounds(timeout_ms: u64) -> super::child::ChildBounds {
    super::child::ChildBounds {
        timeout: std::time::Duration::from_millis(
            timeout_ms.saturating_add(CHILD_STARTUP_SLACK_MS),
        ),
        max_stdout_bytes: MAX_CHILD_OUTPUT_BYTES,
    }
}

fn os_args(texts: &[&str]) -> Vec<std::ffi::OsString> {
    texts.iter().map(std::ffi::OsString::from).collect()
}

fn dispatch_curator(
    relay: &super::Relay,
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<serde_json::Value, String> {
    let root = relay.workspace()?;
    let timeout_ms = bounded(
        request.timeout_ms,
        DEFAULT_CURATOR_TIMEOUT_MS,
        MAX_CURATOR_TIMEOUT_MS,
        "timeoutMs",
    )?;
    let scope_text = scope.to_string();
    let base = current_revision(root)?;
    if relay.store.load_state()?.curated(&scope_text) == Some(base.as_str()) {
        return Ok(serde_json::json!({
            "scope": scope_text,
            "baseRevision": base,
            "revision": base,
            "skipped": true,
            "candidates": 0,
        }));
    }
    let mut args = os_args(&["memory", "discover-relations"]);
    args.push(root.as_os_str().to_owned());
    args.extend(os_args(&[
        "--scope",
        &scope_text,
        "--actor",
        CURATOR_ACTOR,
        "--expected-base",
        &base,
    ]));
    let report = match super::child::run_json(&args, child_bounds(timeout_ms)) {
        Ok(report) => report,
        Err(diagnostic) => {
            let now = current_revision(root)?;
            if now != base {
                return Err(format!(
                    "dispatch-curator: workspace moved from {base} to {now} during curation; nothing was recorded, dispatch again"
                ));
            }
            return Err(format!("dispatch-curator: {diagnostic}"));
        }
    };
    let revision = pinned_curation(&report, &scope_text, &base)?;
    let new_entities = count(&report, "newEntities")?;
    let new_relations = count(&report, "newRelations")?;
    let mut state = relay.store.load_state()?;
    state.set_curated(scope_text.clone(), revision.clone())?;
    relay.store.save_state(&state)?;
    Ok(serde_json::json!({
        "scope": scope_text,
        "baseRevision": base,
        "revision": revision,
        "skipped": false,
        "committed": report.get("committed").and_then(serde_json::Value::as_bool).unwrap_or(false),
        "candidates": new_entities.saturating_add(new_relations),
        "newEntities": new_entities,
        "newRelations": new_relations,
    }))
}

fn current_revision(root: &std::path::Path) -> Result<String, String> {
    Ok(open_workspace(root)?
        .current_revision()
        .map_err(|error| format!("workspace revision: {error}"))?
        .to_hex())
}

/// The child's post-curation revision, refused unless the child curated
/// exactly `scope` from exactly the `base` the relay pinned.
fn pinned_curation(report: &serde_json::Value, scope: &str, base: &str) -> Result<String, String> {
    let text = |field: &str| {
        report
            .get(field)
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("curator report has no {field}"))
    };
    if text("scope")? != scope {
        return Err(format!(
            "curator report names scope {:?}, not {scope}",
            text("scope")?
        ));
    }
    if text("baseRevision")? != base {
        return Err(format!(
            "curator report started from {}, not the pinned base {base}",
            text("baseRevision")?
        ));
    }
    let revision = text("revision")?;
    parse_revision(revision)?;
    Ok(revision.to_owned())
}

fn count(report: &serde_json::Value, field: &str) -> Result<u64, String> {
    report
        .get(field)
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| format!("curator report has no {field} count"))
}

fn put_barrier(
    relay: &super::Relay,
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<serde_json::Value, String> {
    let head = super::state::ScopeHead {
        scope: scope.to_string(),
        eligibility_generation: request
            .eligibility_generation
            .ok_or_else(|| "missing eligibilityGeneration".to_owned())?,
        head_digest: request
            .head_digest
            .clone()
            .ok_or_else(|| "missing headDigest".to_owned())?,
    }
    .canonical()?;
    if let Some(ancestry) = &request.ancestry {
        ancestry.validate()?;
    }
    let mut state = relay.store.load_state()?;
    let change = state.advance_barrier(super::state::BarrierWrite {
        head: head.clone(),
        lineage: request.lineage.clone(),
        ancestry: request.ancestry.clone(),
    })?;
    let advanced = change == super::state::BarrierChange::Advanced;
    if advanced {
        relay.store.save_state(&state)?;
    }
    Ok(serde_json::json!({
        "scope": head.scope,
        "eligibilityGeneration": head.eligibility_generation,
        "headDigest": head.head_digest,
        "lineageTreeSize": request.lineage.as_ref().map(|lineage| lineage.tree_size),
        "advanced": advanced,
    }))
}

fn get_barrier(
    relay: &super::Relay,
    scope: &mneme_core::ScopeId,
) -> Result<serde_json::Value, String> {
    let state = relay.store.load_state()?;
    let scope_text = scope.to_string();
    Ok(serde_json::json!({
        "scope": scope_text,
        "barrier": state.barrier(&scope_text),
    }))
}

/// Send one query RPC request and return its admitted result as a report.
pub(crate) fn call(
    socket: &std::path::Path,
    request: &QueryRequest,
) -> Result<serde_json::Value, crate::CliError> {
    let response: QueryResponse = super::exchange_line(socket, request)?;
    if response.schema != QUERY_SCHEMA {
        return Err(crate::CliError::Message(format!(
            "unexpected aspen response schema {:?}",
            response.schema
        )));
    }
    if response.decision != "admitted" {
        return Err(crate::CliError::Message(format!(
            "aspen refused {}: {}",
            request.op,
            response.detail.as_deref().unwrap_or("no detail")
        )));
    }
    Ok(serde_json::json!({
        "schema": QUERY_SCHEMA,
        "socket": socket.display().to_string(),
        "op": request.op,
        "decision": response.decision,
        "result": response.result,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curation_is_accepted_only_from_the_pinned_scope_and_base() {
        let base = "1".repeat(32);
        let after = "2".repeat(32);
        let report = |scope: &str, from: &str| serde_json::json!({ "scope": scope, "baseRevision": from, "revision": after });
        assert_eq!(
            pinned_curation(&report("project:lab", &base), "project:lab", &base),
            Ok(after.clone())
        );
        assert!(pinned_curation(&report("project:other", &base), "project:lab", &base).is_err());
        assert!(pinned_curation(&report("project:lab", &after), "project:lab", &base).is_err());
    }
}
