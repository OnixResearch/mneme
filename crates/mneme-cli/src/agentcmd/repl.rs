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
            "properties": serde_json::Value::Object(repl_properties()),
            "required": ["contract_version", "request_id", "scope", "action"],
            "additionalProperties": false
        }
    })
}

fn repl_properties() -> serde_json::Map<String, serde_json::Value> {
    let mut properties = serde_json::Map::new();
    insert_envelope_properties(&mut properties);
    insert_action_properties(&mut properties);
    insert_limit_properties(&mut properties);
    insert_rule_properties(&mut properties);
    insert_value_properties(&mut properties);
    insert_explain_properties(&mut properties);
    insert_target_properties(&mut properties);
    insert_extract_properties(&mut properties);
    properties
}

fn insert_envelope_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert(
        "contract_version".to_owned(),
        serde_json::json!({
            "type": "integer",
            "enum": [CONTRACT_VERSION],
            "description": "Typed MCP tool contract version."
        }),
    );
    properties.insert(
        "request_id".to_owned(),
        serde_json::json!({
            "type": "string",
            "minLength": 1,
            "description": "Caller-chosen correlation identifier."
        }),
    );
    properties.insert(
        "scope".to_owned(),
        serde_json::json!({
            "type": "string",
            "description": "Authorized class:local scope."
        }),
    );
}

fn insert_action_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert("action".to_owned(), serde_json::json!({
        "type": "string",
        "enum": ["open", "add_rule", "retract_rule", "query_relation", "explain_missing", "eclasses", "extract", "advance", "status", "close"],
        "description": "REPL operation to execute."
    }));
    properties.insert(
        "session_id".to_owned(),
        serde_json::json!({
            "type": "string",
            "description": "Active REPL session id (required for all actions except open)."
        }),
    );
    properties.insert("revision".to_owned(), serde_json::json!({
        "type": "string",
        "description": "Optional canonical lowercase 32-hex workspace revision id to pin on open or step to on advance (defaults to current head)."
    }));
}

fn insert_limit_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert("limits".to_owned(), limits_schema());
}

fn limits_schema() -> serde_json::Value {
    serde_json::json!({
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
    })
}

fn insert_rule_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert(
        "rule".to_owned(),
        serde_json::json!({
            "type": "object",
            "description": "Tagged-JSON Datalog rule object (id, head, body) for add_rule."
        }),
    );
    properties.insert(
        "rule_id".to_owned(),
        serde_json::json!({
            "type": "string",
            "description": "Rule id to remove on retract_rule."
        }),
    );
    properties.insert(
        "relation".to_owned(),
        serde_json::json!({
            "type": "string",
            "description": "Relation name to query on query_relation or explain on explain_missing."
        }),
    );
}

fn insert_value_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert("constants".to_owned(), serde_json::json!({
        "type": "array",
        "description": "Optional positional filter values (null leaves position free) on query_relation."
    }));
    properties.insert(
        "terms".to_owned(),
        serde_json::json!({
            "type": "array",
            "description": "Ground term values for the target atom on explain_missing."
        }),
    );
}

fn insert_explain_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert("explain_limits".to_owned(), explain_limits_schema());
    properties.insert(
        "limit".to_owned(),
        serde_json::json!({
            "type": "integer",
            "minimum": 1,
            "description": "Maximum rows to return on query_relation (capped at server default)."
        }),
    );
}

fn explain_limits_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "description": "Optional tighter Why-Not traversal bounds on explain_missing.",
        "properties": {
            "max_work": { "type": "integer", "minimum": 1 },
            "max_depth": { "type": "integer", "minimum": 1 },
            "max_reasons": { "type": "integer", "minimum": 1 }
        },
        "additionalProperties": false
    })
}

fn insert_target_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert(
        "target".to_owned(),
        serde_json::json!({
            "description": "Target value or constructor expression string/JSON for extract."
        }),
    );
}

fn insert_extract_properties(properties: &mut serde_json::Map<String, serde_json::Value>) {
    properties.insert(
        "stratum".to_owned(),
        serde_json::json!({
            "type": "string",
            "enum": ["accepted", "proposed"],
            "description": "Epistemic stratum for extract (defaults to proposed)."
        }),
    );
    properties.insert(
        "cost_weights".to_owned(),
        serde_json::json!({
            "type": "object",
            "description": "Optional constructor -> integer weight map for WeightedCost extraction."
        }),
    );
}

/// Handle one `mneme_datalog_repl` MCP tool call.
pub(super) fn call(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    raw: &str,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = match parse_arguments(raw) {
        Ok(arguments) => arguments,
        Err(error) => return error_result(error),
    };
    match execute_call(session_path, cache, registry, &arguments) {
        Ok(payload) => encode_payload(payload),
        Err(error) => error_result(error),
    }
}

fn parse_arguments(raw: &str) -> Result<serde_json::Value, mneme_api::ApiError> {
    let Some(text) = super::typed::raw_arguments(raw) else {
        return Err(mneme_api::ApiError::invalid(
            "mneme_datalog_repl arguments must be one unambiguous JSON object",
        ));
    };
    match serde_json::from_str::<super::typed::UniqueJson>(text) {
        Ok(super::typed::UniqueJson(value)) => Ok(value),
        Err(_) => Err(mneme_api::ApiError::invalid(
            "mneme_datalog_repl arguments must be valid JSON without duplicate members",
        )),
    }
}

fn encode_payload(payload: serde_json::Value) -> Result<serde_json::Value, (i64, &'static str)> {
    serde_json::to_string(&payload)
        .map(|text| super::tool_result(&text, false))
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode result"))
}

fn error_result(error: mneme_api::ApiError) -> Result<serde_json::Value, (i64, &'static str)> {
    let value = mneme_api::error_document_for(&error);
    super::report_error_document(&value);
    let text = serde_json::to_string(&mneme_core::encode_document(&value))
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode error result"))?;
    Ok(super::tool_result(&text, true))
}

/// One validated REPL action under an authorized scope.
struct Request<'a> {
    request_id: &'a str,
    scope: mneme_core::ScopeId,
    action: &'a str,
    object: &'a serde_json::Map<String, serde_json::Value>,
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
    check_allowed_fields(object)?;
    check_contract_version(object)?;
    let request = parse_request(object)?;
    // Re-read the session file on every call so scope revocations take effect
    // immediately without restarting the MCP server.
    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&request.scope)?;
    dispatch(&local_session, cache, registry, request)
}

fn parse_request<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
) -> Result<Request<'a>, mneme_api::ApiError> {
    let request_id = required_non_empty_str(object, "request_id")?;
    let scope_text = required_non_empty_str(object, "scope")?;
    let scope = crate::parse_scope_id(scope_text)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    let action = required_non_empty_str(object, "action")?;
    Ok(Request {
        request_id,
        scope,
        action,
        object,
    })
}

const ALLOWED_ARGUMENTS: [&str; 17] = [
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

fn check_allowed_fields(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    for key in object.keys() {
        if !ALLOWED_ARGUMENTS.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported argument {key}"
            )));
        }
    }
    Ok(())
}

fn check_contract_version(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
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
    Ok(())
}

fn dispatch(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    match request.action {
        "open" => open_session(local_session, cache, registry, request),
        "add_rule" => add_rule_action(registry, request),
        "retract_rule" => retract_rule_action(registry, request),
        "query_relation" => query_relation_action(local_session, cache, registry, request),
        "explain_missing" => explain_missing_action(local_session, cache, registry, request),
        "eclasses" => eclasses_action(registry, request),
        "extract" => extract_action(registry, request),
        "advance" => advance_action(local_session, cache, registry, request),
        "status" => status_action(registry, request),
        "close" => close_action(registry, request),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unsupported action {other}"
        ))),
    }
}

fn open_session(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    if registry.sessions.len() >= MAX_SESSIONS {
        return Err(session_limit_error());
    }
    let open = parse_open_request(request.object, request.scope.clone())?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let session = open_repl(local_session, &mut workspace, open)?;
    let summary = session
        .summary()
        .map_err(mneme_api::ApiError::from_datalog)?;
    let session_id = register_session(registry, request.scope, session);
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "open",
        "summary": summary_json(&summary),
    }))
}

fn session_limit_error() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Limit,
        format!("active REPL session limit ({MAX_SESSIONS}) reached; close an existing session"),
    )
}

struct OpenRequest {
    scope: mneme_core::ScopeId,
    revision: Option<mneme_core::WorkspaceRevisionId>,
    limits: mneme_datalog::ReplLimits,
}

fn parse_open_request(
    object: &serde_json::Map<String, serde_json::Value>,
    scope: mneme_core::ScopeId,
) -> Result<OpenRequest, mneme_api::ApiError> {
    let revision = parse_optional_revision(object.get("revision"))?;
    let limits = parse_limits(object.get("limits"))?;
    Ok(OpenRequest {
        scope,
        revision,
        limits,
    })
}

fn open_repl(
    local_session: &mneme_api::LocalSession,
    workspace: &mut mneme_store::Workspace,
    request: OpenRequest,
) -> Result<mneme_datalog::ReplSession, mneme_api::ApiError> {
    mneme_datalog::ReplSession::open(
        workspace,
        mneme_datalog::ReplSessionRequest {
            actor: local_session.principal.clone(),
            scope: request.scope,
            revision: request.revision,
            limits: request.limits,
            incomplete_extents: std::collections::BTreeSet::new(),
            complete_predicates: std::collections::BTreeSet::new(),
            access: mneme_memory::Access::scopes(local_session.scopes().cloned()),
            at: None,
        },
    )
    .map_err(mneme_api::ApiError::from_datalog)
}

fn register_session(
    registry: &mut Registry,
    scope: mneme_core::ScopeId,
    session: mneme_datalog::ReplSession,
) -> String {
    registry.next_id = registry.next_id.saturating_add(1);
    let session_id = format!("datalog-repl-{}", registry.next_id);
    registry
        .sessions
        .insert(session_id.clone(), Entry { scope, session });
    session_id
}

fn add_rule_action(
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let rule_value = request
        .object
        .get("rule")
        .ok_or_else(|| mneme_api::ApiError::invalid("rule is required for add_rule"))?;
    let rule = crate::datalogcmd::parse_rule_json_with_egraph(rule_value)?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let summary = entry
        .session
        .add_rule(rule)
        .map_err(mneme_api::ApiError::from_datalog)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "add_rule",
        "summary": summary_json(&summary),
    }))
}

fn retract_rule_action(
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let rule_id = required_non_empty_str(request.object, "rule_id")?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let summary = entry
        .session
        .retract_rule(rule_id)
        .map_err(mneme_api::ApiError::from_datalog)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "retract_rule",
        "summary": summary_json(&summary),
    }))
}

fn query_relation_action(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let relation = required_non_empty_str(request.object, "relation")?;
    let constants = parse_constants(request.object.get("constants"))?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let max_rows = entry.session.limits().per_step.max_result_rows;
    let rows = query_rows(request.object.get("limit"), max_rows)?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let mut query = mneme_datalog::Query::all(relation, rows);
    query.constants = constants;
    let result = entry
        .session
        .query_relation(Some(&mut workspace), query)
        .map_err(mneme_api::ApiError::from_datalog)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "query_relation",
        "result": query_result_json(&result, &entry.session),
    }))
}

fn query_result_json(
    result: &mneme_datalog::QueryResult,
    session: &mneme_datalog::ReplSession,
) -> serde_json::Value {
    query_json(
        result,
        SessionWork {
            total: session.total_work(),
            max: session.limits().max_total_work,
        },
    )
}

fn eclasses_action(
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "eclasses",
        "eclasses": crate::datalogcmd::eclasses_json(entry.session.eclasses()),
    }))
}

fn advance_action(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let revision = parse_optional_revision(request.object.get("revision"))?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let summary = entry
        .session
        .advance_to_revision(&mut workspace, revision)
        .map_err(mneme_api::ApiError::from_datalog)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "advance",
        "summary": summary_json(&summary),
    }))
}

fn status_action(
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let (summary, row_counts, rules) = session_status(entry)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "status",
        "summary": summary_json(&summary),
        "rules": rules,
        "relationRowCounts": row_counts,
    }))
}

fn session_status(
    entry: &Entry,
) -> Result<
    (
        mneme_datalog::ReplStepSummary,
        std::collections::BTreeMap<String, u64>,
        Vec<serde_json::Value>,
    ),
    mneme_api::ApiError,
> {
    let summary = entry
        .session
        .summary()
        .map_err(mneme_api::ApiError::from_datalog)?;
    let row_counts = entry
        .session
        .relation_row_counts()
        .map_err(mneme_api::ApiError::from_datalog)?;
    let rules = rules_json(entry.session.rules());
    Ok((summary, row_counts, rules))
}

fn rules_json(rules: &[mneme_datalog::Rule]) -> Vec<serde_json::Value> {
    rules
        .iter()
        .map(|rule| {
            serde_json::json!({
                "id": rule.id,
                "head": rule.head.predicate,
                "arity": rule.head.terms.len(),
            })
        })
        .collect()
}

fn close_action(
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let _ = authorized_entry_mut(registry, session_id, &request.scope)?;
    registry.sessions.remove(session_id);
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "close",
        "closed": true,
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

const LIMIT_FIELDS: [&str; 6] = [
    "max_work",
    "max_time_ms",
    "max_result_rows",
    "max_total_work",
    "max_rules",
    "max_total_rows",
];

fn repl_limits_defaults() -> mneme_datalog::ReplLimits {
    mneme_datalog::ReplLimits {
        per_step: mneme_datalog::Limits {
            max_work: 100_000,
            max_time_ms: 2_000,
            max_result_rows: 1_000,
            max_supports_per_fact: 8,
            max_recursion_depth: 32,
        },
        max_total_work: 500_000,
        max_rules: 64,
        max_total_rows: 10_000,
    }
}

fn parse_limits(
    value: Option<&serde_json::Value>,
) -> Result<mneme_datalog::ReplLimits, mneme_api::ApiError> {
    let defaults = repl_limits_defaults();
    let Some(value) = value else {
        return Ok(defaults);
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("limits must be a JSON object"))?;
    check_limit_fields(object)?;
    let mut limits = defaults.clone();
    apply_step_limits(&mut limits.per_step, &defaults.per_step, object)?;
    apply_total_limits(&mut limits, &defaults, object)?;
    Ok(limits)
}

fn check_limit_fields(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    for key in object.keys() {
        if !LIMIT_FIELDS.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported limit field {key}"
            )));
        }
    }
    Ok(())
}

fn apply_step_limits(
    limits: &mut mneme_datalog::Limits,
    defaults: &mneme_datalog::Limits,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    if let Some(v) = positive_u64(object, "max_work")? {
        limits.max_work = v.min(defaults.max_work);
    }
    if let Some(v) = positive_u64(object, "max_time_ms")? {
        limits.max_time_ms = u128::from(v).min(defaults.max_time_ms);
    }
    if let Some(v) = positive_u64(object, "max_result_rows")? {
        let capped = usize::try_from(v)
            .map_err(|_| mneme_api::ApiError::invalid("max_result_rows exceeds platform range"))?;
        limits.max_result_rows = capped.min(defaults.max_result_rows);
    }
    Ok(())
}

fn apply_total_limits(
    limits: &mut mneme_datalog::ReplLimits,
    defaults: &mneme_datalog::ReplLimits,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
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
    Ok(())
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
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let target_raw = request
        .object
        .get("target")
        .ok_or_else(|| mneme_api::ApiError::invalid("target is required for extract"))?;
    let stratum = parse_stratum(request.object.get("stratum"))?;
    let weights = parse_cost_weights(request.object.get("cost_weights"))?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let extracted = extract_target(entry, weights, target_raw, stratum)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "extract",
        "stratum": stratum.name(),
        "extracted": crate::datalogcmd::extracted_json(extracted.as_ref()),
    }))
}

fn extract_target(
    entry: &mut Entry,
    weights: std::collections::BTreeMap<String, u64>,
    target_raw: &serde_json::Value,
    stratum: mneme_datalog::EpistemicStatus,
) -> Result<Option<mneme_datalog::ExtractedTerm>, mneme_api::ApiError> {
    let target_value = parse_target_value(entry, target_raw, stratum)?;
    Ok(if weights.is_empty() {
        entry
            .session
            .extract_term(&target_value, stratum, &mneme_datalog::AstSizeCost)
    } else {
        entry
            .session
            .extract_term(&target_value, stratum, &weighted_cost(weights))
    })
}

fn parse_stratum(
    value: Option<&serde_json::Value>,
) -> Result<mneme_datalog::EpistemicStatus, mneme_api::ApiError> {
    match value.and_then(serde_json::Value::as_str) {
        None | Some("proposed") => Ok(mneme_datalog::EpistemicStatus::Proposed),
        Some("accepted") => Ok(mneme_datalog::EpistemicStatus::Accepted),
        Some(other) => Err(mneme_api::ApiError::invalid(format!(
            "unsupported stratum {other} (expected accepted or proposed)"
        ))),
    }
}

fn parse_target_value(
    entry: &mut Entry,
    target_raw: &serde_json::Value,
    stratum: mneme_datalog::EpistemicStatus,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    if let Some(text) = target_raw.as_str() {
        crate::datalogcmd::resolve_target_value(text, entry.session.eclasses(), stratum)
            .map_err(|err| mneme_api::ApiError::invalid(err.to_string()))
    } else {
        decode_json_value(target_raw)
    }
}

fn weighted_cost(
    constructor_weights: std::collections::BTreeMap<String, u64>,
) -> mneme_datalog::WeightedCost {
    mneme_datalog::WeightedCost {
        constructor_weights,
        default_node_weight: 1,
        leaf_weight: 1,
    }
}

fn parse_cost_weights(
    value: Option<&serde_json::Value>,
) -> Result<std::collections::BTreeMap<String, u64>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(std::collections::BTreeMap::new());
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("cost_weights must be a JSON object"))?;
    object.iter().map(parse_cost_weight).collect()
}

fn parse_cost_weight(
    entry: (&String, &serde_json::Value),
) -> Result<(String, u64), mneme_api::ApiError> {
    let (constructor, cost) = entry;
    if constructor.is_empty() {
        return Err(mneme_api::ApiError::invalid(
            "cost_weights constructor name must not be empty",
        ));
    }
    let weight = cost.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!(
            "cost_weights[{constructor}] must be a non-negative integer"
        ))
    })?;
    Ok((constructor.clone(), weight))
}

fn explain_missing_action(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let input = parse_explain_input(request.object)?;
    let explanation = explain_missing(local_session, cache, registry, &request, input)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "explain_missing",
        "explanation": crate::datalogcmd::explain_missing_json(&explanation),
    }))
}

struct ExplainInput<'a> {
    relation: &'a str,
    terms: Vec<mneme_core::Value>,
    limits: mneme_datalog::ExplainLimits,
}

fn parse_explain_input(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<ExplainInput<'_>, mneme_api::ApiError> {
    let relation = required_non_empty_str(object, "relation")?;
    let terms = parse_ground_terms(object.get("terms"))?;
    let limits = parse_explain_limits(object.get("explain_limits"))?;
    Ok(ExplainInput {
        relation,
        terms,
        limits,
    })
}

fn explain_missing(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: &Request<'_>,
    input: ExplainInput<'_>,
) -> Result<mneme_datalog::MissingExplanation, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let state = session_snapshot(registry, session_id, &request.scope)?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    check_generation(&workspace, state.context.eligibility_generation)?;
    explain_missing_explanation(
        local_session,
        &mut workspace,
        ExplanationInput {
            scope: request.scope.clone(),
            context: &state.context,
            rules: state.rules,
            limits: state.limits,
            relation: input.relation,
            terms: input.terms,
            explain_limits: input.limits,
        },
    )
}

struct SessionSnapshot {
    context: mneme_datalog::BuildContext,
    rules: Vec<mneme_datalog::Rule>,
    limits: mneme_datalog::Limits,
}

fn session_snapshot(
    registry: &mut Registry,
    session_id: &str,
    scope: &mneme_core::ScopeId,
) -> Result<SessionSnapshot, mneme_api::ApiError> {
    let entry = authorized_entry_mut(registry, session_id, scope)?;
    Ok(SessionSnapshot {
        context: entry.session.context().clone(),
        rules: entry.session.rules().to_vec(),
        limits: entry.session.limits().per_step.clone(),
    })
}

fn check_generation(
    workspace: &mneme_store::Workspace,
    pinned: u64,
) -> Result<(), mneme_api::ApiError> {
    let current = workspace
        .eligibility_generation()
        .map_err(mneme_api::ApiError::from_store)?;
    if current != pinned {
        return Err(mneme_api::ApiError::from_store(
            mneme_store::Failure::BarrierAdvanced { pinned, current },
        ));
    }
    Ok(())
}

struct ExplanationInput<'a> {
    scope: mneme_core::ScopeId,
    context: &'a mneme_datalog::BuildContext,
    rules: Vec<mneme_datalog::Rule>,
    limits: mneme_datalog::Limits,
    relation: &'a str,
    terms: Vec<mneme_core::Value>,
    explain_limits: mneme_datalog::ExplainLimits,
}

fn explain_missing_explanation(
    local_session: &mneme_api::LocalSession,
    workspace: &mut mneme_store::Workspace,
    input: ExplanationInput<'_>,
) -> Result<mneme_datalog::MissingExplanation, mneme_api::ApiError> {
    let mut service = mneme_datalog::Service::new(workspace);
    let build = service
        .build(build_request(
            local_session,
            BuildInput {
                scope: input.scope,
                context: input.context,
                rules: input.rules,
                limits: input.limits,
            },
        ))
        .map_err(mneme_api::ApiError::from_datalog)?;
    service
        .explain_missing_build(
            &build,
            explain_request(input.relation, input.terms, input.explain_limits),
        )
        .map_err(mneme_api::ApiError::from_datalog)
}

struct BuildInput<'a> {
    scope: mneme_core::ScopeId,
    context: &'a mneme_datalog::BuildContext,
    rules: Vec<mneme_datalog::Rule>,
    limits: mneme_datalog::Limits,
}

fn build_request(
    local_session: &mneme_api::LocalSession,
    input: BuildInput<'_>,
) -> mneme_datalog::BuildRequest {
    mneme_datalog::BuildRequest {
        actor: local_session.principal.clone(),
        scope: input.scope,
        revision: input.context.served_revision,
        bundle: session_bundle(input.rules),
        limits: input.limits,
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::scopes(local_session.scopes().cloned()),
        at: None,
    }
}

fn explain_request(
    predicate: &str,
    terms: Vec<mneme_core::Value>,
    limits: mneme_datalog::ExplainLimits,
) -> mneme_datalog::ExplainMissingRequest {
    mneme_datalog::ExplainMissingRequest {
        predicate: predicate.to_owned(),
        terms,
        limits,
        allow_stale: true,
        cancellation: None,
    }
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
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "repl-session".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: base_predicates(),
        complete_predicates: complete_predicates(&rules),
        rules,
    })
}

fn base_predicates() -> std::collections::BTreeMap<String, usize> {
    BASE_PREDICATES
        .into_iter()
        .map(|(name, arity)| (name.to_owned(), arity))
        .collect()
}

fn negative_predicates<'a>(rules: &'a [mneme_datalog::Rule]) -> impl Iterator<Item = &'a str> {
    rules
        .iter()
        .flat_map(|rule| &rule.body)
        .filter_map(|literal| {
            if let mneme_datalog::Literal::Negative(atom) = literal {
                Some(atom.predicate.as_str())
            } else {
                None
            }
        })
}

fn complete_predicates(rules: &[mneme_datalog::Rule]) -> std::collections::BTreeSet<String> {
    let mut required: std::collections::BTreeSet<&str> =
        BASE_PREDICATES.into_iter().map(|(name, _)| name).collect();
    required.extend(negative_predicates(rules));
    required.into_iter().map(str::to_owned).collect()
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

const EXPLAIN_LIMIT_FIELDS: [&str; 3] = ["max_work", "max_depth", "max_reasons"];

fn explain_limit_defaults() -> mneme_datalog::ExplainLimits {
    mneme_datalog::ExplainLimits {
        max_work: 10_000,
        max_depth: 16,
        max_reasons: 64,
    }
}

fn parse_explain_limits(
    value: Option<&serde_json::Value>,
) -> Result<mneme_datalog::ExplainLimits, mneme_api::ApiError> {
    let defaults = explain_limit_defaults();
    let Some(value) = value else {
        return Ok(defaults);
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("explain_limits must be a JSON object"))?;
    check_explain_limit_fields(object)?;
    let mut limits = defaults.clone();
    apply_explain_limits(&mut limits, &defaults, object)?;
    Ok(limits)
}

fn check_explain_limit_fields(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    for key in object.keys() {
        if !EXPLAIN_LIMIT_FIELDS.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported explain_limits field {key}"
            )));
        }
    }
    Ok(())
}

fn apply_explain_limits(
    limits: &mut mneme_datalog::ExplainLimits,
    defaults: &mneme_datalog::ExplainLimits,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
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
    Ok(())
}

struct SessionWork {
    total: u64,
    max: u64,
}

fn query_json(result: &mneme_datalog::QueryResult, work: SessionWork) -> serde_json::Value {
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
        "sessionTotalWork": work.total,
        "sessionRemainingWork": work.max.saturating_sub(work.total),
    })
}
