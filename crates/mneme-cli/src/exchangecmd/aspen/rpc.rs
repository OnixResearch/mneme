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
/// Record-count threshold above which `recall-lexical` uses bounded SQLite
/// metadata recall instead of loading a full workspace snapshot.
const INDEXED_RECALL_RECORD_THRESHOLD: usize = 50_000;
/// Maximum metadata rows scanned per table in indexed lexical recall.
const MAX_INDEXED_SCAN_ROWS: usize = 65_536;
/// Maximum unique query tokens considered in indexed lexical recall.
const MAX_QUERY_TOKENS: usize = 32;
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
const OPERATION_FIELDS: [(&str, &[&str]); 6] = [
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
    (
        "provenance-check",
        &["existingTier", "candidateTier", "nonClaims"],
    ),
];

/// One query RPC request.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct QueryRequest {
    pub(crate) schema: String,
    pub(crate) op: String,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(crate) authority_refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) scope: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) limit: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_bytes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) revision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rules_json: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) relation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_work: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_rows: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) eligibility_generation: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) head_digest: Option<String>,
    /// A published barrier head's history lineage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) lineage: Option<super::lineage::TreeHead>,
    /// The proof that a published barrier descends from the recorded one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) ancestry: Option<super::lineage::Ancestry>,
    /// Optional existing Rising-Tide provenance tier for `provenance-check`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) existing_tier: Option<String>,
    /// Candidate Rising-Tide provenance tier for `provenance-check`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) candidate_tier: Option<String>,
    /// Explicit non-claims required by `provenance-check`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) non_claims: Option<Vec<String>>,
}

impl QueryRequest {
    /// A request for `op` on `scope` (owned by the request) under
    /// `authority_refs`.
    pub(crate) fn new(op: &str, scope: String, authority_refs: &[String]) -> Self {
        Self {
            schema: QUERY_SCHEMA.to_owned(),
            op: op.to_owned(),
            authority_refs: authority_refs.to_vec(),
            scope: Some(scope),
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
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
    let scope = admit_request(relay, peer_uid, request, keys)?;
    match request.op.as_str() {
        "recall-lexical" => recall(relay, &scope, request),
        "query-datalog" => query_datalog(relay, &scope, request),
        "dispatch-curator" => dispatch_curator(relay, &scope, request),
        "put-barrier" => put_barrier(relay, &scope, request),
        "get-barrier" => get_barrier(relay, &scope),
        "provenance-check" => check_provenance(&scope, request),
        other => Err(format!("unknown query operation {other:?}")),
    }
}

/// Admit one request: a known operation, authority over its scope, and only
/// the fields that operation reads. Returns the request's canonical scope.
fn admit_request(
    relay: &super::Relay,
    peer_uid: Option<u32>,
    request: &QueryRequest,
    keys: &std::collections::BTreeSet<String>,
) -> Result<mneme_core::ScopeId, String> {
    if request.schema != QUERY_SCHEMA {
        return Err(format!("unsupported schema {:?}", request.schema));
    }
    let (_, fields) = OPERATION_FIELDS
        .iter()
        .find(|(operation, _)| *operation == request.op)
        .ok_or_else(|| format!("unknown query operation {:?}", request.op))?;
    let auth_op = if request.op == "provenance-check" {
        "recall-lexical"
    } else {
        request.op.as_str()
    };
    let access = relay
        .policy
        .authorize(peer_uid, &request.authority_refs, auth_op)?;
    let scope = requested_scope(request)?;
    access.require(&scope.to_string())?;
    only_fields(&request.op, keys, fields)?;
    Ok(scope)
}

/// The request's scope, parsed.
fn requested_scope(request: &QueryRequest) -> Result<mneme_core::ScopeId, String> {
    let text = request
        .scope
        .as_deref()
        .ok_or_else(|| "missing scope".to_owned())?;
    crate::parse_scope_id(text).map_err(|error| error.to_string())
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
    let RecallPlan {
        mut workspace,
        recall_request,
        query,
        budget,
        requested_revision,
        status,
    } = prepare_recall(root, scope, request)?;
    if status.record_count > INDEXED_RECALL_RECORD_THRESHOLD {
        return indexed_lexical_recall(
            &workspace,
            scope,
            query,
            requested_revision,
            &status,
            budget,
        );
    }
    let response = match mneme_recall::Service::new(&mut workspace).recall(recall_request) {
        Ok(response) => response,
        Err(error) if is_history_bound_error(&error.to_string()) => {
            return indexed_lexical_recall(
                &workspace,
                scope,
                query,
                requested_revision,
                &status,
                budget,
            );
        }
        Err(error) => return Err(format!("recall: {error}")),
    };
    let (hits, dropped) = verified_hits(&workspace, scope, &response.candidates)?;
    Ok(recall_report(scope, query, &response, hits, dropped))
}

/// The recall read the relay is about to run: the workspace it opens, the
/// request, and the trimmed query text.
struct RecallPlan<'a> {
    workspace: mneme_store::Workspace,
    recall_request: mneme_recall::Request,
    query: &'a str,
    budget: RecallBudget,
    requested_revision: mneme_core::WorkspaceRevisionId,
    status: mneme_store::WorkspaceStatus,
}

/// The workspace, request, and trimmed query of one recall read.
fn prepare_recall<'a>(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    request: &'a QueryRequest,
) -> Result<RecallPlan<'a>, String> {
    let query = request.query.as_deref().unwrap_or_default().trim();
    if query.is_empty() || query.len() > MAX_QUERY_BYTES {
        return Err(format!(
            "query must be non-empty and at most {MAX_QUERY_BYTES} bytes"
        ));
    }
    let budget = recall_bounds(request)?;
    let workspace = open_workspace(root)?;
    let status = workspace
        .status()
        .map_err(|error| format!("workspace status: {error}"))?;
    let requested_revision = request_revision(&workspace, request)?;
    let recall_request = recall_call(scope, requested_revision, query, budget)?;
    Ok(RecallPlan {
        workspace,
        recall_request,
        query,
        budget,
        requested_revision,
        status,
    })
}

/// One recall request's budget, bounded in items and context bytes.
#[derive(Clone, Copy)]
struct RecallBudget {
    max_items: usize,
    max_context_bytes: usize,
}

/// The recall request for `query` at `revision`.
fn recall_call(
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    query: &str,
    budget: RecallBudget,
) -> Result<mneme_recall::Request, String> {
    let at = crate::now_timestamp().map_err(|error| error.to_string())?;
    let mut recall_request =
        mneme_recall::Request::lexical(RELAY_ACTOR, scope.clone(), revision, at, query);
    recall_request.max_items = budget.max_items;
    recall_request.max_context_bytes = budget.max_context_bytes;
    recall_request.max_quote_bytes = budget.max_context_bytes.min(MAX_QUOTE_BYTES);
    recall_request.max_time_ms = RECALL_TIME_MS;
    Ok(recall_request)
}

fn is_history_bound_error(detail: &str) -> bool {
    detail.contains("retained workspace history exceeds")
        || detail.contains("admitted revision bound")
}

/// One scored candidate collected during bounded SQLite metadata recall.
struct IndexedHit {
    id: String,
    content_kind: &'static str,
    field_path: &'static str,
    text: String,
    score: u64,
    entity: Option<String>,
    source: Option<String>,
}

/// Bounded read-only SQLite metadata lexical recall over `query_entities` and
/// `query_documents` in `scope`, avoiding `Workspace::snapshot()`.
fn indexed_lexical_recall(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &str,
    requested_revision: mneme_core::WorkspaceRevisionId,
    status: &mneme_store::WorkspaceStatus,
    budget: RecallBudget,
) -> Result<serde_json::Value, String> {
    let phrase_lower = query.to_lowercase();
    let tokens = extract_query_tokens(&phrase_lower);
    let mut matches = Vec::new();
    let entity_capped =
        scan_indexed_entities(workspace, scope, &phrase_lower, &tokens, &mut matches)?;
    let doc_capped =
        scan_indexed_documents(workspace, scope, &phrase_lower, &tokens, &mut matches)?;
    let (hits, budget_truncated) = finalize_indexed_hits(matches, budget);
    let exhaustive = !entity_capped && !doc_capped;
    let truncated = budget_truncated || !exhaustive;
    Ok(serde_json::json!({
        "scope": scope.to_string(),
        "query": query,
        "status": if truncated { "partial" } else { "complete" },
        "requestedRevision": requested_revision.to_hex(),
        "servedRevision": status.revision.to_hex(),
        "currentRevision": status.revision.to_hex(),
        "eligibilityGeneration": status.eligibility_generation,
        "stale": requested_revision != status.revision,
        "exhaustive": exhaustive,
        "truncated": truncated,
        "hits": hits,
        "outOfScopeDropped": 0,
        "indexedFallback": true,
    }))
}

fn extract_query_tokens(query_lower: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for raw in query_lower.split(|ch: char| !ch.is_alphanumeric()) {
        if raw.is_empty() {
            continue;
        }
        if !tokens.iter().any(|existing| existing == raw) {
            tokens.push(raw.to_owned());
            if tokens.len() >= MAX_QUERY_TOKENS {
                break;
            }
        }
    }
    if tokens.is_empty() && !query_lower.is_empty() {
        tokens.push(query_lower.to_owned());
    }
    tokens
}

fn score_indexed_text(haystack: &str, phrase_lower: &str, tokens: &[String]) -> u64 {
    if tokens.is_empty() {
        return 0;
    }
    let lower = haystack.to_lowercase();
    let matched = tokens
        .iter()
        .filter(|token| lower.contains(token.as_str()))
        .count();
    if matched == 0 {
        return 0;
    }
    let phrase_bonus: u64 = if lower.contains(phrase_lower) {
        1_000
    } else {
        0
    };
    let total = u64::try_from(tokens.len()).unwrap_or(1).max(1);
    let matched_u64 = u64::try_from(matched).unwrap_or(u64::MAX);
    phrase_bonus.saturating_add(matched_u64.saturating_mul(1_000) / total)
}

fn scan_indexed_entities(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    phrase_lower: &str,
    tokens: &[String],
    out: &mut Vec<IndexedHit>,
) -> Result<bool, String> {
    let mut scanned = 0_usize;
    let mut query = mneme_store::EntityQuery {
        scope: Some(scope.clone()),
        entity_type: None,
        external_id: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    loop {
        let page = workspace
            .query_entities(&query)
            .map_err(|error| format!("indexed entity recall: {error}"))?;
        for entity in page.items {
            if scanned >= MAX_INDEXED_SCAN_ROWS {
                return Ok(true);
            }
            scanned = scanned.saturating_add(1);
            let searchable = match entity.external_id.as_deref() {
                Some(ext) => format!("{} {} {}", entity.label, ext, entity.entity_type),
                None => format!("{} {}", entity.label, entity.entity_type),
            };
            let score = score_indexed_text(&searchable, phrase_lower, tokens);
            if score > 0 {
                let hex = entity.record_id.to_hex();
                let text = match entity.external_id.as_deref() {
                    Some(ext) => format!("{} ({ext})", entity.label),
                    None => entity.label,
                };
                out.push(IndexedHit {
                    id: format!("entity:{hex}"),
                    content_kind: "entity",
                    field_path: "label",
                    text,
                    score,
                    entity: Some(hex),
                    source: None,
                });
            }
        }
        if !page.has_more {
            return Ok(false);
        }
        if scanned >= MAX_INDEXED_SCAN_ROWS {
            return Ok(true);
        }
        query.after = page.next_after;
    }
}

fn scan_indexed_documents(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    phrase_lower: &str,
    tokens: &[String],
    out: &mut Vec<IndexedHit>,
) -> Result<bool, String> {
    let mut scanned = 0_usize;
    let mut query = mneme_store::DocumentQuery {
        scope: Some(scope.clone()),
        path: None,
        after: None,
        limit: Some(mneme_store::MAX_METADATA_PAGE_SIZE),
    };
    loop {
        let page = workspace
            .query_documents(&query)
            .map_err(|error| format!("indexed document recall: {error}"))?;
        for doc in page.items {
            if scanned >= MAX_INDEXED_SCAN_ROWS {
                return Ok(true);
            }
            scanned = scanned.saturating_add(1);
            let searchable = match doc.path.as_deref() {
                Some(path) => format!("{} {path}", doc.title),
                None => doc.title.clone(),
            };
            let score = score_indexed_text(&searchable, phrase_lower, tokens);
            if score > 0 {
                let hex = doc.record_id.to_hex();
                let text = match doc.path.as_deref() {
                    Some(path) if !doc.title.is_empty() => format!("{} ({path})", doc.title),
                    Some(path) => path.to_owned(),
                    None => doc.title,
                };
                out.push(IndexedHit {
                    id: format!("document:{hex}"),
                    content_kind: "document",
                    field_path: "title",
                    text,
                    score,
                    entity: None,
                    source: doc.source_revision_id.map(mneme_core::RecordId::to_hex),
                });
            }
        }
        if !page.has_more {
            return Ok(false);
        }
        if scanned >= MAX_INDEXED_SCAN_ROWS {
            return Ok(true);
        }
        query.after = page.next_after;
    }
}

fn truncate_utf8(text: &str, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text.to_owned(), false);
    }
    let mut end = 0_usize;
    for (idx, ch) in text.char_indices() {
        let next = idx.saturating_add(ch.len_utf8());
        if next > max_bytes {
            break;
        }
        end = next;
    }
    (text.get(..end).unwrap_or_default().to_owned(), true)
}

fn finalize_indexed_hits(
    mut matches: Vec<IndexedHit>,
    budget: RecallBudget,
) -> (Vec<serde_json::Value>, bool) {
    matches.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.id.cmp(&right.id))
    });
    let max_quote = budget.max_context_bytes.min(MAX_QUOTE_BYTES);
    let mut remaining_bytes = budget.max_context_bytes;
    let mut hits = Vec::with_capacity(matches.len().min(budget.max_items));
    let mut truncated = false;
    for candidate in matches {
        if hits.len() >= budget.max_items || remaining_bytes == 0 {
            truncated = true;
            break;
        }
        let allowed = max_quote.min(remaining_bytes);
        let (text, text_truncated) = truncate_utf8(&candidate.text, allowed);
        if text.is_empty() && !candidate.text.is_empty() {
            truncated = true;
            break;
        }
        remaining_bytes = remaining_bytes.saturating_sub(text.len());
        if text_truncated {
            truncated = true;
        }
        hits.push(serde_json::json!({
            "id": candidate.id,
            "contentKind": candidate.content_kind,
            "fieldPath": candidate.field_path,
            "text": text,
            "textTruncated": text_truncated,
            "score": candidate.score,
            "entity": candidate.entity,
            "source": candidate.source,
            "assertion": serde_json::Value::Null,
            "episode": serde_json::Value::Null,
        }));
    }
    (hits, truncated)
}

/// The validated recall bounds, as item and byte counts.
fn recall_bounds(request: &QueryRequest) -> Result<RecallBudget, String> {
    let max_items = bounded(
        request.limit,
        DEFAULT_RECALL_ITEMS,
        MAX_RECALL_ITEMS,
        "limit",
    )?;
    let max_context_bytes = bounded(
        request.max_bytes,
        DEFAULT_RECALL_BYTES,
        MAX_RECALL_BYTES,
        "maxBytes",
    )?;
    Ok(RecallBudget {
        max_items: count_bound(max_items, "limit")?,
        max_context_bytes: count_bound(max_context_bytes, "maxBytes")?,
    })
}

/// The revision the request pins, or the workspace's current one.
fn request_revision(
    workspace: &mneme_store::Workspace,
    request: &QueryRequest,
) -> Result<mneme_core::WorkspaceRevisionId, String> {
    match request.revision.as_deref() {
        Some(text) => parse_revision(text),
        None => workspace
            .current_revision()
            .map_err(|error| format!("workspace revision: {error}")),
    }
}

/// The recall receipt: what was asked, what was served, and the kept hits.
fn recall_report(
    scope: &mneme_core::ScopeId,
    query: &str,
    response: &mneme_recall::Response,
    hits: Vec<serde_json::Value>,
    dropped: usize,
) -> serde_json::Value {
    serde_json::json!({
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
    })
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
    let mut is_any = false;
    for record_id in referenced.into_iter().flatten() {
        is_any = true;
        let record = workspace
            .current_record(record_id)
            .map_err(|error| format!("verify recall hit: {error}"))?;
        if record.is_none_or(|record| &record.scope != scope) {
            return Ok(false);
        }
    }
    Ok(is_any)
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
    let is_valid = !relation.is_empty()
        && relation.len() <= MAX_RELATION_BYTES
        && relation
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'));
    if !is_valid {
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
    let encoded = encoded_rules(request.rules_json.as_ref())?;
    debug_assert!(encoded.len() <= MAX_RULES_BYTES);
    let bounds = datalog_bounds(request)?;
    let revision = request
        .revision
        .as_deref()
        .map(parse_revision)
        .transpose()?;
    let (_staging, args) = datalog_args(
        root,
        scope,
        &encoded,
        DatalogQuery {
            relation,
            bounds,
            revision: revision.as_ref(),
        },
    )?;
    let mut result = super::child::run_json(&args, child_bounds(bounds.timeout_ms))
        .map_err(|diagnostic| format!("query-datalog: {diagnostic}"))?;
    check_datalog_answer(&mut result, relation, bounds)?;
    debug_assert_eq!(
        result.get("relation").and_then(serde_json::Value::as_str),
        Some(relation)
    );
    Ok(serde_json::json!({ "scope": scope.to_string(), "query": result }))
}

/// The rules document as bytes, refused when missing or above its size bound.
fn encoded_rules(rules: Option<&serde_json::Value>) -> Result<Vec<u8>, String> {
    let rules = rules.ok_or_else(|| "missing rulesJson".to_owned())?;
    let encoded =
        serde_json::to_vec(rules).map_err(|error| format!("encode rulesJson: {error}"))?;
    if encoded.len() > MAX_RULES_BYTES {
        return Err(format!("rulesJson exceeds {MAX_RULES_BYTES} bytes"));
    }
    Ok(encoded)
}

/// The validated bounds of one datalog child run.
#[derive(Clone, Copy)]
struct DatalogBounds {
    max_query_rows: u32,
    max_work: u64,
    max_result_rows: u32,
    timeout_ms: u64,
}

/// The validated datalog query and work bounds.
fn datalog_query_bounds(request: &QueryRequest) -> Result<(u32, u64), String> {
    let max_query_rows = bounded(request.limit, DEFAULT_QUERY_ROWS, MAX_QUERY_ROWS, "limit")?;
    let max_work = bounded(request.max_work, DEFAULT_MAX_WORK, MAX_MAX_WORK, "maxWork")?;
    Ok((max_query_rows, max_work))
}

/// The validated datalog result and time bounds.
fn datalog_result_bounds(request: &QueryRequest) -> Result<(u32, u64), String> {
    let max_result_rows = bounded(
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
    Ok((max_result_rows, timeout_ms))
}

/// The validated datalog bounds, each defaulted and refused above its maximum.
fn datalog_bounds(request: &QueryRequest) -> Result<DatalogBounds, String> {
    let (max_query_rows, max_work) = datalog_query_bounds(request)?;
    let (max_result_rows, timeout_ms) = datalog_result_bounds(request)?;
    Ok(DatalogBounds {
        max_query_rows,
        max_work,
        max_result_rows,
        timeout_ms,
    })
}

/// Stage the rules document for one child run, naming its file `rules.json`.
fn stage_rules(encoded: &[u8]) -> Result<tempfile::TempDir, String> {
    let staging = tempfile::tempdir().map_err(|error| format!("rules staging: {error}"))?;
    let rules_path = staging.path().join("rules.json");
    std::fs::write(&rules_path, encoded).map_err(|error| format!("stage rules: {error}"))?;
    Ok(staging)
}

/// The bounded size and time flags of one datalog child run.
fn datalog_limit_flags(bounds: DatalogBounds) -> Vec<std::ffi::OsString> {
    [
        "--limit".to_owned(),
        bounds.max_query_rows.to_string(),
        "--max-work".to_owned(),
        bounds.max_work.to_string(),
        "--max-result-rows".to_owned(),
        bounds.max_result_rows.to_string(),
        "--max-time-ms".to_owned(),
        bounds.timeout_ms.to_string(),
    ]
    .into_iter()
    .map(std::ffi::OsString::from)
    .collect()
}

/// What one datalog child evaluates: the relation, its bounds, and the
/// pinned revision, if any.
#[derive(Clone, Copy)]
struct DatalogQuery<'a> {
    relation: &'a str,
    bounds: DatalogBounds,
    revision: Option<&'a mneme_core::WorkspaceRevisionId>,
}

/// Stage the rules and build the `memory query` child arguments; the caller
/// holds the staging directory until the child has run.
fn datalog_args(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    encoded: &[u8],
    DatalogQuery {
        relation,
        bounds,
        revision,
    }: DatalogQuery<'_>,
) -> Result<(tempfile::TempDir, Vec<std::ffi::OsString>), String> {
    let staging = stage_rules(encoded)?;
    let mut args = os_args(&["memory", "query"]);
    args.push(root.as_os_str().to_owned());
    args.extend(os_args(&["--scope", &scope.to_string(), "--rules"]));
    args.push(staging.path().join("rules.json").into_os_string());
    args.extend(os_args(&["--relation", relation, "--actor", RELAY_ACTOR]));
    args.extend(datalog_limit_flags(bounds));
    if let Some(revision) = revision {
        args.extend(os_args(&["--at", &revision.to_hex()]));
    }
    Ok((staging, args))
}

/// Refuse an answer for another relation or above the row bound, then order
/// its rows so every peer sees the same sequence.
fn check_datalog_answer(
    result: &mut serde_json::Value,
    relation: &str,
    bounds: DatalogBounds,
) -> Result<(), String> {
    if result.get("relation").and_then(serde_json::Value::as_str) != Some(relation) {
        return Err("datalog child answered a different relation".to_owned());
    }
    sort_rows(result, count_bound(bounds.max_query_rows, "limit")?)
}

/// Order rows by their encoded values so every peer sees the same sequence,
/// and refuse a child answer that returned more rows than were asked for.
fn sort_rows(result: &mut serde_json::Value, max_rows: usize) -> Result<(), String> {
    let rows = result
        .get_mut("rows")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| "datalog child answer has no rows".to_owned())?;
    if rows.len() > max_rows {
        return Err(format!(
            "datalog child returned {} rows, above the limit {max_rows}",
            rows.len()
        ));
    }
    rows.sort_by_cached_key(|row| row.get("values").map(ToString::to_string));
    Ok(())
}

fn child_bounds(timeout_ms: u64) -> super::child::Bounds {
    super::child::Bounds {
        timeout: std::time::Duration::from_millis(
            timeout_ms.saturating_add(CHILD_STARTUP_SLACK_MS),
        ),
        max_stdout_bytes: MAX_CHILD_OUTPUT_BYTES,
    }
}

fn os_args(texts: &[&str]) -> Vec<std::ffi::OsString> {
    texts.iter().map(std::ffi::OsString::from).collect()
}

/// The scope and base revision one curation is pinned to; named fields keep
/// the two from being swapped.
#[derive(Clone, Copy)]
struct CurationPin<'a> {
    scope: &'a str,
    base: &'a str,
}

fn dispatch_curator(
    relay: &super::Relay,
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<serde_json::Value, String> {
    let root = relay.workspace()?;
    let timeout_ms = curator_timeout(request)?;
    let scope_text = scope.to_string();
    let base = current_revision(root)?;
    let pin = CurationPin {
        scope: &scope_text,
        base: &base,
    };
    if relay.store.load_state()?.curated(pin.scope) == Some(pin.base) {
        return Ok(skipped_curation(pin));
    }
    let report = curate(root, pin, timeout_ms)?;
    let revision = pinned_curation(&report, scope, pin.base)?;
    let counts = curation_counts(&report)?;
    commit_curation(&relay.store, scope, &revision)?;
    Ok(curation_report(pin, &revision, &report, counts))
}

/// The curator child's time budget in milliseconds.
fn curator_timeout(request: &QueryRequest) -> Result<u64, String> {
    bounded(
        request.timeout_ms,
        DEFAULT_CURATOR_TIMEOUT_MS,
        MAX_CURATOR_TIMEOUT_MS,
        "timeoutMs",
    )
}

/// Run the curator child and return its report, or refuse when the workspace
/// moved under it.
fn curate(
    root: &std::path::Path,
    pin: CurationPin<'_>,
    timeout_ms: u64,
) -> Result<serde_json::Value, String> {
    let args = curator_args(root, pin);
    match super::child::run_json(&args, child_bounds(timeout_ms)) {
        Ok(report) => Ok(report),
        Err(diagnostic) => {
            let now = current_revision(root)?;
            if now != pin.base {
                return Err(format!(
                    "dispatch-curator: workspace moved from {} to {now} during curation; nothing was recorded, dispatch again",
                    pin.base
                ));
            }
            Err(format!("dispatch-curator: {diagnostic}"))
        }
    }
}

/// The `memory discover-relations` child arguments for one curation.
fn curator_args(root: &std::path::Path, pin: CurationPin<'_>) -> Vec<std::ffi::OsString> {
    let mut args = os_args(&["memory", "discover-relations"]);
    args.push(root.as_os_str().to_owned());
    args.extend(os_args(&["--scope", pin.scope, "--actor", CURATOR_ACTOR]));
    args.extend(os_args(&["--expected-base", pin.base]));
    args
}

/// The receipt for a scope already curated at the sampled base.
fn skipped_curation(pin: CurationPin<'_>) -> serde_json::Value {
    serde_json::json!({
        "scope": pin.scope,
        "baseRevision": pin.base,
        "revision": pin.base,
        "skipped": true,
        "candidates": 0,
    })
}

/// The receipt for a curation that ran.
fn curation_report(
    pin: CurationPin<'_>,
    revision: &str,
    report: &serde_json::Value,
    counts: (u64, u64),
) -> serde_json::Value {
    serde_json::json!({
        "scope": pin.scope,
        "baseRevision": pin.base,
        "revision": revision,
        "skipped": false,
        "committed": report.get("committed").and_then(serde_json::Value::as_bool).unwrap_or(false),
        "candidates": counts.0.saturating_add(counts.1),
        "newEntities": counts.0,
        "newRelations": counts.1,
    })
}

fn current_revision(root: &std::path::Path) -> Result<String, String> {
    Ok(open_workspace(root)?
        .current_revision()
        .map_err(|error| format!("workspace revision: {error}"))?
        .to_hex())
}

/// The child's post-curation revision, refused unless the child curated
/// exactly `scope` from exactly the `base` the relay pinned.
fn pinned_curation(
    report: &serde_json::Value,
    scope: &mneme_core::ScopeId,
    base: &str,
) -> Result<String, String> {
    if report_text(report, "scope")? != scope.to_string() {
        return Err(format!(
            "curator report names scope {:?}, not {scope}",
            report_text(report, "scope")?
        ));
    }
    if report_text(report, "baseRevision")? != base {
        return Err(format!(
            "curator report started from {}, not the pinned base {base}",
            report_text(report, "baseRevision")?
        ));
    }
    let revision = report_text(report, "revision")?;
    parse_revision(revision)?;
    Ok(revision.to_owned())
}

/// One text field of a curator report, refused when it is absent.
fn report_text<'a>(report: &'a serde_json::Value, field: &str) -> Result<&'a str, String> {
    report
        .get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("curator report has no {field}"))
}

/// The committed counts of one curator report.
fn curation_counts(report: &serde_json::Value) -> Result<(u64, u64), String> {
    Ok((
        count(report, "newEntities")?,
        count(report, "newRelations")?,
    ))
}

/// Record the curated revision for `scope`, saving only when it is accepted.
fn commit_curation(
    store: &super::store::Root,
    scope: &mneme_core::ScopeId,
    revision: &str,
) -> Result<(), String> {
    let mut state = store.load_state()?;
    state.set_curated(scope.clone(), revision.to_owned())?;
    store.save_state(&state)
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
    let head = requested_head(scope, request)?;
    let (requested_generation, requested_digest) =
        (head.eligibility_generation, head.head_digest.clone());
    if let Some(ancestry) = &request.ancestry {
        ancestry.validate()?;
    }
    let mut state = relay.store.load_state()?;
    let change = state.advance_barrier(super::state::BarrierWrite {
        head,
        lineage: request.lineage.clone(),
        ancestry: request.ancestry.clone(),
    })?;
    let is_advanced = change == super::state::BarrierChange::Advanced;
    if is_advanced {
        relay.store.save_state(&state)?;
    }
    // The receipt reports what the relay holds, never what was asked for.
    let committed = state
        .barrier(&scope.to_string())
        .ok_or_else(|| format!("no barrier is recorded for {scope} after the write"))?;
    // Advanced or an exact replay, the committed barrier is the requested
    // head with the requested lineage: a replay with another lineage was
    // refused above, so the receipt can never describe an unstored lineage.
    debug_assert_eq!(
        (committed.eligibility_generation, &committed.head_digest),
        (requested_generation, &requested_digest)
    );
    debug_assert_eq!(committed.lineage, request.lineage);
    Ok(barrier_receipt(committed, is_advanced))
}

/// The barrier receipt: what the relay holds, never what was asked for.
fn barrier_receipt(committed: &super::state::Barrier, is_advanced: bool) -> serde_json::Value {
    serde_json::json!({
        "scope": committed.scope,
        "eligibilityGeneration": committed.eligibility_generation,
        "headDigest": committed.head_digest,
        "lineageTreeSize": committed.lineage.as_ref().map(|lineage| lineage.leaf_count),
        "advanced": is_advanced,
    })
}

/// The barrier head the request asks to record, canonicalized.
fn requested_head(
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<super::state::ScopeHead, String> {
    super::state::ScopeHead {
        scope: scope.to_string(),
        eligibility_generation: request
            .eligibility_generation
            .ok_or_else(|| "missing eligibilityGeneration".to_owned())?,
        head_digest: request
            .head_digest
            .clone()
            .ok_or_else(|| "missing headDigest".to_owned())?,
    }
    .canonical()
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

fn check_provenance(
    scope: &mneme_core::ScopeId,
    request: &QueryRequest,
) -> Result<serde_json::Value, String> {
    let candidate = request
        .candidate_tier
        .as_deref()
        .ok_or_else(|| "missing candidateTier".to_owned())?;
    let non_claims = request.non_claims.as_deref().unwrap_or(&[]);
    let verdict = super::provenance::provenance_check_json(
        request.existing_tier.as_deref(),
        candidate,
        non_claims,
    )?;
    Ok(serde_json::json!({
        "scope": scope.to_string(),
        "provenance": verdict,
    }))
}

/// Send one query RPC request and return its admitted result as a report.
pub(crate) fn call(
    socket: &std::path::Path,
    request: &QueryRequest,
) -> Result<serde_json::Value, crate::CliError> {
    let response: QueryResponse = super::exchange_line(socket, request)?;
    check_response(request, &response)?;
    Ok(serde_json::json!({
        "schema": QUERY_SCHEMA,
        "socket": socket.display().to_string(),
        "op": request.op,
        "decision": response.decision,
        "result": response.result,
    }))
}

/// Refuse a receipt with another schema or a non-admitted decision.
fn check_response(request: &QueryRequest, response: &QueryResponse) -> Result<(), crate::CliError> {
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
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curation_is_accepted_only_from_the_pinned_scope_and_base() -> Result<(), String> {
        let base = "1".repeat(32);
        let after = "2".repeat(32);
        let lab = crate::parse_scope_id("project:lab").map_err(|error| error.to_string())?;
        let report = |scope: &str, from: &str| serde_json::json!({ "scope": scope, "baseRevision": from, "revision": after });
        assert_eq!(
            pinned_curation(&report("project:lab", &base), &lab, &base),
            Ok(after.clone())
        );
        assert!(pinned_curation(&report("project:other", &base), &lab, &base).is_err());
        assert!(pinned_curation(&report("project:lab", &after), &lab, &base).is_err());
        Ok(())
    }

    fn test_entity_draft(
        seed: u8,
        scope: &mneme_core::ScopeId,
        label: &str,
    ) -> mneme_store::RecordDraft {
        let mut payload = std::collections::BTreeMap::new();
        payload.insert(
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("concept"),
        );
        payload.insert(
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label),
        );
        payload.insert(
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary(std::collections::BTreeMap::new()),
        );
        mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: mneme_core::RecordId::from_bytes([seed; 16]),
            revision_id: mneme_core::RevisionId::from_bytes([seed.wrapping_add(10); 16]),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new(payload),
        }
    }

    #[test]
    fn indexed_lexical_recall_returns_scoped_hits_and_respects_bounds() -> Result<(), String> {
        let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut ws = mneme_store::Workspace::create(
            dir.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000_000_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .map_err(|error| error.to_string())?;
        let scope_a = crate::parse_scope_id("project:alpha").map_err(|error| error.to_string())?;
        let scope_b = crate::parse_scope_id("project:beta").map_err(|error| error.to_string())?;
        let base = ws.current_revision().map_err(|error| error.to_string())?;
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "test".to_owned(),
            scope: scope_a.clone(),
            idempotency_key: "seed-alpha".to_owned(),
            records: vec![
                test_entity_draft(1, &scope_a, "Aspen Rising Tide Lattice"),
                test_entity_draft(2, &scope_a, "Aspen Indexed Recall Engine"),
            ],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;
        let base = ws.current_revision().map_err(|error| error.to_string())?;
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "test".to_owned(),
            scope: scope_b.clone(),
            idempotency_key: "seed-beta".to_owned(),
            records: vec![test_entity_draft(3, &scope_b, "Aspen Secret Other Scope")],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map_err(|error| error.to_string())?;
        drop(ws);

        let ro = open_workspace(dir.path())?;
        let status = ro.status().map_err(|error| error.to_string())?;
        let budget = RecallBudget {
            max_items: 4,
            max_context_bytes: 4_096,
        };
        let report = indexed_lexical_recall(
            &ro,
            &scope_a,
            "aspen rising",
            status.revision,
            &status,
            budget,
        )?;
        assert_eq!(report["scope"], "project:alpha");
        assert_eq!(report["indexedFallback"], true);
        assert_eq!(report["outOfScopeDropped"], 0);
        assert_eq!(report["servedRevision"], status.revision.to_hex());
        let hits = report["hits"]
            .as_array()
            .ok_or_else(|| "missing hits array".to_owned())?;
        assert_eq!(hits.len(), 2, "{report}");
        assert_eq!(
            hits[0]["entity"],
            mneme_core::RecordId::from_bytes([1; 16]).to_hex()
        );
        assert!(hits[0]["score"].as_u64() > hits[1]["score"].as_u64());
        assert!(
            hits.iter()
                .all(|hit| hit["entity"] != mneme_core::RecordId::from_bytes([3; 16]).to_hex())
        );
        assert!(is_history_bound_error(
            "workspace: retained workspace history exceeds its admitted revision bound"
        ));
        Ok(())
    }

    #[test]
    fn check_provenance_enforces_rising_tide_rules() -> Result<(), String> {
        let scope = crate::parse_scope_id("project:lab").map_err(|error| error.to_string())?;
        let mut req = QueryRequest::new("provenance-check", scope.to_string(), &[]);
        req.existing_tier = Some("loopback_unit".to_owned());
        req.candidate_tier = Some("fresh_physical_host".to_owned());
        req.non_claims = Some(vec!["staging-only".to_owned()]);
        let ok = check_provenance(&scope, &req)?;
        assert_eq!(ok["scope"], "project:lab");
        assert_eq!(ok["provenance"]["admitted"], true);

        req.existing_tier = Some("world_promotion".to_owned());
        assert!(check_provenance(&scope, &req).is_err());
        Ok(())
    }
}
