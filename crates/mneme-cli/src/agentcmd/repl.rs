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
    root: std::path::PathBuf,
    session: mneme_datalog::ReplSession,
}

/// JSON Schema advertised by `tools/list` for `mneme_datalog_repl`.
pub(super) fn tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_NAME,
        "description": "Contract version 1: bounded, deterministic, read-only session-scoped Dynamic Datalog & Egglog REPL pinned to one workspace revision. Supports open, add_rule (including e-graph actions and lattice_merge), retract_rule, query_relation, explain_missing, eclasses, extract, advance, status, and close without mutating committed records.",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(input_properties()),
            "required": ["contract_version", "request_id", "scope", "action"],
            "additionalProperties": false
        }
    })
}

fn input_properties() -> serde_json::Map<String, serde_json::Value> {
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
    // These three keys are the envelope required by every action below; the
    // advertised schema is unusable if any insertion is dropped in a refactor.
    debug_assert!(properties.contains_key("contract_version"));
    debug_assert!(properties.contains_key("request_id") && properties.contains_key("scope"));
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
    let ceilings = ceiling_limits();
    serde_json::json!({
        "type": "object",
        "description": "Optional per-step and session bounds (defaults match CLI defaults; may be raised up to explicit server ceilings for repository-scale analysis, and values above a ceiling fail closed with a limit error).",
        "properties": {
            "max_work": { "type": "integer", "minimum": 1, "maximum": ceilings.per_step.max_work },
            "max_time_ms": { "type": "integer", "minimum": 1, "maximum": ceilings.per_step.max_time_ms },
            "max_result_rows": { "type": "integer", "minimum": 1, "maximum": ceilings.per_step.max_result_rows },
            "max_supports_per_fact": { "type": "integer", "minimum": 1, "maximum": ceilings.per_step.max_supports_per_fact },
            "max_recursion_depth": { "type": "integer", "minimum": 1, "maximum": ceilings.per_step.max_recursion_depth },
            "max_total_work": { "type": "integer", "minimum": 1, "maximum": ceilings.max_total_work },
            "max_rules": { "type": "integer", "minimum": 1, "maximum": ceilings.max_rules },
            "max_total_rows": { "type": "integer", "minimum": 1, "maximum": ceilings.max_total_rows }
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
    // add_rule, retract_rule, and the relation queries each read one of these
    // action-specific keys; a missing declaration would make the tool schema
    // reject the very fields the dispatcher parses.
    debug_assert!(properties.contains_key("rule"));
    debug_assert!(properties.contains_key("rule_id") && properties.contains_key("relation"));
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
            "description": "Maximum rows to return on query_relation (must not exceed the session's max_result_rows)."
        }),
    );
}

fn explain_limits_schema() -> serde_json::Value {
    let ceilings = explain_limit_ceilings();
    serde_json::json!({
        "type": "object",
        "description": "Optional Why-Not traversal bounds on explain_missing (may be raised up to explicit server ceilings).",
        "properties": {
            "max_work": { "type": "integer", "minimum": 1, "maximum": ceilings.max_work },
            "max_depth": { "type": "integer", "minimum": 1, "maximum": ceilings.max_depth },
            "max_reasons": { "type": "integer", "minimum": 1, "maximum": ceilings.max_reasons }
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
    server: &super::Server<'_>,
    registry: &mut Registry,
    raw: &str,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = match parse_arguments(raw) {
        Ok(arguments) => arguments,
        Err(error) => return super::structured_tool_error(error, server.diagnostics),
    };
    match execute_call(server.session, server.cache, registry, &arguments) {
        Ok(reply) => Ok(reply),
        Err(error) => super::structured_tool_error(error, server.diagnostics),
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

fn encode_reply(payload: serde_json::Value) -> Result<serde_json::Value, mneme_api::ApiError> {
    let text = serde_json::to_string(&payload).map_err(|_| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, "cannot encode result")
    })?;
    Ok(super::tool_result(&text, false))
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
        "open" => open_session(local_session, cache, registry, request).and_then(encode_reply),
        "close" => close_action(registry, request).and_then(encode_reply),
        _ => fenced_action(local_session, cache, registry, request),
    }
}

/// Run one action against a cached REPL session behind the retention fence.
///
/// Opening the caller workspace on every call keeps cached session state
/// usable only while its pinned eligibility generation is still current. The
/// same fence is checked again after the reply bytes are fixed, so a barrier
/// that advances mid-action never yields a reply built from ineligible data.
fn fenced_action(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    registry: &mut Registry,
    request: Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let entry = authorized_entry_mut(registry, session_id, &request.scope)?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    check_session_root(entry, &workspace)?;
    verify_eligibility(entry, &workspace)?;
    let reply =
        run_session_action(local_session, &mut workspace, entry, &request).and_then(encode_reply);
    // Compare after encoding, not just before reading the cache.
    verify_eligibility(entry, &workspace)?;
    reply
}

fn run_session_action(
    local_session: &mneme_api::LocalSession,
    workspace: &mut mneme_store::Workspace,
    entry: &mut Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    match request.action {
        "add_rule" => add_rule_action(entry, request),
        "retract_rule" => retract_rule_action(entry, request),
        "query_relation" => query_relation_action(entry, workspace, request),
        "explain_missing" => explain_missing_action(local_session, workspace, entry, request),
        "eclasses" => eclasses_action(entry, request),
        "extract" => extract_action(entry, request),
        "advance" => advance_action(entry, workspace, request),
        "status" => status_action(entry, request),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unsupported action {other}"
        ))),
    }
}

fn check_session_root(
    entry: &Entry,
    workspace: &mneme_store::Workspace,
) -> Result<(), mneme_api::ApiError> {
    if workspace.root() != entry.root.as_path() {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "session workspace does not match the caller workspace",
        ));
    }
    Ok(())
}

fn verify_eligibility(
    entry: &Entry,
    workspace: &mneme_store::Workspace,
) -> Result<(), mneme_api::ApiError> {
    verify_session(&entry.session, workspace)
}

fn verify_session(
    session: &mneme_datalog::ReplSession,
    workspace: &mneme_store::Workspace,
) -> Result<(), mneme_api::ApiError> {
    session
        .verify_eligibility(workspace)
        .map_err(mneme_api::ApiError::from_datalog)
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
    let session = initialize_session(local_session, &mut workspace, open)?;
    let summary = session_summary(&session)?;
    let limits = session.limits().clone();
    verify_session(&session, &workspace)?;
    let session_id = register_session(
        registry,
        request.scope,
        workspace.root().to_path_buf(),
        session,
    );
    Ok(open_session_reply(
        request.request_id,
        session_id,
        &summary,
        &limits,
    ))
}

fn session_summary(
    session: &mneme_datalog::ReplSession,
) -> Result<mneme_datalog::ReplStepSummary, mneme_api::ApiError> {
    session.summary().map_err(mneme_api::ApiError::from_datalog)
}

fn open_session_reply(
    request_id: &str,
    session_id: String,
    summary: &mneme_datalog::ReplStepSummary,
    limits: &mneme_datalog::ReplLimits,
) -> serde_json::Value {
    serde_json::json!({
        "requestId": request_id,
        "sessionId": session_id,
        "action": "open",
        "summary": summary_json(summary),
        "limits": limits_json(limits),
    })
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

fn initialize_session(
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
    root: std::path::PathBuf,
    session: mneme_datalog::ReplSession,
) -> String {
    registry.next_id = registry.next_id.saturating_add(1);
    let session_id = format!("datalog-repl-{}", registry.next_id);
    registry.sessions.insert(
        session_id.clone(),
        Entry {
            scope,
            root,
            session,
        },
    );
    session_id
}

fn add_rule_action(
    entry: &mut Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let rule_value = request
        .object
        .get("rule")
        .ok_or_else(|| mneme_api::ApiError::invalid("rule is required for add_rule"))?;
    let rule = crate::datalogcmd::parse_rule_json_with_egraph(rule_value)?;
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
    entry: &mut Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let rule_id = required_non_empty_str(request.object, "rule_id")?;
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
    entry: &mut Entry,
    workspace: &mut mneme_store::Workspace,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let relation = required_non_empty_str(request.object, "relation")?;
    let constants = parse_constants(request.object.get("constants"))?;
    let max_rows = entry.session.limits().per_step.max_result_rows;
    let rows = query_rows(request.object.get("limit"), max_rows)?;
    let mut query = mneme_datalog::Query::all(relation, rows);
    query.constants = constants;
    let result = entry
        .session
        .query_relation(Some(workspace), query)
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
    entry: &mut Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "eclasses",
        "eclasses": crate::datalogcmd::eclasses_json(entry.session.eclasses()),
    }))
}

fn advance_action(
    entry: &mut Entry,
    workspace: &mut mneme_store::Workspace,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let revision = parse_optional_revision(request.object.get("revision"))?;
    let summary = entry
        .session
        .advance_to_revision(workspace, revision)
        .map_err(mneme_api::ApiError::from_datalog)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "advance",
        "summary": summary_json(&summary),
    }))
}

fn status_action(
    entry: &mut Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let SessionStatus {
        summary,
        row_counts,
        rules,
    } = session_status(entry)?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "status",
        "summary": summary_json(&summary),
        "limits": limits_json(entry.session.limits()),
        "rules": rules,
        "relationRowCounts": row_counts,
    }))
}

struct SessionStatus {
    summary: mneme_datalog::ReplStepSummary,
    row_counts: std::collections::BTreeMap<String, u64>,
    rules: Vec<serde_json::Value>,
}

fn session_status(entry: &Entry) -> Result<SessionStatus, mneme_api::ApiError> {
    let summary = entry
        .session
        .summary()
        .map_err(mneme_api::ApiError::from_datalog)?;
    let row_counts = entry
        .session
        .relation_row_counts()
        .map_err(mneme_api::ApiError::from_datalog)?;
    let rules = rules_json(entry.session.rules());
    Ok(SessionStatus {
        summary,
        row_counts,
        rules,
    })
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
    // Closing releases no cached data and must work even after a barrier.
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
    crate::datalogcmd::valuejson::lower(value, crate::datalogcmd::valuejson::QUERY_INPUT)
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
    let requested = usize::try_from(rows)
        .map_err(|_| mneme_api::ApiError::invalid("limit exceeds platform range"))?;
    if requested > max_rows {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("limit ({requested}) exceeds session max_result_rows ({max_rows})"),
        ));
    }
    Ok(requested)
}

const LIMIT_FIELDS: [&str; 8] = [
    "max_work",
    "max_time_ms",
    "max_result_rows",
    "max_supports_per_fact",
    "max_recursion_depth",
    "max_total_work",
    "max_rules",
    "max_total_rows",
];

fn default_limits() -> mneme_datalog::ReplLimits {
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

/// Explicit hard server ceilings for `mneme_datalog_repl`.
///
/// Defaults stay conservative (matching `mneme memory query` CLI defaults),
/// while callers may explicitly raise limits up to these ceilings for
/// repository-scale code analysis without silent truncation.
fn ceiling_limits() -> mneme_datalog::ReplLimits {
    mneme_datalog::ReplLimits {
        per_step: mneme_datalog::Limits {
            max_work: 500_000_000,
            max_time_ms: 600_000,
            max_result_rows: 5_000_000,
            max_supports_per_fact: 64,
            max_recursion_depth: 256,
        },
        max_total_work: 1_000_000_000,
        max_rules: 256,
        max_total_rows: 10_000_000,
    }
}

fn limits_json(limits: &mneme_datalog::ReplLimits) -> serde_json::Value {
    serde_json::json!({
        "max_work": limits.per_step.max_work,
        "max_time_ms": limits.per_step.max_time_ms,
        "max_result_rows": limits.per_step.max_result_rows,
        "max_supports_per_fact": limits.per_step.max_supports_per_fact,
        "max_recursion_depth": limits.per_step.max_recursion_depth,
        "max_total_work": limits.max_total_work,
        "max_rules": limits.max_rules,
        "max_total_rows": limits.max_total_rows,
    })
}

fn parse_limits(
    value: Option<&serde_json::Value>,
) -> Result<mneme_datalog::ReplLimits, mneme_api::ApiError> {
    let defaults = default_limits();
    let Some(value) = value else {
        return Ok(defaults);
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("limits must be a JSON object"))?;
    check_limit_fields(object)?;
    let ceilings = ceiling_limits();
    let mut limits = defaults;
    apply_step_limits(&mut limits.per_step, &ceilings.per_step, object)?;
    apply_total_limits(&mut limits, &ceilings, object)?;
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
    ceilings: &mneme_datalog::Limits,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    if let Some(v) = bounded_u64(object, "max_work", ceilings.max_work)? {
        limits.max_work = v;
    }
    if let Some(v) = bounded_u128(object, "max_time_ms", ceilings.max_time_ms)? {
        limits.max_time_ms = v;
    }
    if let Some(v) = bounded_usize(object, "max_result_rows", ceilings.max_result_rows)? {
        limits.max_result_rows = v;
    }
    if let Some(v) = bounded_usize(
        object,
        "max_supports_per_fact",
        ceilings.max_supports_per_fact,
    )? {
        limits.max_supports_per_fact = v;
    }
    if let Some(v) = bounded_usize(object, "max_recursion_depth", ceilings.max_recursion_depth)? {
        limits.max_recursion_depth = v;
    }
    Ok(())
}

fn apply_total_limits(
    limits: &mut mneme_datalog::ReplLimits,
    ceilings: &mneme_datalog::ReplLimits,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    if let Some(v) = bounded_u64(object, "max_total_work", ceilings.max_total_work)? {
        limits.max_total_work = v;
    } else if limits.per_step.max_work > limits.max_total_work {
        // Raising per-step work without an explicit session total should not
        // silently starve the step at the conservative default total.
        limits.max_total_work = limits.per_step.max_work.min(ceilings.max_total_work);
    }
    if let Some(v) = bounded_u32(object, "max_rules", ceilings.max_rules)? {
        limits.max_rules = v;
    }
    if let Some(v) = bounded_u64(object, "max_total_rows", ceilings.max_total_rows)? {
        limits.max_total_rows = v;
    } else if let Ok(step_rows) = u64::try_from(limits.per_step.max_result_rows)
        && step_rows > limits.max_total_rows
    {
        limits.max_total_rows = step_rows.min(ceilings.max_total_rows);
    }
    Ok(())
}

fn bounded_u64(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    ceiling: u64,
) -> Result<Option<u64>, mneme_api::ApiError> {
    let Some(parsed) = positive_u64(object, field)? else {
        return Ok(None);
    };
    if parsed > ceiling {
        return Err(limit_ceiling_error(field, ceiling));
    }
    Ok(Some(parsed))
}

fn bounded_u128(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    ceiling: u128,
) -> Result<Option<u128>, mneme_api::ApiError> {
    let Some(parsed) = positive_u64(object, field)? else {
        return Ok(None);
    };
    let widened = u128::from(parsed);
    if widened > ceiling {
        return Err(limit_ceiling_error(field, ceiling));
    }
    Ok(Some(widened))
}

fn bounded_usize(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    ceiling: usize,
) -> Result<Option<usize>, mneme_api::ApiError> {
    let Some(parsed) = positive_u64(object, field)? else {
        return Ok(None);
    };
    let narrowed = usize::try_from(parsed)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds platform range")))?;
    if narrowed > ceiling {
        return Err(limit_ceiling_error(field, ceiling));
    }
    Ok(Some(narrowed))
}

fn bounded_u32(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    ceiling: u32,
) -> Result<Option<u32>, mneme_api::ApiError> {
    let Some(parsed) = positive_u64(object, field)? else {
        return Ok(None);
    };
    let narrowed = u32::try_from(parsed)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds u32 range")))?;
    if narrowed > ceiling {
        return Err(limit_ceiling_error(field, ceiling));
    }
    Ok(Some(narrowed))
}

fn limit_ceiling_error(field: &str, ceiling: impl std::fmt::Display) -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Limit,
        format!("{field} exceeds the hard REPL ceiling ({ceiling})"),
    )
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
    entry: &mut Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let target_raw = request
        .object
        .get("target")
        .ok_or_else(|| mneme_api::ApiError::invalid("target is required for extract"))?;
    let stratum = parse_stratum(request.object.get("stratum"))?;
    let weights = parse_cost_weights(request.object.get("cost_weights"))?;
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
    let target = parse_target_expr(target_raw)?;
    let extracted = if weights.is_empty() {
        entry
            .session
            .extract_expr(&target, stratum, &mneme_datalog::AstSizeCost)
    } else {
        entry
            .session
            .extract_expr(&target, stratum, &weighted_cost(weights))
    };
    extracted.map_err(mneme_api::ApiError::from_datalog)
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

fn parse_target_expr(
    target_raw: &serde_json::Value,
) -> Result<mneme_datalog::TermExpr, mneme_api::ApiError> {
    if let Some(text) = target_raw.as_str() {
        crate::datalogcmd::parse_extract_target(text)
            .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))
    } else {
        decode_json_value(target_raw).map(mneme_datalog::TermExpr::constant)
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
    workspace: &mut mneme_store::Workspace,
    entry: &Entry,
    request: &Request<'_>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let session_id = required_non_empty_str(request.object, "session_id")?;
    let input = parse_explain_input(request.object)?;
    let explanation = explain_missing_explanation(
        local_session,
        workspace,
        explanation_input(entry, request, input),
    )?;
    Ok(serde_json::json!({
        "requestId": request.request_id,
        "sessionId": session_id,
        "action": "explain_missing",
        "explanation": crate::datalogcmd::explain_missing_json(&explanation),
    }))
}

fn explanation_input<'a>(
    entry: &'a Entry,
    request: &Request<'_>,
    input: ExplainInput<'a>,
) -> ExplanationInput<'a> {
    ExplanationInput {
        build: BuildInput {
            scope: request.scope.clone(),
            context: entry.session.context(),
            rules: entry.session.rules().to_vec(),
            limits: entry.session.limits().per_step.clone(),
        },
        relation: input.relation,
        terms: input.terms,
        explain_limits: input.limits,
    }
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

struct ExplanationInput<'a> {
    build: BuildInput<'a>,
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
    let build = explanation_build(&mut service, local_session, input.build)?;
    explanation_for(
        &mut service,
        &build,
        input.relation,
        input.terms,
        input.explain_limits,
    )
}

fn explanation_build(
    service: &mut mneme_datalog::Service<'_>,
    local_session: &mneme_api::LocalSession,
    input: BuildInput<'_>,
) -> Result<mneme_datalog::Build, mneme_api::ApiError> {
    service
        .build(build_request(local_session, input))
        .map_err(mneme_api::ApiError::from_datalog)
}

fn explanation_for(
    service: &mut mneme_datalog::Service<'_>,
    build: &mneme_datalog::Build,
    relation: &str,
    terms: Vec<mneme_core::Value>,
    explain_limits: mneme_datalog::ExplainLimits,
) -> Result<mneme_datalog::MissingExplanation, mneme_api::ApiError> {
    let explanation = service
        .explain_missing_build(build, explain_request(relation, terms, explain_limits))
        .map_err(mneme_api::ApiError::from_datalog)?;
    debug_assert_eq!(explanation.context.scope, build.context().scope);
    debug_assert_eq!(explanation.served_revision, build.context().served_revision);
    Ok(explanation)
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

fn negative_predicates(rules: &[mneme_datalog::Rule]) -> impl Iterator<Item = &str> {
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

fn explain_limit_ceilings() -> mneme_datalog::ExplainLimits {
    mneme_datalog::ExplainLimits {
        max_work: 1_000_000,
        max_depth: 64,
        max_reasons: 512,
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
    let ceilings = explain_limit_ceilings();
    let mut limits = defaults;
    apply_explain_limits(&mut limits, &ceilings, object)?;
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
    ceilings: &mneme_datalog::ExplainLimits,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    if let Some(v) = bounded_u64(object, "max_work", ceilings.max_work)? {
        limits.max_work = v;
    }
    if let Some(v) = bounded_u32(object, "max_depth", ceilings.max_depth)? {
        limits.max_depth = v;
    }
    if let Some(v) = bounded_u32(object, "max_reasons", ceilings.max_reasons)? {
        limits.max_reasons = v;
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

#[cfg(test)]
mod tests {
    #[test]
    fn parse_limits_allows_raising_up_to_repo_scale_ceilings() -> Result<(), mneme_api::ApiError> {
        let defaults = super::parse_limits(None)?;
        assert_eq!(defaults, super::default_limits());

        let raised = super::parse_limits(Some(&serde_json::json!({
            "max_work": 500_000_000,
            "max_time_ms": 600_000,
            "max_result_rows": 3_000_000,
            "max_supports_per_fact": 1,
            "max_recursion_depth": 64,
            "max_total_work": 1_000_000_000,
            "max_rules": 128,
            "max_total_rows": 5_000_000
        })))?;
        assert_eq!(raised.per_step.max_work, 500_000_000);
        assert_eq!(raised.per_step.max_time_ms, 600_000);
        assert_eq!(raised.per_step.max_result_rows, 3_000_000);
        assert_eq!(raised.per_step.max_supports_per_fact, 1);
        assert_eq!(raised.per_step.max_recursion_depth, 64);
        assert_eq!(raised.max_total_work, 1_000_000_000);
        assert_eq!(raised.max_rules, 128);
        assert_eq!(raised.max_total_rows, 5_000_000);
        Ok(())
    }

    #[test]
    fn parse_limits_promotes_omitted_session_totals_when_step_raised()
    -> Result<(), mneme_api::ApiError> {
        let raised = super::parse_limits(Some(&serde_json::json!({
            "max_work": 25_000_000,
            "max_result_rows": 250_000
        })))?;
        assert_eq!(raised.per_step.max_work, 25_000_000);
        assert_eq!(raised.max_total_work, 25_000_000);
        assert_eq!(raised.per_step.max_result_rows, 250_000);
        assert_eq!(raised.max_total_rows, 250_000);

        let explicit = super::parse_limits(Some(&serde_json::json!({
            "max_work": 25_000_000,
            "max_total_work": 5_000_000
        })))?;
        assert_eq!(explicit.per_step.max_work, 25_000_000);
        assert_eq!(explicit.max_total_work, 5_000_000);
        Ok(())
    }

    #[test]
    fn parse_limits_rejects_values_above_server_ceilings() -> Result<(), Box<dyn std::error::Error>>
    {
        let ceilings = super::ceiling_limits();
        let over_time = u64::try_from(ceilings.per_step.max_time_ms)?.saturating_add(1);
        let over_rows = u64::try_from(ceilings.per_step.max_result_rows)?.saturating_add(1);
        let over_supports =
            u64::try_from(ceilings.per_step.max_supports_per_fact)?.saturating_add(1);
        let over_depth = u64::try_from(ceilings.per_step.max_recursion_depth)?.saturating_add(1);
        for (field, over) in [
            ("max_work", ceilings.per_step.max_work.saturating_add(1)),
            ("max_time_ms", over_time),
            ("max_result_rows", over_rows),
            ("max_supports_per_fact", over_supports),
            ("max_recursion_depth", over_depth),
            ("max_total_work", ceilings.max_total_work.saturating_add(1)),
            ("max_rules", u64::from(ceilings.max_rules).saturating_add(1)),
            ("max_total_rows", ceilings.max_total_rows.saturating_add(1)),
        ] {
            let mut map = serde_json::Map::new();
            map.insert(field.to_owned(), serde_json::json!(over));
            let err = super::parse_limits(Some(&serde_json::Value::Object(map)));
            assert!(
                matches!(err, Err(ref e) if e.code == mneme_api::ApiErrorCode::Limit),
                "{field}={over} must fail closed with Limit error, got {err:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn query_rows_respects_raised_session_bound_and_rejects_overflow()
    -> Result<(), mneme_api::ApiError> {
        assert_eq!(super::query_rows(None, 50_000)?, 100);
        assert_eq!(super::query_rows(None, 25)?, 25);
        assert_eq!(
            super::query_rows(Some(&serde_json::json!(25_000)), 50_000)?,
            25_000
        );
        let over = super::query_rows(Some(&serde_json::json!(50_001)), 50_000);
        assert!(matches!(
            over,
            Err(ref e) if e.code == mneme_api::ApiErrorCode::Limit
        ));
        Ok(())
    }

    #[test]
    fn explain_limits_allow_raising_and_reject_above_ceiling() -> Result<(), mneme_api::ApiError> {
        let raised = super::parse_explain_limits(Some(&serde_json::json!({
            "max_work": 500_000,
            "max_depth": 48,
            "max_reasons": 256
        })))?;
        assert_eq!(raised.max_work, 500_000);
        assert_eq!(raised.max_depth, 48);
        assert_eq!(raised.max_reasons, 256);

        let over = super::parse_explain_limits(Some(&serde_json::json!({
            "max_work": super::explain_limit_ceilings().max_work.saturating_add(1)
        })));
        assert!(matches!(
            over,
            Err(ref e) if e.code == mneme_api::ApiErrorCode::Limit
        ));
        Ok(())
    }
}
