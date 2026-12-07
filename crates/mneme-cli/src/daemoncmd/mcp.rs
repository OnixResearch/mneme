//! JSON-RPC 2.0 MCP dispatch shared by every daemon transport.
//!
//! A binding names the scopes one connection was admitted for. A command
//! whose scope is outside the binding is refused before execution, and the
//! command then runs on a session authorized for that one scope only, so no
//! argument, header or document member can widen what a connection reaches.

/// The MCP protocol revision this endpoint speaks.
const PROTOCOL_VERSION: &str = "2025-03-26";

/// JSON-RPC 2.0 parse error.
pub(super) const PARSE_ERROR: i64 = -32700;
/// JSON-RPC 2.0 invalid request.
pub(super) const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
/// JSON-RPC 2.0 internal error.
pub(super) const INTERNAL_ERROR: i64 = -32603;

/// What one connection may reach.
pub(super) struct Binding<'a> {
    pub(super) coordinator: &'a super::coordinator::Coordinator,
    pub(super) scopes: &'a std::collections::BTreeSet<mneme_core::ScopeId>,
}

/// A tool call that never reached execution.
enum Lowering {
    Unknown,
    Refused(mneme_api::ApiError),
}

/// Answer one message, or `None` for a notification.
pub(super) fn handle(
    binding: &Binding<'_>,
    message: &serde_json::Value,
) -> Option<serde_json::Value> {
    let Some(object) = message.as_object() else {
        let detail = if message.is_array() {
            "batch requests are not supported"
        } else {
            "request must be a JSON object"
        };
        return Some(error_frame(
            &serde_json::Value::Null,
            INVALID_REQUEST,
            detail,
        ));
    };
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
        return Some(error_frame(
            &serde_json::Value::Null,
            INVALID_REQUEST,
            "jsonrpc must be \"2.0\"",
        ));
    }
    // A request without an id is a notification and is never executed.
    let id = object.get("id")?;
    if !matches!(
        id,
        serde_json::Value::String(_) | serde_json::Value::Number(_) | serde_json::Value::Null
    ) {
        return Some(error_frame(
            &serde_json::Value::Null,
            INVALID_REQUEST,
            "id must be a string, number or null",
        ));
    }
    let Some(method) = object.get("method").and_then(serde_json::Value::as_str) else {
        return Some(error_frame(id, INVALID_REQUEST, "method must be a string"));
    };
    Some(match dispatch(binding, method, object.get("params")) {
        Ok(result) => serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, detail)) => error_frame(id, code, detail),
    })
}

/// One JSON-RPC error frame.
pub(super) fn error_frame(id: &serde_json::Value, code: i64, detail: &str) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": detail }
    })
}

fn dispatch(
    binding: &Binding<'_>,
    method: &str,
    params: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    match method {
        "initialize" => Ok(serde_json::json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mnemed", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(serde_json::json!({})),
        "tools/list" => Ok(serde_json::json!({ "tools": tools() })),
        "tools/call" => call_tool(binding, params),
        _ if method.starts_with("notifications/") => Ok(serde_json::json!({})),
        _ => Err((METHOD_NOT_FOUND, "method not found")),
    }
}

fn call_tool(
    binding: &Binding<'_>,
    params: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let params = params
        .and_then(serde_json::Value::as_object)
        .ok_or((INVALID_PARAMS, "params must be an object"))?;
    let name = params
        .get("name")
        .and_then(serde_json::Value::as_str)
        .ok_or((INVALID_PARAMS, "missing tool name"))?;
    let (command, canonical) = match lower(name, params.get("arguments"), binding.scopes) {
        Ok(lowered) => lowered,
        Err(Lowering::Unknown) => return Err((INVALID_PARAMS, "unknown tool")),
        Err(Lowering::Refused(error)) => return Ok(refusal(&error)),
    };
    let Some(scope) = bound_scope(binding.scopes, &command) else {
        return Ok(refusal(&mneme_api::ApiError::denied()));
    };
    let call = super::coordinator::Call {
        command: &command,
        canonical: &canonical,
    };
    Ok(tool_result(&binding.coordinator.execute(&scope, &call)))
}

/// The binding scope a command runs under, or `None` when it names another.
fn bound_scope(
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
    command: &mneme_api::ApiCommand,
) -> Option<mneme_core::ScopeId> {
    match command.scope() {
        Some(scope) => scopes.get(scope).cloned(),
        None => scopes.first().cloned(),
    }
}

/// One validated command and its request-identity-free cache text.
fn lower(
    name: &str,
    arguments: Option<&serde_json::Value>,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<(mneme_api::ApiCommand, String), Lowering> {
    let document = match name {
        "mneme_capabilities" => {
            let request_id = "mcp-capabilities".to_owned();
            let command = mneme_api::ApiCommand::Capabilities { request_id };
            return Ok((command, "capabilities".to_owned()));
        }
        "mneme_command" => command_document(arguments),
        "mneme_recall" => super::recall::lower(arguments, scopes),
        _ => return Err(Lowering::Unknown),
    }
    .map_err(Lowering::Refused)?;
    let command = mneme_api::ApiCommand::from_value(&document).map_err(Lowering::Refused)?;
    Ok((command, canonical_text(&document)))
}

/// The tagged command document one `mneme_command` call supplies.
fn command_document(
    arguments: Option<&serde_json::Value>,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let text = match arguments.and_then(|arguments| arguments.get("document")) {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(document @ serde_json::Value::Object(_)) => document.to_string(),
        _ => {
            return Err(mneme_api::ApiError::invalid(
                "mneme_command needs a document object or string",
            ));
        }
    };
    mneme_core::decode_document(&text).map_err(mneme_api::ApiError::from_diagnostic)
}

/// The document without its request identity, as stable text.
fn canonical_text(document: &mneme_core::Value) -> String {
    let Some(entries) = document.as_dictionary() else {
        return mneme_core::encode_document_string(document);
    };
    let mut entries = entries.clone();
    entries.remove(&mneme_core::Value::symbol("request-id"));
    mneme_core::encode_document_string(&mneme_core::Value::dictionary(entries))
}

fn refusal(error: &mneme_api::ApiError) -> serde_json::Value {
    tool_result(&mneme_api::CallResponse {
        value: mneme_api::error_document_for(error),
        ok: false,
    })
}

fn tool_result(response: &mneme_api::CallResponse) -> serde_json::Value {
    serde_json::json!({
        "content": [{
            "type": "text",
            "text": mneme_core::encode_document_string(&response.value),
        }],
        "isError": !response.ok,
    })
}

fn tools() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "name": "mneme_capabilities",
            "description": "Supported Mneme API versions, operations and modes.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        serde_json::json!({
            "name": "mneme_command",
            "description": "Execute one tagged mneme.agent-command document within this session's scope.",
            "inputSchema": {
                "type": "object",
                "properties": { "document": { "type": ["object", "string"] } },
                "required": ["document"],
                "additionalProperties": false
            }
        }),
        recall_tool(),
    ]
}

fn recall_tool() -> serde_json::Value {
    let string = serde_json::json!({ "type": "string" });
    let budget = serde_json::json!({ "type": "integer", "minimum": 0 });
    serde_json::json!({
        "name": "mneme_recall",
        "description": "Recall bounded, cited context within this session's scope (contract version 1).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "const": 1 },
                "request_id": string,
                "scope": string,
                "revision": string,
                "query": string,
                "at": string,
                "temporal": string,
                "modes": { "type": "array", "items": string },
                "max_items": budget,
                "max_context_bytes": budget,
                "max_quote_bytes": budget,
                "max_time_ms": budget
            },
            "required": ["contract_version", "request_id", "query", "at"],
            "additionalProperties": false
        }
    })
}
