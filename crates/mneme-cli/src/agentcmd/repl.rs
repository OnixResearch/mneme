//! Session-scoped, read-only Dynamic Datalog REPL tool over local stdio MCP.
//!
//! Keeps exploratory Datalog rules and derived relations cached across turns
//! within one MCP server process, pinned to one workspace revision and scope,
//! while re-checking `LocalSession` authorization and deletion barriers on
//! every call.

const CONTRACT_VERSION: u64 = 1;
const MAX_SESSIONS: usize = 16;
const DEFAULT_QUERY_LIMIT: usize = 100;

pub(super) const TOOL_NAME: &str = "mneme_datalog_repl";

/// In-memory registry of active Dynamic Datalog REPL sessions for one MCP server.
#[derive(Default)]
pub(super) struct Registry {
    sessions: std::collections::BTreeMap<String, Entry>,
    next_id: u64,
}

struct Entry {
    scope: mneme_core::ScopeId,
    session: mneme_datalog::ReplSession,
}

/// JSON Schema advertised by `tools/list` for `mneme_datalog_repl`.
pub(super) fn tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_NAME,
        "description": "Contract version 1: bounded, deterministic, read-only session-scoped Dynamic Datalog & Egglog REPL pinned to one workspace revision. Supports open, add_rule (including e-graph actions and lattice_merge), retract_rule, query_relation, explain_missing, eclasses, extract, advance, status, and close without mutating committed records.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": {
                    "type": "integer",
                    "enum": [CONTRACT_VERSION],
                    "description": "Typed MCP tool contract version."
                },
                "request_id": {
                    "type": "string",
                    "minLength": 1,
                    "description": "Caller-chosen correlation identifier."
                },
                "scope": {
                    "type": "string",
                    "description": "Authorized class:local scope."
                },
                "action": {
                    "type": "string",
                    "enum": ["open", "add_rule", "retract_rule", "query_relation", "explain_missing", "eclasses", "extract", "advance", "status", "close"],
                    "description": "REPL operation to execute."
                },
                "session_id": {
                    "type": "string",
                    "description": "Active REPL session id (required for all actions except open)."
                },
                "revision": {
                    "type": "string",
                    "description": "Optional canonical lowercase 32-hex workspace revision id to pin on open or step to on advance (defaults to current head)."
                },
                "limits": {
                    "type": "object",
                    "description": "Optional tighter bounds (capped at server defaults).",
                    "properties": {
                        "max_work": { "type": "integer", "minimum": 1 },
                        "max_time_ms": { "type": "integer", "minimum": 1 },
                        "max_result_rows": { "type": "integer", "minimum": 1 },
                        "max_total_work": { "type": "integer", "minimum": 1 },
                        "max_rules": { "type": "integer", "minimum": 1 },
                        "max_total_rows": { "type": "integer", "minimum": 1 }
                    },
                    "additionalProperties": false
                },
                "rule": {
                    "type": "object",
                    "description": "Tagged-JSON Datalog rule object (id, head, body) for add_rule."
                },
                "rule_id": {
                    "type": "string",
                    "description": "Rule id to remove on retract_rule."
                },
                "relation": {
                    "type": "string",
                    "description": "Relation name to query on query_relation or explain on explain_missing."
                },
                "constants": {
                    "type": "array",
                    "description": "Optional positional filter values (null leaves position free) on query_relation."
                },
                "terms": {
                    "type": "array",
                    "description": "Ground term values for the target atom on explain_missing."
                },
                "explain_limits": {
                    "type": "object",
                    "description": "Optional tighter Why-Not traversal bounds on explain_missing.",
                    "properties": {
                        "max_work": { "type": "integer", "minimum": 1 },
                        "max_depth": { "type": "integer", "minimum": 1 },
                        "max_reasons": { "type": "integer", "minimum": 1 }
                    },
                    "additionalProperties": false
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "description": "Maximum rows to return on query_relation (capped at server default)."
                },
                "target": {
                    "description": "Target value or constructor expression string/JSON for extract."
                },
                "stratum": {
                    "type": "string",
                    "enum": ["accepted", "proposed"],
                    "description": "Epistemic stratum for extract (defaults to proposed)."
                },
                "cost_weights": {
                    "type": "object",
                    "description": "Optional constructor -> integer weight map for WeightedCost extraction."
                }
            },
            "required": ["contract_version", "request_id", "scope", "action"],
            "additionalProperties": false
        }
    })
}

/// Handle one `mneme_datalog_repl` MCP tool call.
pub(super) fn call(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    raw: &str,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = match super::typed::raw_arguments(raw) {
        Some(text) => match serde_json::from_str::<super::typed::UniqueJson>(text) {
            Ok(super::typed::UniqueJson(value)) => value,
            Err(_) => {
                return error_result(mneme_api::ApiError::invalid(
                    "mneme_datalog_repl arguments must be valid JSON without duplicate members",
                ));
            }
        },
        None => {
            return error_result(mneme_api::ApiError::invalid(
                "mneme_datalog_repl arguments must be one unambiguous JSON object",
            ));
        }
    };

    match execute_call(session_path, cache, registry, &arguments) {
        Ok(payload) => {
            let text = serde_json::to_string(&payload)
                .map_err(|_| (super::INTERNAL_ERROR, "cannot encode result"))?;
            Ok(super::tool_result(&text, false))
        }
        Err(error) => error_result(error),
    }
}

fn error_result(error: mneme_api::ApiError) -> Result<serde_json::Value, (i64, &'static str)> {
    let value = mneme_api::error_document_for(&error);
    super::report_error_document(&value);
    let text = serde_json::to_string(&mneme_core::encode_document(&value))
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode error result"))?;
    Ok(super::tool_result(&text, true))
}

fn execute_call(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    arguments: &serde_json::Value,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let object = arguments
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("arguments must be a JSON object"))?;

    let allowed = [
        "contract_version",
        "request_id",
        "scope",
        "action",
        "session_id",
        "revision",
        "limits",
        "rule",
        "rule_id",
        "relation",
        "constants",
        "terms",
        "explain_limits",
        "limit",
        "target",
        "stratum",
        "cost_weights",
    ];
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported argument {key}"
            )));
        }
    }

    let version = object
        .get("contract_version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| {
            mneme_api::ApiError::invalid("contract_version must be a non-negative integer")
        })?;
    if version != CONTRACT_VERSION {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::UnsupportedVersion,
            format!(
                "unsupported contract_version {version}; supported version is {CONTRACT_VERSION}"
            ),
        ));
    }

    let request_id = required_non_empty_str(object, "request_id")?;
    let scope_text = required_non_empty_str(object, "scope")?;
    let scope = crate::parse_scope_id(scope_text)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    let action = required_non_empty_str(object, "action")?;

    // Re-read the session file on every call so scope revocations take effect
    // immediately without restarting the MCP server.
    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&scope)?;

    match action {
        "open" => open_session(&local_session, cache, registry, request_id, scope, object),
        "add_rule" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let rule_value = object
                .get("rule")
                .ok_or_else(|| mneme_api::ApiError::invalid("rule is required for add_rule"))?;
            let rule = crate::datalogcmd::parse_rule_json_with_egraph(rule_value)?;
            let entry = authorized_entry_mut(registry, session_id, &scope)?;
            let summary = entry
                .session
                .add_rule(rule)
                .map_err(mneme_api::ApiError::from_datalog)?;
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "add_rule",
                "summary": summary_json(&summary),
            }))
        }
        "retract_rule" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let rule_id = required_non_empty_str(object, "rule_id")?;
            let entry = authorized_entry_mut(registry, session_id, &scope)?;
            let summary = entry
                .session
                .retract_rule(rule_id)
                .map_err(mneme_api::ApiError::from_datalog)?;
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "retract_rule",
                "summary": summary_json(&summary),
            }))
        }
        "query_relation" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let relation = required_non_empty_str(object, "relation")?;
            let constants = parse_constants(object.get("constants"))?;
            let entry = authorized_entry_mut(registry, session_id, &scope)?;
            let max_rows = entry.session.limits().per_step.max_result_rows;
            let rows = query_rows(object.get("limit"), max_rows)?;
            let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
            let mut query = mneme_datalog::Query::all(relation, rows);
            query.constants = constants;
            let result = entry
                .session
                .query_relation(Some(&mut workspace), query)
                .map_err(mneme_api::ApiError::from_datalog)?;
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "query_relation",
                "result": query_json(&result, entry.session.total_work(), entry.session.limits().max_total_work),
            }))
        }
        "explain_missing" => {
            explain_missing_action(&local_session, cache, registry, request_id, &scope, object)
        }
        "eclasses" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let entry = authorized_entry_mut(registry, session_id, &scope)?;
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "eclasses",
                "eclasses": crate::datalogcmd::eclasses_json(entry.session.eclasses()),
            }))
        }
        "extract" => extract_action(registry, request_id, &scope, object),
        "advance" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let revision = parse_optional_revision(object.get("revision"))?;
            let entry = authorized_entry_mut(registry, session_id, &scope)?;
            let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
            let summary = entry
                .session
                .advance_to_revision(&mut workspace, revision)
                .map_err(mneme_api::ApiError::from_datalog)?;
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "advance",
                "summary": summary_json(&summary),
            }))
        }
        "status" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let entry = authorized_entry_mut(registry, session_id, &scope)?;
            let summary = entry
                .session
                .summary()
                .map_err(mneme_api::ApiError::from_datalog)?;
            let row_counts = entry
                .session
                .relation_row_counts()
                .map_err(mneme_api::ApiError::from_datalog)?;
            let rules: Vec<serde_json::Value> = entry
                .session
                .rules()
                .iter()
                .map(|rule| {
                    serde_json::json!({
                        "id": rule.id,
                        "head": rule.head.predicate,
                        "arity": rule.head.terms.len(),
                    })
                })
                .collect();
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "status",
                "summary": summary_json(&summary),
                "rules": rules,
                "relationRowCounts": row_counts,
            }))
        }
        "close" => {
            let session_id = required_non_empty_str(object, "session_id")?;
            let _ = authorized_entry_mut(registry, session_id, &scope)?;
            registry.sessions.remove(session_id);
            Ok(serde_json::json!({
                "requestId": request_id,
                "sessionId": session_id,
                "action": "close",
                "closed": true,
            }))
        }
        other => Err(mneme_api::ApiError::invalid(format!(
            "unsupported action {other}"
        ))),
    }
}

fn open_session(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    if registry.sessions.len() >= MAX_SESSIONS {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!(
                "active REPL session limit ({MAX_SESSIONS}) reached; close an existing session"
            ),
        ));
    }
    let revision = parse_optional_revision(object.get("revision"))?;
    let limits = parse_limits(object.get("limits"))?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let access = mneme_memory::Access::scopes(local_session.scopes().cloned());
    let session = mneme_datalog::ReplSession::open(
        &mut workspace,
        mneme_datalog::ReplSessionRequest {
            actor: local_session.principal.clone(),
            scope: scope.clone(),
            revision,
            limits,
            incomplete_extents: std::collections::BTreeSet::new(),
            complete_predicates: std::collections::BTreeSet::new(),
            access,
            at: None,
        },
    )
    .map_err(mneme_api::ApiError::from_datalog)?;

    let summary = session
        .summary()
        .map_err(mneme_api::ApiError::from_datalog)?;
    registry.next_id = registry.next_id.saturating_add(1);
    let session_id = format!("datalog-repl-{}", registry.next_id);
    registry
        .sessions
        .insert(session_id.clone(), Entry { scope, session });

    Ok(serde_json::json!({
        "requestId": request_id,
        "sessionId": session_id,
        "action": "open",
        "summary": summary_json(&summary),
    }))
}

fn authorized_entry_mut<'a>(
    registry: &'a mut Registry,
    session_id: &str,
    scope: &mneme_core::ScopeId,
) -> Result<&'a mut Entry, mneme_api::ApiError> {
    let entry = registry.sessions.get_mut(session_id).ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("unknown REPL session {session_id}"))
    })?;
    if &entry.scope != scope {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "session scope does not match the caller scope",
        ));
    }
    Ok(entry)
}

fn parse_optional_revision(
    value: Option<&serde_json::Value>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| mneme_api::ApiError::invalid("revision must be text"))?;
    let parsed = mneme_core::WorkspaceRevisionId::from_hex(text)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    Ok(Some(parsed))
}

fn open_workspace(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, mneme_api::ApiError> {
    mneme_store::Workspace::open_read_only_with_cache(
        root,
        crate::workspace_config(),
        cache.clone(),
    )
    .map_err(mneme_api::ApiError::from_store)
}

fn required_non_empty_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
    if text.trim().is_empty() {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must not be empty"
        )));
    }
    Ok(text)
}

fn decode_json_value(value: &serde_json::Value) -> Result<mneme_core::Value, mneme_api::ApiError> {
    if value
        .as_object()
        .and_then(|object| object.get("format"))
        .and_then(serde_json::Value::as_str)
        == Some("mneme.preserves-tagged-json")
    {
        let text = serde_json::to_string(value)
            .map_err(|_| mneme_api::ApiError::invalid("cannot encode JSON argument"))?;
        return mneme_core::decode_document(&text).map_err(|diagnostic| {
            mneme_api::ApiError::invalid(format!(
                "invalid tagged JSON document: {}",
                diagnostic.message
            ))
        });
    }
    json_to_mneme_value(value)
}

fn json_to_mneme_value(
    value: &serde_json::Value,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    match value {
        serde_json::Value::Null => Err(mneme_api::ApiError::invalid(
            "null is only valid as a free position in constants",
        )),
        serde_json::Value::Bool(flag) => Ok(mneme_core::Value::Boolean(*flag)),
        serde_json::Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                Ok(mneme_core::Value::integer(int))
            } else {
                Err(mneme_api::ApiError::invalid(
                    "only exact integer numbers are supported",
                ))
            }
        }
        serde_json::Value::String(text) => Ok(mneme_core::Value::string(text.clone())),
        serde_json::Value::Array(items) => {
            let mut decoded = Vec::with_capacity(items.len());
            for item in items {
                decoded.push(json_to_mneme_value(item)?);
            }
            Ok(mneme_core::Value::sequence(decoded))
        }
        serde_json::Value::Object(map) => {
            if map.len() == 1
                && let Some(sym) = map.get("$symbol").and_then(serde_json::Value::as_str)
            {
                return Ok(mneme_core::Value::symbol(sym));
            }
            if map.len() == 1
                && let Some(id_hex) = map.get("$record-id").and_then(serde_json::Value::as_str)
            {
                let id = mneme_core::RecordId::from_hex(id_hex)
                    .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
                return Ok(id.to_value());
            }
            let mut entries = Vec::with_capacity(map.len());
            for (key, val) in map {
                entries.push((
                    mneme_core::Symbol::from(key.as_str()),
                    json_to_mneme_value(val)?,
                ));
            }
            Ok(mneme_core::Value::symbol_dictionary(entries))
        }
    }
}

fn parse_constants(
    value: Option<&serde_json::Value>,
) -> Result<Vec<Option<mneme_core::Value>>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let array = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid("constants must be an array"))?;
    let mut constants = Vec::with_capacity(array.len());
    for item in array {
        if item.is_null() {
            constants.push(None);
        } else {
            constants.push(Some(decode_json_value(item)?));
        }
    }
    Ok(constants)
}

fn query_rows(
    value: Option<&serde_json::Value>,
    max_rows: usize,
) -> Result<usize, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(DEFAULT_QUERY_LIMIT.min(max_rows));
    };
    let rows = value
        .as_u64()
        .filter(|rows| *rows != 0)
        .ok_or_else(|| mneme_api::ApiError::invalid("limit must be a positive integer"))?;
    usize::try_from(rows)
        .map(|rows| rows.min(max_rows))
        .map_err(|_| mneme_api::ApiError::invalid("limit exceeds platform range"))
}

fn parse_limits(
    value: Option<&serde_json::Value>,
) -> Result<mneme_datalog::ReplLimits, mneme_api::ApiError> {
    let defaults = mneme_datalog::ReplLimits::default();
    let Some(value) = value else {
        return Ok(defaults);
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("limits must be a JSON object"))?;
    let allowed = [
        "max_work",
        "max_time_ms",
        "max_result_rows",
        "max_total_work",
        "max_rules",
        "max_total_rows",
    ];
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported limit field {key}"
            )));
        }
    }
    let mut limits = defaults.clone();
    if let Some(v) = positive_u64(object, "max_work")? {
        limits.per_step.max_work = v.min(defaults.per_step.max_work);
    }
    if let Some(v) = positive_u64(object, "max_time_ms")? {
        limits.per_step.max_time_ms = u128::from(v).min(defaults.per_step.max_time_ms);
    }
    if let Some(v) = positive_u64(object, "max_result_rows")? {
        let capped = usize::try_from(v)
            .map_err(|_| mneme_api::ApiError::invalid("max_result_rows exceeds platform range"))?;
        limits.per_step.max_result_rows = capped.min(defaults.per_step.max_result_rows);
    }
    if let Some(v) = positive_u64(object, "max_total_work")? {
        limits.max_total_work = v.min(defaults.max_total_work);
    }
    if let Some(v) = positive_u64(object, "max_rules")? {
        let capped = u32::try_from(v)
            .map_err(|_| mneme_api::ApiError::invalid("max_rules exceeds platform range"))?;
        limits.max_rules = capped.min(defaults.max_rules);
    }
    if let Some(v) = positive_u64(object, "max_total_rows")? {
        limits.max_total_rows = v.min(defaults.max_total_rows);
    }
    Ok(limits)
}

fn positive_u64(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<u64>, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let parsed = value.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{field} must be a positive integer"))
    })?;
    if parsed == 0 {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must be a positive integer"
        )));
    }
    Ok(Some(parsed))
}

fn summary_json(summary: &mneme_datalog::ReplStepSummary) -> serde_json::Value {
    serde_json::json!({
        "scope": summary.context.scope.to_string(),
        "requestedRevision": summary.context.requested_revision.to_hex(),
        "servedRevision": summary.context.served_revision.to_hex(),
        "generation": summary.context.eligibility_generation,
        "status": summary.status.name(),
        "stepWork": summary.step_work,
        "totalWork": summary.total_work,
        "remainingWork": summary.remaining_work,
        "totalRows": summary.total_rows,
        "ruleCount": summary.rule_count,
        "limitReached": summary.limit_reached,
        "supportTruncated": summary.support_truncated,
        "affectedPredicates": summary.affected_predicates,
        "reusedPredicates": summary.reused_predicates,
    })
}

fn extract_action(
    registry: &mut Registry,
    request_id: &str,
    scope: &mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(object, "session_id")?;
    let target_raw = object
        .get("target")
        .ok_or_else(|| mneme_api::ApiError::invalid("target is required for extract"))?;
    let stratum = match object.get("stratum").and_then(serde_json::Value::as_str) {
        None | Some("proposed") => mneme_datalog::EpistemicStatus::Proposed,
        Some("accepted") => mneme_datalog::EpistemicStatus::Accepted,
        Some(other) => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported stratum {other} (expected accepted or proposed)"
            )));
        }
    };
    let weights = parse_cost_weights(object.get("cost_weights"))?;
    let entry = authorized_entry_mut(registry, session_id, scope)?;
    let target_value = if let Some(text) = target_raw.as_str() {
        crate::datalogcmd::resolve_target_value(text, entry.session.eclasses(), stratum)
            .map_err(|err| mneme_api::ApiError::invalid(err.to_string()))?
    } else {
        decode_json_value(target_raw)?
    };
    let extracted = if weights.is_empty() {
        entry
            .session
            .extract_term(&target_value, stratum, &mneme_datalog::AstSizeCost)
    } else {
        let model = mneme_datalog::WeightedCost {
            constructor_weights: weights,
            ..mneme_datalog::WeightedCost::default()
        };
        entry.session.extract_term(&target_value, stratum, &model)
    };
    Ok(serde_json::json!({
        "requestId": request_id,
        "sessionId": session_id,
        "action": "extract",
        "stratum": stratum.name(),
        "extracted": crate::datalogcmd::extracted_json(extracted.as_ref()),
    }))
}

fn parse_cost_weights(
    value: Option<&serde_json::Value>,
) -> Result<std::collections::BTreeMap<String, u64>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(std::collections::BTreeMap::new());
    };
    value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("cost_weights must be a JSON object"))?
        .iter()
        .map(|(ctor, cost)| {
            if ctor.is_empty() {
                return Err(mneme_api::ApiError::invalid(
                    "cost_weights constructor name must not be empty",
                ));
            }
            cost.as_u64()
                .map(|weight| (ctor.clone(), weight))
                .ok_or_else(|| {
                    mneme_api::ApiError::invalid(format!(
                        "cost_weights[{ctor}] must be a non-negative integer"
                    ))
                })
        })
        .collect()
}

fn explain_missing_action(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request_id: &str,
    scope: &mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(object, "session_id")?;
    let relation = required_non_empty_str(object, "relation")?;
    let terms = parse_ground_terms(object.get("terms"))?;
    let explain_limits = parse_explain_limits(object.get("explain_limits"))?;
    let entry = authorized_entry_mut(registry, session_id, scope)?;
    let pinned_context = entry.session.context().clone();
    let rules = entry.session.rules().to_vec();
    let step_limits = entry.session.limits().per_step.clone();

    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let current_generation = workspace
        .eligibility_generation()
        .map_err(mneme_api::ApiError::from_store)?;
    if current_generation != pinned_context.eligibility_generation {
        return Err(mneme_api::ApiError::from_store(
            mneme_store::Failure::BarrierAdvanced {
                pinned: pinned_context.eligibility_generation,
                current: current_generation,
            },
        ));
    }

    let bundle = session_bundle(rules);
    let access = mneme_memory::Access::scopes(local_session.scopes().cloned());
    let mut service = mneme_datalog::Service::new(&mut workspace);
    let build = service
        .build(mneme_datalog::BuildRequest {
            actor: local_session.principal.clone(),
            scope: scope.clone(),
            revision: pinned_context.served_revision,
            bundle,
            limits: step_limits,
            publish: false,
            incomplete_extents: std::collections::BTreeSet::new(),
            cancellation: None,
            access,
            at: None,
        })
        .map_err(mneme_api::ApiError::from_datalog)?;
    let explanation = service
        .explain_missing_build(
            &build,
            mneme_datalog::ExplainMissingRequest {
                predicate: relation.to_owned(),
                terms,
                limits: explain_limits,
                allow_stale: true,
                cancellation: None,
            },
        )
        .map_err(mneme_api::ApiError::from_datalog)?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "sessionId": session_id,
        "action": "explain_missing",
        "explanation": crate::datalogcmd::explain_missing_json(&explanation),
    }))
}

const BASE_PREDICATES: [(&str, usize); 9] = [
    ("entity", 3),
    ("relation", 3),
    ("assertion", 4),
    ("denial", 4),
    ("hypothesis", 4),
    ("evidence", 2),
    ("document", 3),
    ("derivation", 2),
    ("source", 3),
];

fn session_bundle(rules: Vec<mneme_datalog::Rule>) -> mneme_datalog::RuleBundle {
    let base_predicates = BASE_PREDICATES
        .into_iter()
        .map(|(name, arity)| (name.to_owned(), arity))
        .collect();
    let negative = rules
        .iter()
        .flat_map(|rule| &rule.body)
        .filter_map(|literal| {
            if let mneme_datalog::Literal::Negative(atom) = literal {
                Some(atom.predicate.as_str())
            } else {
                None
            }
        });
    let mut complete_predicates: std::collections::BTreeSet<String> = BASE_PREDICATES
        .into_iter()
        .map(|(name, _)| name)
        .map(str::to_owned)
        .collect();
    for name in negative {
        if !complete_predicates.contains(name) {
            complete_predicates.insert(name.to_owned());
        }
    }
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "repl-session".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates,
        complete_predicates,
        rules,
    })
}

fn parse_ground_terms(
    value: Option<&serde_json::Value>,
) -> Result<Vec<mneme_core::Value>, mneme_api::ApiError> {
    let array = value.and_then(serde_json::Value::as_array).ok_or_else(|| {
        mneme_api::ApiError::invalid("terms must be an array of ground values for explain_missing")
    })?;
    let mut terms = Vec::with_capacity(array.len());
    for item in array {
        if item.is_null() {
            return Err(mneme_api::ApiError::invalid(
                "explain_missing terms must be ground values, not null",
            ));
        }
        terms.push(decode_json_value(item)?);
    }
    Ok(terms)
}

fn parse_explain_limits(
    value: Option<&serde_json::Value>,
) -> Result<mneme_datalog::ExplainLimits, mneme_api::ApiError> {
    let defaults = mneme_datalog::ExplainLimits::default();
    let Some(value) = value else {
        return Ok(defaults);
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("explain_limits must be a JSON object"))?;
    let allowed = ["max_work", "max_depth", "max_reasons"];
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported explain_limits field {key}"
            )));
        }
    }
    let mut limits = defaults.clone();
    if let Some(v) = positive_u64(object, "max_work")? {
        limits.max_work = v.min(defaults.max_work);
    }
    if let Some(v) = positive_u64(object, "max_depth")? {
        let capped = u32::try_from(v)
            .map_err(|_| mneme_api::ApiError::invalid("max_depth exceeds u32 range"))?;
        limits.max_depth = capped.min(defaults.max_depth);
    }
    if let Some(v) = positive_u64(object, "max_reasons")? {
        let capped = u32::try_from(v)
            .map_err(|_| mneme_api::ApiError::invalid("max_reasons exceeds u32 range"))?;
        limits.max_reasons = capped.min(defaults.max_reasons);
    }
    Ok(limits)
}

fn query_json(
    result: &mneme_datalog::QueryResult,
    session_total_work: u64,
    session_max_work: u64,
) -> serde_json::Value {
    serde_json::json!({
        "relation": result.relation,
        "status": result.status.name(),
        "requestedRevision": result.requested_revision.to_hex(),
        "servedRevision": result.served_revision.to_hex(),
        "stale": result.stale,
        "generation": result.context.eligibility_generation,
        "coverage": result.coverage.iter().map(|coverage| serde_json::json!({
            "predicate": coverage.predicate,
            "status": coverage.status.name(),
            "reason": coverage.reason,
        })).collect::<Vec<_>>(),
        "rows": result.rows.iter().map(|row| serde_json::json!({
            "values": row.values.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
            "epistemic": row.epistemic.name(),
            "supports": row.supports.iter().map(|support| serde_json::json!({
                "ruleId": support.rule_id,
                "ruleVersion": support.rule_version,
                "premises": support.premises.len(),
                "epistemic": support.epistemic.name(),
                "truncated": support.truncated,
            })).collect::<Vec<_>>(),
            "supportTruncated": row.support_truncated,
        })).collect::<Vec<_>>(),
        "exhaustive": result.exhaustive,
        "truncated": result.truncated,
        "absenceEstablished": result.absence_established,
        "reason": result.reason,
        "work": result.work,
        "sessionTotalWork": session_total_work,
        "sessionRemainingWork": session_max_work.saturating_sub(session_total_work),
    })
}
