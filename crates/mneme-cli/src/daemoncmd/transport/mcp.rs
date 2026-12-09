//! JSON-RPC 2.0 MCP dispatch shared by every daemon transport.
//!
//! A binding names the scopes one connection was admitted for. A command
//! whose scope is outside the binding is refused before execution, and the
//! command then runs on a session authorized for that one scope only, so no
//! argument, header or document member can widen what a connection reaches.
//! A transport that already admitted its one scope passes that admission in,
//! so the session is read once per request; otherwise the command's scope is
//! admitted here, once.
//! A tool answer arrives already encoded, once, within its budget; the frame
//! around it is measured without materializing its encoding, and one that
//! would exceed [`MAX_MESSAGE_BYTES`] is replaced by a JSON-RPC error that is
//! itself bounded (its id, then its detail, are dropped if they do not fit).

/// The MCP protocol revision this endpoint speaks.
const PROTOCOL_VERSION: &str = "2025-03-26";

/// Largest encoded answer either transport sends; below the Unix frame limit
/// with room for its envelope.
pub(super) const MAX_MESSAGE_BYTES: u64 = 4 * 1024 * 1024 - 4 * 1024;

/// JSON-RPC 2.0 parse error.
pub(super) const PARSE_ERROR: i64 = -32700;
/// JSON-RPC 2.0 invalid request.
pub(super) const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;
/// JSON-RPC 2.0 internal error.
pub(super) const INTERNAL_ERROR: i64 = -32603;

/// Whether a connection may execute mutating commands in its bound scopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum Access {
    /// Only read-only operations are permitted.
    ReadOnly,
    /// Both read and write operations are permitted.
    ReadWrite,
}

/// What one connection may reach.
pub(super) struct Binding<'a> {
    pub(super) coordinator: &'a super::coordinator::Daemon,
    pub(super) scopes: &'a std::collections::BTreeSet<mneme_core::ScopeId>,
    /// The admission the transport already holds for its one scope.
    pub(super) admitted: Option<&'a super::coordinator::Admission>,
    pub(super) deadline: &'a super::wire::Deadline,
    pub(super) access: Access,
    pub(super) clock: &'a dyn mneme_store::Clock,
    pub(super) policy: Option<&'a super::capability::Policy>,
    pub(super) capability: Option<&'a super::capability::Presented>,
}

/// One answer, `None` for a notification, and the fence its delivery holds.
pub(super) struct Reply {
    pub(super) frame: Option<serde_json::Value>,
    pub(super) fence: super::coordinator::Fence,
}

impl From<Option<serde_json::Value>> for Reply {
    /// A reply that holds no fence.
    fn from(frame: Option<serde_json::Value>) -> Self {
        Self {
            frame,
            fence: super::coordinator::Fence::default(),
        }
    }
}

/// A tool call that never reached execution.
enum Lowering {
    Unknown,
    Refused(mneme_api::ApiError),
}

/// Answer one message, or `None` for a notification.
///
/// The returned fence must be held until the frame has been written.
pub(super) fn handle(binding: &Binding<'_>, message: &serde_json::Value) -> Reply {
    let Some(object) = message.as_object() else {
        let detail = if message.is_array() {
            "batch requests are not supported"
        } else {
            "request must be a JSON object"
        };
        return Reply::from(Some(error_frame(
            &serde_json::Value::Null,
            INVALID_REQUEST,
            detail,
        )));
    };
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
        return Reply::from(Some(error_frame(
            &serde_json::Value::Null,
            INVALID_REQUEST,
            "jsonrpc must be \"2.0\"",
        )));
    }
    // A request without an id is a notification and is never executed.
    let Some(id) = object.get("id") else {
        return Reply::from(None);
    };
    if !matches!(
        id,
        serde_json::Value::String(_) | serde_json::Value::Number(_) | serde_json::Value::Null
    ) {
        return Reply::from(Some(error_frame(
            &serde_json::Value::Null,
            INVALID_REQUEST,
            "id must be a string, number or null",
        )));
    }
    debug_assert!(
        !id.is_boolean(),
        "id passed the string, number or null check"
    );
    let Some(method) = object.get("method").and_then(serde_json::Value::as_str) else {
        let frame = error_frame(id, INVALID_REQUEST, "method must be a string");
        return Reply::from(Some(frame));
    };
    let (frame, fence) = match dispatch(binding, method, object.get("params")) {
        Ok((result, fence)) => (
            serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            fence,
        ),
        Err((code, detail)) => (
            error_frame(id, code, detail),
            super::coordinator::Fence::default(),
        ),
    };
    let frame = if super::protocol::fits(&frame, MAX_MESSAGE_BYTES) {
        frame
    } else {
        error_frame(
            id,
            INTERNAL_ERROR,
            "the result exceeds the daemon's response limit",
        )
    };
    debug_assert!(frame.is_object(), "a reply frame is a JSON object");
    Reply {
        frame: Some(frame),
        fence,
    }
}

/// One JSON-RPC error frame within [`MAX_MESSAGE_BYTES`]: an id or detail too
/// large to fit is replaced by `null` and a fixed detail.
pub(super) fn error_frame(id: &serde_json::Value, code: i64, detail: &str) -> serde_json::Value {
    let frame = |id: &serde_json::Value, detail: &str| {
        let frame = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": detail }
        });
        debug_assert!(
            frame.get("error").is_some(),
            "an error frame carries its error"
        );
        debug_assert!(
            frame.get("jsonrpc").is_some(),
            "an error frame names the protocol"
        );
        super::protocol::fits(&frame, MAX_MESSAGE_BYTES).then_some(frame)
    };
    let anonymous = serde_json::Value::Null;
    frame(id, detail)
        .or_else(|| frame(&anonymous, detail))
        .unwrap_or_else(|| {
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": anonymous,
                "error": { "code": code, "message": "the error exceeds the daemon's response limit" }
            })
        })
}

fn dispatch(
    binding: &Binding<'_>,
    method: &str,
    params: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let result = match method {
        "initialize" => Ok(serde_json::json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mnemed", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(serde_json::json!({})),
        "tools/list" => Ok(serde_json::json!({ "tools": tools() })),
        "tools/call" => return call_tool(binding, params),
        _ if method.starts_with("notifications/") => Ok(serde_json::json!({})),
        _ => Err((METHOD_NOT_FOUND, "method not found")),
    };
    result.map(|value| (value, super::coordinator::Fence::default()))
}

fn call_tool(
    binding: &Binding<'_>,
    params: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let unfenced = |value| Ok((value, super::coordinator::Fence::default()));
    let params = params
        .and_then(serde_json::Value::as_object)
        .ok_or((INVALID_PARAMS, "params must be an object"))?;
    let name = params
        .get("name")
        .and_then(serde_json::Value::as_str)
        .ok_or((INVALID_PARAMS, "missing tool name"))?;
    if name == super::context::TOOL_NAME {
        return call_compile_context(binding, params.get("arguments"));
    }
    if mneme_cli::branches::mcp::is_tool(name) {
        return call_branch(binding, name, params.get("arguments"));
    }
    if mneme_cli::playbooks::mcp::is_tool(name) {
        return call_playbook(binding, name, params.get("arguments"));
    }
    if mneme_cli::watches::mcp::is_tool(name) {
        return call_watch(binding, name, params.get("arguments"));
    }
    if mneme_cli::scopepolicy::mcp::is_tool(name) {
        return call_scope_policy(binding, name, params.get("arguments"));
    }
    let (command, canonical) = match lower(name, params.get("arguments"), binding.scopes) {
        Ok(lowered) => lowered,
        Err(Lowering::Unknown) => return Err((INVALID_PARAMS, "unknown tool")),
        Err(Lowering::Refused(error)) => return unfenced(refusal(&error)),
    };
    let Some(scope) = bound_scope(binding, &command) else {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    };
    if binding.access == Access::ReadOnly && super::coordinator::is_write_command(&command) {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    debug_assert!(
        binding.scopes.contains(&scope),
        "the scope is bound to the connection"
    );
    let required = super::capability::required_authority(&command);
    if let Some(policy) = binding.policy
        && let Err(detail) = policy.authorize(binding.capability, &scope, required)
    {
        return unfenced(refusal(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            detail,
        )));
    }
    let fresh;
    let admission = match binding
        .admitted
        .filter(|admitted| admitted.scope() == &scope)
    {
        Some(admitted) => admitted,
        None => match binding.coordinator.admit(&scope) {
            Ok(admitted) => {
                fresh = admitted;
                &fresh
            }
            Err(error) => return unfenced(refusal(&error)),
        },
    };
    debug_assert_eq!(
        admission.scope(),
        &scope,
        "the admission serves the command's scope"
    );
    let call = super::coordinator::Call {
        command: &command,
        canonical: &canonical,
        deadline: binding.deadline,
    };
    let answer = binding.coordinator.execute(admission, &call);
    Ok((tool_result(answer.text, answer.ok), answer.fence))
}

fn call_compile_context(
    binding: &Binding<'_>,
    arguments: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let unfenced = |value| Ok((value, super::coordinator::Fence::default()));
    let request = match super::context::Request::parse(arguments, binding.scopes, binding.clock) {
        Ok(request) => request,
        Err(error) => return unfenced(refusal(&error)),
    };
    if !binding.scopes.contains(&request.scope) {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    if let Some(policy) = binding.policy
        && let Err(detail) = policy.authorize(
            binding.capability,
            &request.scope,
            mneme_sync::CapabilityAuthority::ReadOnly,
        )
    {
        return unfenced(refusal(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            detail,
        )));
    }
    let fresh;
    let admission = match binding
        .admitted
        .filter(|admitted| admitted.scope() == &request.scope)
    {
        Some(admitted) => admitted,
        None => match binding.coordinator.admit(&request.scope) {
            Ok(admitted) => {
                fresh = admitted;
                &fresh
            }
            Err(error) => return unfenced(refusal(&error)),
        },
    };
    let answer = binding
        .coordinator
        .compile_context(admission, &request, binding.deadline);
    Ok((tool_result(answer.text, answer.ok), answer.fence))
}

fn call_branch(
    binding: &Binding<'_>,
    name: &str,
    arguments: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let unfenced = |value| Ok((value, super::coordinator::Fence::default()));
    let call = match mneme_cli::branches::mcp::parse_call(
        name,
        arguments,
        mneme_cli::branches::mcp::ScopeBinding::Bound(binding.scopes),
    ) {
        Ok(call) => call,
        Err(error) => return unfenced(refusal(&error)),
    };
    if !binding.scopes.contains(&call.scope) {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    if call.is_write() && binding.access == Access::ReadOnly {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    let required = if call.is_write() {
        mneme_sync::CapabilityAuthority::SyncPush
    } else {
        mneme_sync::CapabilityAuthority::ReadOnly
    };
    if let Some(policy) = binding.policy
        && let Err(detail) = policy.authorize(binding.capability, &call.scope, required)
    {
        return unfenced(refusal(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            detail,
        )));
    }
    let fresh;
    let admission = match binding
        .admitted
        .filter(|admitted| admitted.scope() == &call.scope)
    {
        Some(admitted) => admitted,
        None => match binding.coordinator.admit(&call.scope) {
            Ok(admitted) => {
                fresh = admitted;
                &fresh
            }
            Err(error) => return unfenced(refusal(&error)),
        },
    };
    let answer = if call.is_write() {
        binding
            .coordinator
            .write_branch(&call.scope, &call, binding.deadline)
    } else {
        binding
            .coordinator
            .read_branch(admission, &call, binding.deadline)
    };
    Ok((tool_result(answer.text, answer.ok), answer.fence))
}

fn call_playbook(
    binding: &Binding<'_>,
    name: &str,
    arguments: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let unfenced = |value| Ok((value, super::coordinator::Fence::default()));
    let call = match mneme_cli::playbooks::mcp::parse_call(
        name,
        arguments,
        mneme_cli::branches::mcp::ScopeBinding::Bound(binding.scopes),
    ) {
        Ok(call) => call,
        Err(error) => return unfenced(refusal(&error)),
    };
    if !binding.scopes.contains(&call.scope) {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    if call.is_write() && binding.access == Access::ReadOnly {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    let required = if call.is_write() {
        mneme_sync::CapabilityAuthority::SyncPush
    } else {
        mneme_sync::CapabilityAuthority::ReadOnly
    };
    if let Some(policy) = binding.policy
        && let Err(detail) = policy.authorize(binding.capability, &call.scope, required)
    {
        return unfenced(refusal(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            detail,
        )));
    }
    let fresh;
    let admission = match binding
        .admitted
        .filter(|admitted| admitted.scope() == &call.scope)
    {
        Some(admitted) => admitted,
        None => match binding.coordinator.admit(&call.scope) {
            Ok(admitted) => {
                fresh = admitted;
                &fresh
            }
            Err(error) => return unfenced(refusal(&error)),
        },
    };
    let answer = if call.is_write() {
        binding
            .coordinator
            .write_playbook(&call.scope, &call, binding.deadline)
    } else {
        binding
            .coordinator
            .read_playbook(admission, &call, binding.deadline)
    };
    Ok((tool_result(answer.text, answer.ok), answer.fence))
}

fn call_watch(
    binding: &Binding<'_>,
    name: &str,
    arguments: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let unfenced = |value| Ok((value, super::coordinator::Fence::default()));
    let call = match mneme_cli::watches::mcp::parse_call(
        name,
        arguments,
        mneme_cli::branches::mcp::ScopeBinding::Bound(binding.scopes),
    ) {
        Ok(call) => call,
        Err(error) => return unfenced(refusal(&error)),
    };
    if !binding.scopes.contains(&call.request.scope) {
        return unfenced(refusal(&mneme_api::ApiError::denied()));
    }
    if let Some(policy) = binding.policy
        && let Err(detail) = policy.authorize(
            binding.capability,
            &call.request.scope,
            mneme_sync::CapabilityAuthority::ReadOnly,
        )
    {
        return unfenced(refusal(&mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            detail,
        )));
    }
    let fresh;
    let admission = match binding
        .admitted
        .filter(|admitted| admitted.scope() == &call.request.scope)
    {
        Some(admitted) => admitted,
        None => match binding.coordinator.admit(&call.request.scope) {
            Ok(admitted) => {
                fresh = admitted;
                &fresh
            }
            Err(error) => return unfenced(refusal(&error)),
        },
    };
    let answer = binding
        .coordinator
        .poll_watch(admission, &call, binding.deadline);
    Ok((tool_result(answer.text, answer.ok), answer.fence))
}

fn call_scope_policy(
    binding: &Binding<'_>,
    name: &str,
    arguments: Option<&serde_json::Value>,
) -> Result<(serde_json::Value, super::coordinator::Fence), (i64, &'static str)> {
    let unfenced = |value| Ok((value, super::coordinator::Fence::default()));
    let call = match mneme_cli::scopepolicy::mcp::parse_call(
        name,
        arguments,
        mneme_cli::branches::mcp::ScopeBinding::Bound(binding.scopes),
    ) {
        Ok(call) => call,
        Err(error) => return unfenced(refusal(&error)),
    };
    match call {
        mneme_cli::scopepolicy::mcp::ParsedScopePolicyCall::ScopeTier(tier_call) => {
            if !binding.scopes.contains(&tier_call.scope) {
                return unfenced(refusal(&mneme_api::ApiError::denied()));
            }
            if let Some(policy) = binding.policy
                && let Err(detail) = policy.authorize(
                    binding.capability,
                    &tier_call.scope,
                    mneme_sync::CapabilityAuthority::ReadOnly,
                )
            {
                return unfenced(refusal(&mneme_api::ApiError::new(
                    mneme_api::ApiErrorCode::Denied,
                    detail,
                )));
            }
            let fresh;
            let admission = match binding
                .admitted
                .filter(|admitted| admitted.scope() == &tier_call.scope)
            {
                Some(admitted) => admitted,
                None => match binding.coordinator.admit(&tier_call.scope) {
                    Ok(admitted) => {
                        fresh = admitted;
                        &fresh
                    }
                    Err(error) => return unfenced(refusal(&error)),
                },
            };
            let answer =
                binding
                    .coordinator
                    .read_scope_tier(admission, &tier_call, binding.deadline);
            Ok((tool_result(answer.text, answer.ok), answer.fence))
        }
        mneme_cli::scopepolicy::mcp::ParsedScopePolicyCall::PromoteClaim(promote_call) => {
            if !binding.scopes.contains(&promote_call.source_scope)
                || !binding.scopes.contains(&promote_call.target_scope)
            {
                return unfenced(refusal(&mneme_api::ApiError::denied()));
            }
            if binding.access == Access::ReadOnly {
                return unfenced(refusal(&mneme_api::ApiError::denied()));
            }
            if let Some(policy) = binding.policy {
                for scope in [&promote_call.source_scope, &promote_call.target_scope] {
                    if let Err(detail) = policy.authorize(
                        binding.capability,
                        scope,
                        mneme_sync::CapabilityAuthority::SyncPush,
                    ) {
                        return unfenced(refusal(&mneme_api::ApiError::new(
                            mneme_api::ApiErrorCode::Denied,
                            detail,
                        )));
                    }
                }
            }
            for scope in [&promote_call.source_scope, &promote_call.target_scope] {
                if let Err(error) = binding.coordinator.admit(scope) {
                    return unfenced(refusal(&error));
                }
            }
            let answer = binding
                .coordinator
                .write_promote_claim(&promote_call, binding.deadline);
            Ok((tool_result(answer.text, answer.ok), answer.fence))
        }
    }
}

/// The binding scope a command runs under, or `None` when it names another.
fn bound_scope(
    binding: &Binding<'_>,
    command: &mneme_api::ApiCommand,
) -> Option<mneme_core::ScopeId> {
    match command.scope() {
        Some(scope) => binding.scopes.get(scope).cloned(),
        None => {
            if let Some(policy) = binding.policy
                && binding.capability.is_some()
                && let Some(authorized) = binding.scopes.iter().find(|scope| {
                    policy
                        .authorize(
                            binding.capability,
                            scope,
                            mneme_sync::CapabilityAuthority::ReadOnly,
                        )
                        .is_ok()
                })
            {
                return Some(authorized.clone());
            }
            binding.scopes.first().cloned()
        }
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
        None
        | Some(
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::Array(_),
        ) => {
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
    let document = mneme_api::error_document_for(error);
    tool_result(mneme_core::encode_document_string(&document), false)
}

/// A tool result carrying one already encoded document.
fn tool_result(text: String, ok: bool) -> serde_json::Value {
    serde_json::json!({
        "content": [{ "type": "text", "text": text }],
        "isError": !ok,
    })
}

fn tools() -> Vec<serde_json::Value> {
    let mut all = vec![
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
        super::context::tool(),
    ];
    all.extend(mneme_cli::branches::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Optional,
    ));
    all.extend(mneme_cli::playbooks::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Optional,
    ));
    all.extend(mneme_cli::watches::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Optional,
    ));
    all.extend(mneme_cli::scopepolicy::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Optional,
    ));
    all
}

fn recall_tool() -> serde_json::Value {
    let string = serde_json::json!({ "type": "string" });
    let budget = serde_json::json!({ "type": "integer", "minimum": 0 });
    let flag = serde_json::json!({ "type": "boolean" });
    debug_assert!(
        string.get("type").is_some(),
        "the string schema names its type"
    );
    debug_assert!(
        budget.get("minimum").is_some(),
        "the budget schema carries its minimum"
    );
    let mut properties = serde_json::Map::from_iter([
        (
            "contract_version".to_owned(),
            serde_json::json!({ "const": 1 }),
        ),
        ("request_id".to_owned(), string.clone()),
        ("scope".to_owned(), string.clone()),
        ("revision".to_owned(), string.clone()),
        ("query".to_owned(), string.clone()),
        ("at".to_owned(), string.clone()),
        ("temporal".to_owned(), string.clone()),
        (
            "modes".to_owned(),
            serde_json::json!({ "type": "array", "items": string }),
        ),
        ("allow_stale".to_owned(), flag.clone()),
        ("allow_fallback".to_owned(), flag.clone()),
        ("allow_partial".to_owned(), flag.clone()),
        ("include_disputed".to_owned(), flag.clone()),
        ("include_hypothetical".to_owned(), flag),
        ("max_items".to_owned(), budget.clone()),
        ("max_context_bytes".to_owned(), budget.clone()),
        ("max_quote_bytes".to_owned(), budget.clone()),
        ("max_time_ms".to_owned(), budget),
    ]);
    for (name, schema) in mneme_cli::recallopts::recall_option_schema_properties(
        mneme_cli::recallopts::BudgetEncoding::JsonInteger,
    ) {
        properties.insert(name.to_owned(), schema);
    }
    serde_json::json!({
        "name": "mneme_recall",
        "description": "Recall bounded, cited context within this session's scope (contract version 1, with optional Wave 6/7 BM25F/bitemporal/query-budget/vector-shard options).",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(properties),
            "required": ["contract_version", "request_id", "query", "at"],
            "additionalProperties": false
        }
    })
}
