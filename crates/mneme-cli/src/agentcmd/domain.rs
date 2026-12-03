//! Typed MCP tools for Global-Workspace (`#83`) and indexed SQLite metadata (`#89`).
//!
//! Every call re-reads the `LocalSession` file and enforces scope authorization
//! before opening the workspace, rejecting duplicate JSON keys and unknown
//! properties fail-closed.

use mneme_cli::globalworkspace;

const CONTRACT_VERSION: u64 = 1;
const DEFAULT_WORKSPACE_MAX_ITEMS: u64 = 8;
const DEFAULT_WORKSPACE_MAX_BYTES: u64 = 4096;
const DEFAULT_REVIEW_POLICY: &str = "mcp-consolidation-review-v1";

pub(super) const TOOL_WORKSPACE_QUERY: &str = "mneme_workspace_query";
pub(super) const TOOL_PROPOSE_CONSOLIDATION: &str = "mneme_propose_consolidation";
pub(super) const TOOL_REVIEW_CONSOLIDATION: &str = "mneme_review_consolidation";
pub(super) const TOOL_ENTITY_FIND: &str = "mneme_entity_find";
pub(super) const TOOL_DOCUMENT_LIST: &str = "mneme_document_list";
pub(super) const TOOL_CHECK_DSL: &str = "mneme_check_dsl";
pub(super) const TOOL_BITEMPORAL_DIFF: &str = "mneme_bitemporal_diff";

/// Whether `name` is one of this module's typed domain tools.
pub(super) fn is_tool(name: &str) -> bool {
    matches!(
        name,
        TOOL_WORKSPACE_QUERY
            | TOOL_PROPOSE_CONSOLIDATION
            | TOOL_REVIEW_CONSOLIDATION
            | TOOL_ENTITY_FIND
            | TOOL_DOCUMENT_LIST
            | TOOL_CHECK_DSL
            | TOOL_BITEMPORAL_DIFF
    )
}

/// JSON Schemas advertised by `tools/list` for Global-Workspace, DSL, diff, and indexed metadata tools.
pub(super) fn tools() -> Vec<serde_json::Value> {
    vec![
        workspace_query_tool(),
        propose_consolidation_tool(),
        review_consolidation_tool(),
        entity_find_tool(),
        document_list_tool(),
        check_dsl_tool(),
        bitemporal_diff_tool(),
    ]
}

/// Execute one Global-Workspace or indexed metadata MCP tool call.
pub(super) fn call(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    raw: &str,
    name: &str,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = match super::typed::raw_arguments(raw) {
        Some(text) => match serde_json::from_str::<super::typed::UniqueJson>(text) {
            Ok(super::typed::UniqueJson(value)) => value,
            Err(_) => {
                return error_result(mneme_api::ApiError::invalid(
                    "domain tool arguments must be valid JSON without duplicate members",
                ));
            }
        },
        None => {
            return error_result(mneme_api::ApiError::invalid(
                "domain tool arguments must be one unambiguous JSON object",
            ));
        }
    };

    match execute_call(session_path, cache, name, &arguments) {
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
    name: &str,
    arguments: &serde_json::Value,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let object = arguments
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("arguments must be a JSON object"))?;
    check_allowed_fields(name, object)?;
    check_contract_version(object)?;

    let request_id = required_non_empty_str(object, "request_id")?;
    let scope_text = required_non_empty_str(object, "scope")?;
    let scope = crate::parse_scope_id(scope_text)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;

    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&scope)?;

    match name {
        TOOL_WORKSPACE_QUERY => {
            run_workspace_query(&local_session, cache, request_id, scope, object)
        }
        TOOL_PROPOSE_CONSOLIDATION => {
            run_propose_consolidation(&local_session, cache, request_id, scope, object)
        }
        TOOL_REVIEW_CONSOLIDATION => {
            run_review_consolidation(&local_session, cache, request_id, scope, object)
        }
        TOOL_ENTITY_FIND => run_entity_find(&local_session, cache, request_id, scope, object),
        TOOL_DOCUMENT_LIST => run_document_list(&local_session, cache, request_id, scope, object),
        TOOL_CHECK_DSL => run_check_dsl(&local_session, request_id, scope, object),
        TOOL_BITEMPORAL_DIFF => run_bitemporal_diff(&local_session, request_id, scope, object),
        _ => Err(mneme_api::ApiError::invalid(format!(
            "unsupported domain tool {name}"
        ))),
    }
}

fn run_workspace_query(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let query = required_str(object, "query")?.to_owned();
    let at = parse_optional_timestamp(object.get("at"))?;
    let max_items =
        optional_positive_u64(object, "max_items")?.unwrap_or(DEFAULT_WORKSPACE_MAX_ITEMS);
    let max_bytes =
        optional_positive_u64(object, "max_bytes")?.unwrap_or(DEFAULT_WORKSPACE_MAX_BYTES);
    let should_include_disputed = optional_bool(object, "include_disputed")?.unwrap_or(false);
    let actor = optional_non_empty_str(object, "actor")?
        .unwrap_or(local_session.principal.as_str())
        .to_owned();
    let disputed_policy = if should_include_disputed {
        globalworkspace::DisputedPolicy::Include
    } else {
        globalworkspace::DisputedPolicy::Exclude
    };

    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let bounded = globalworkspace::workspace_query(
        &mut workspace,
        &globalworkspace::WorkspaceQueryRequest {
            query,
            scope: Some(scope),
            at,
            max_items,
            max_bytes,
            disputed_policy,
            actor,
        },
    )
    .map_err(gw_api_error)?;
    let response: serde_json::Value =
        serde_json::from_str(&bounded.serialized_json).map_err(|error| {
            mneme_api::ApiError::invalid(format!("invalid workspace response: {error}"))
        })?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "result": response,
    }))
}

fn run_propose_consolidation(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let proposal_value = object
        .get("proposal")
        .ok_or_else(|| mneme_api::ApiError::invalid("proposal object is required"))?;
    let mut input: globalworkspace::ProvisionalConsolidationInput =
        serde_json::from_value(proposal_value.clone()).map_err(|error| {
            mneme_api::ApiError::invalid(format!("invalid proposal payload: {error}"))
        })?;
    let input_scope = crate::parse_scope_id(&input.scope)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    if input_scope != scope {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "proposal.scope must match the authorized tool scope",
        ));
    }
    input.scope = scope.to_string();
    let at = parse_optional_timestamp(object.get("at"))?;
    let actor = optional_non_empty_str(object, "actor")?
        .unwrap_or(local_session.principal.as_str())
        .to_owned();
    let idempotency_key = optional_non_empty_str(object, "idempotency_key")?.map(ToOwned::to_owned);

    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let receipt = globalworkspace::propose_consolidation(
        &mut workspace,
        &globalworkspace::ProposeConsolidationRequest {
            input,
            actor,
            idempotency_key,
            at,
        },
    )
    .map_err(gw_api_error)?;
    let receipt_json = serde_json::to_value(&receipt)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "receipt": receipt_json,
    }))
}

fn run_review_consolidation(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let proposal_hex = required_non_empty_str(object, "proposal_id")?;
    let proposal_id = mneme_core::RecordId::from_hex(proposal_hex)
        .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))?;
    let action_text = required_non_empty_str(object, "action")?;
    let action = match action_text {
        "validate" => globalworkspace::ReviewAction::Validate,
        "promote" => globalworkspace::ReviewAction::Promote,
        "reject" => globalworkspace::ReviewAction::Reject,
        other => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported review action {other:?}; expected validate, promote, or reject"
            )));
        }
    };
    let at = parse_optional_timestamp(object.get("at"))?;
    let actor = optional_non_empty_str(object, "actor")?
        .unwrap_or(local_session.principal.as_str())
        .to_owned();
    let policy = optional_non_empty_str(object, "policy")?
        .unwrap_or(DEFAULT_REVIEW_POLICY)
        .to_owned();
    let rationale = match optional_non_empty_str(object, "rationale")? {
        Some(text) => text.to_owned(),
        None => match action {
            globalworkspace::ReviewAction::Validate => {
                "read-only provisional consolidation validation".to_owned()
            }
            globalworkspace::ReviewAction::Promote => {
                "explicit operator promotion of validated provisional consolidation proposal"
                    .to_owned()
            }
            globalworkspace::ReviewAction::Reject => {
                "explicit operator rejection of provisional consolidation proposal".to_owned()
            }
        },
    };
    let idempotency_key = optional_non_empty_str(object, "idempotency_key")?.map(ToOwned::to_owned);

    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    // Fail closed if the target proposal does not exist in the authorized scope.
    let target = workspace
        .current_record(proposal_id)
        .map_err(mneme_api::ApiError::from_store)?
        .ok_or_else(mneme_api::ApiError::missing)?;
    if target.scope != scope {
        return Err(mneme_api::ApiError::missing());
    }

    let receipt = globalworkspace::review_consolidation(
        &mut workspace,
        &globalworkspace::ReviewConsolidationRequest {
            proposal_id,
            action,
            actor,
            policy,
            rationale,
            at,
            idempotency_key,
        },
    )
    .map_err(gw_api_error)?;
    let receipt_json = serde_json::to_value(&receipt)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "receipt": receipt_json,
    }))
}

fn run_entity_find(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let external_id = optional_non_empty_str(object, "external_id")?.map(ToOwned::to_owned);
    let entity_type = optional_non_empty_str(object, "entity_type")?.map(ToOwned::to_owned);
    let after = match optional_non_empty_str(object, "after")? {
        Some(hex) => Some(
            mneme_core::RecordId::from_hex(hex)
                .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))?,
        ),
        None => None,
    };
    let limit = optional_positive_u32(object, "limit")?;

    let workspace = open_workspace(&local_session.workspace_root, cache)?;
    let page = workspace
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(scope),
            entity_type,
            external_id,
            after,
            limit,
        })
        .map_err(mneme_api::ApiError::from_store)?;
    let entities = page
        .items
        .iter()
        .map(|entity| {
            serde_json::json!({
                "recordId": entity.record_id.to_hex(),
                "revisionId": entity.revision_id.to_hex(),
                "scope": entity.scope.to_string(),
                "entityType": entity.entity_type,
                "label": entity.label,
                "externalId": entity.external_id,
            })
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "requestId": request_id,
        "entities": entities,
        "hasMore": page.has_more,
        "nextAfter": page.next_after.map(|id| id.to_hex()),
    }))
}

fn run_document_list(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let path = optional_non_empty_str(object, "path")?.map(ToOwned::to_owned);
    let after = match optional_non_empty_str(object, "after")? {
        Some(hex) => Some(
            mneme_core::RecordId::from_hex(hex)
                .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))?,
        ),
        None => None,
    };
    let limit = optional_positive_u32(object, "limit")?;

    let workspace = open_workspace(&local_session.workspace_root, cache)?;
    let page = workspace
        .query_documents(&mneme_store::DocumentQuery {
            scope: Some(scope),
            path,
            after,
            limit,
        })
        .map_err(mneme_api::ApiError::from_store)?;
    let documents = page
        .items
        .iter()
        .map(|doc| {
            serde_json::json!({
                "recordId": doc.record_id.to_hex(),
                "revisionId": doc.revision_id.to_hex(),
                "scope": doc.scope.to_string(),
                "path": doc.path,
                "title": doc.title,
                "sourceRevisionId": doc.source_revision_id.map(|id| id.to_hex()),
            })
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "requestId": request_id,
        "documents": documents,
        "hasMore": page.has_more,
        "nextAfter": page.next_after.map(|id| id.to_hex()),
    }))
}

fn check_allowed_fields(
    name: &str,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    let allowed: &[&str] = match name {
        TOOL_WORKSPACE_QUERY => &[
            "contract_version",
            "request_id",
            "scope",
            "query",
            "at",
            "max_items",
            "max_bytes",
            "include_disputed",
            "actor",
        ],
        TOOL_PROPOSE_CONSOLIDATION => &[
            "contract_version",
            "request_id",
            "scope",
            "proposal",
            "actor",
            "idempotency_key",
            "at",
        ],
        TOOL_REVIEW_CONSOLIDATION => &[
            "contract_version",
            "request_id",
            "scope",
            "proposal_id",
            "action",
            "actor",
            "policy",
            "rationale",
            "at",
            "idempotency_key",
        ],
        TOOL_ENTITY_FIND => &[
            "contract_version",
            "request_id",
            "scope",
            "external_id",
            "entity_type",
            "after",
            "limit",
        ],
        TOOL_DOCUMENT_LIST => &[
            "contract_version",
            "request_id",
            "scope",
            "path",
            "after",
            "limit",
        ],
        TOOL_CHECK_DSL => &[
            "contract_version",
            "request_id",
            "scope",
            "source",
            "format",
            "file",
            "layer",
            "strict",
            "accept",
        ],
        TOOL_BITEMPORAL_DIFF => &[
            "contract_version",
            "request_id",
            "scope",
            "from_revision",
            "to_revision",
            "at",
            "start",
            "end",
            "layer",
            "slots",
        ],
        _ => &[],
    };
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported argument {key} for {name}"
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

fn open_workspace(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, mneme_api::ApiError> {
    mneme_store::Workspace::open_with_cache(root, crate::workspace_config(), cache.clone())
        .map_err(mneme_api::ApiError::from_store)
}

fn required_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<&'a str, mneme_api::ApiError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))
}

fn required_non_empty_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = required_str(object, field)?;
    if text.trim().is_empty() {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must not be empty"
        )));
    }
    Ok(text)
}

fn optional_non_empty_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<&'a str>, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
    if text.trim().is_empty() {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must not be empty"
        )));
    }
    Ok(Some(text))
}

fn optional_positive_u64(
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

fn optional_positive_u32(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<u32>, mneme_api::ApiError> {
    let Some(value) = optional_positive_u64(object, field)? else {
        return Ok(None);
    };
    let narrowed = u32::try_from(value)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds u32 range")))?;
    Ok(Some(narrowed))
}

fn optional_bool(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<bool>, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let is_enabled = value
        .as_bool()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a boolean")))?;
    Ok(Some(is_enabled))
}

fn parse_optional_timestamp(
    value: Option<&serde_json::Value>,
) -> Result<mneme_core::Timestamp, mneme_api::ApiError> {
    match value {
        Some(raw) => {
            let text = raw
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid("at must be an RFC 3339 string"))?;
            mneme_core::Timestamp::parse(text)
                .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))
        }
        None => {
            crate::now_timestamp().map_err(|error| mneme_api::ApiError::invalid(error.to_string()))
        }
    }
}

fn gw_api_error(error: globalworkspace::WorkspaceError) -> mneme_api::ApiError {
    match error {
        globalworkspace::WorkspaceError::InvalidInput(message) => {
            mneme_api::ApiError::invalid(message)
        }
        error @ globalworkspace::WorkspaceError::BudgetTooSmall { .. } => {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, error.to_string())
        }
        globalworkspace::WorkspaceError::NotFound(_) => mneme_api::ApiError::missing(),
        globalworkspace::WorkspaceError::PolicyRefused(message) => {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Conflict, message)
        }
        globalworkspace::WorkspaceError::Store(message)
        | globalworkspace::WorkspaceError::Memory(message)
        | globalworkspace::WorkspaceError::Recall(message)
        | globalworkspace::WorkspaceError::Serialization(message) => {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, message)
        }
    }
}

fn workspace_query_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_WORKSPACE_QUERY,
        "description": "Contract version 1: bounded Global-Workspace epistemic query over active, non-retracted beliefs under hard max_items and max_bytes limits.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope." },
                "query": { "type": "string", "description": "Epistemic query text." },
                "at": { "type": "string", "description": "Optional RFC 3339 point-in-time instant." },
                "max_items": { "type": "integer", "minimum": 1 },
                "max_bytes": { "type": "integer", "minimum": 1 },
                "include_disputed": { "type": "boolean" },
                "actor": { "type": "string", "minLength": 1 }
            },
            "required": ["contract_version", "request_id", "scope", "query"],
            "additionalProperties": false
        }
    })
}

fn propose_consolidation_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_PROPOSE_CONSOLIDATION,
        "description": "Contract version 1: submit a fast-loop discovery strictly as a provisional consolidation proposal (never auto-promoted).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope matching proposal.scope." },
                "proposal": {
                    "type": "object",
                    "description": "ProvisionalConsolidationInput object (source_digest, session_id, surprise_score, claim_text, scope, evidence_refs, optional subject/predicate/valid_from/valid_until)."
                },
                "actor": { "type": "string", "minLength": 1 },
                "idempotency_key": { "type": "string", "minLength": 1 },
                "at": { "type": "string", "description": "Optional RFC 3339 timestamp." }
            },
            "required": ["contract_version", "request_id", "scope", "proposal"],
            "additionalProperties": false
        }
    })
}

fn review_consolidation_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_REVIEW_CONSOLIDATION,
        "description": "Contract version 1: validate (read-only), explicitly promote, or reject a provisional consolidation proposal.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope owning the proposal." },
                "proposal_id": { "type": "string", "minLength": 1, "description": "32-hex provisional proposal record ID." },
                "action": { "type": "string", "enum": ["validate", "promote", "reject"] },
                "actor": { "type": "string", "minLength": 1 },
                "policy": { "type": "string", "minLength": 1 },
                "rationale": { "type": "string", "minLength": 1 },
                "at": { "type": "string", "description": "Optional RFC 3339 timestamp." },
                "idempotency_key": { "type": "string", "minLength": 1 }
            },
            "required": ["contract_version", "request_id", "scope", "proposal_id", "action"],
            "additionalProperties": false
        }
    })
}

fn entity_find_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_ENTITY_FIND,
        "description": "Contract version 1: query indexed SQLite entity metadata by authorized scope, external_id, or entity_type with keyset pagination.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope." },
                "external_id": { "type": "string", "minLength": 1 },
                "entity_type": { "type": "string", "minLength": 1 },
                "after": { "type": "string", "minLength": 1, "description": "Keyset cursor (32-hex recordId)." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 1000 }
            },
            "required": ["contract_version", "request_id", "scope"],
            "additionalProperties": false
        }
    })
}

fn run_check_dsl(
    local_session: &mneme_api::LocalSession,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let source = required_str(object, "source")?;
    let file = optional_non_empty_str(object, "file")?.unwrap_or("<mcp-inline>.mneme");
    let format = match optional_non_empty_str(object, "format")? {
        None | Some("mneme") => mneme_cli::dsl::SourceFormat::Mneme,
        Some("asciidoc") | Some("adoc") => mneme_cli::dsl::SourceFormat::AsciiDoc,
        Some(other) => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported format {other:?}; expected mneme or asciidoc"
            )));
        }
    };
    let layer = match optional_non_empty_str(object, "layer")? {
        None | Some("shadow") => mneme_memory::QueryLayer::Shadow,
        Some("certain") => mneme_memory::QueryLayer::Certain,
        Some(other) => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported layer {other:?}; expected certain or shadow"
            )));
        }
    };
    let is_strict = optional_bool(object, "strict")?.unwrap_or(false);
    let is_accept = optional_bool(object, "accept")?.unwrap_or(false);

    // Ensure scope in DSL text defaults to the authorized tool scope if absent.
    let scoped_source = if source
        .lines()
        .any(|line| line.trim_start().starts_with("scope "))
    {
        source.to_owned()
    } else if matches!(format, mneme_cli::dsl::SourceFormat::Mneme) {
        format!("scope {scope}\n{source}")
    } else {
        source.to_owned()
    };

    let options = mneme_cli::dsl::CheckOptions {
        vault: Some(local_session.workspace_root.clone()),
        layer,
        strict: if is_strict {
            mneme_cli::dsl::StrictMode::Strict
        } else {
            mneme_cli::dsl::StrictMode::Normal
        },
        ratification: if is_accept {
            mneme_cli::dsl::RatificationMode::AcceptAllAsserts
        } else {
            mneme_cli::dsl::RatificationMode::ExplicitRatifyOnly
        },
    };
    let report = mneme_cli::dsl::check_text(file, &scoped_source, format, &options)
        .map_err(|err| mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, err))?;
    let report_json = serde_json::to_value(&report)
        .map_err(|err| mneme_api::ApiError::invalid(err.to_string()))?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "report": report_json,
    }))
}

fn run_bitemporal_diff(
    local_session: &mneme_api::LocalSession,
    request_id: &str,
    scope: mneme_core::ScopeId,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let at = parse_optional_timestamp(object.get("at"))?;
    let layer = match optional_non_empty_str(object, "layer")? {
        None | Some("certain") => mneme_memory::QueryLayer::Certain,
        Some("shadow") => mneme_memory::QueryLayer::Shadow,
        Some(other) => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported layer {other:?}; expected certain or shadow"
            )));
        }
    };
    let workspace = mneme_store::Workspace::open_read_only(
        &local_session.workspace_root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(mneme_api::ApiError::from_store)?;
    let head = workspace
        .current_revision()
        .map_err(mneme_api::ApiError::from_store)?;
    let rev_a_id = match optional_non_empty_str(object, "from_revision")? {
        Some(hex) => mneme_core::WorkspaceRevisionId::from_hex(hex)
            .map_err(|msg| mneme_api::ApiError::invalid(msg.to_owned()))?,
        None => head,
    };
    let rev_b_id = match optional_non_empty_str(object, "to_revision")? {
        Some(hex) => mneme_core::WorkspaceRevisionId::from_hex(hex)
            .map_err(|msg| mneme_api::ApiError::invalid(msg.to_owned()))?,
        None => head,
    };
    let start_bound = match optional_non_empty_str(object, "start")? {
        Some(text) => i128::from(
            mneme_core::Timestamp::parse(text)
                .map_err(|msg| mneme_api::ApiError::invalid(msg.to_owned()))?
                .nanos(),
        ),
        None => mneme_kernel::temporal::NEG_INF,
    };
    let end_bound = match optional_non_empty_str(object, "end")? {
        Some(text) => i128::from(
            mneme_core::Timestamp::parse(text)
                .map_err(|msg| mneme_api::ApiError::invalid(msg.to_owned()))?
                .nanos(),
        ),
        None => mneme_kernel::temporal::POS_INF,
    };
    let valid_window = mneme_kernel::temporal::Period {
        start: start_bound,
        stop: end_bound,
    };
    let parsed_slots = parse_mcp_slots(object.get("slots"))?;
    let view_a = crate::memorycmd::load_view_at(&workspace, rev_a_id).map_err(|err| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, err.to_string())
    })?;
    let view_b = crate::memorycmd::load_view_at(&workspace, rev_b_id).map_err(|err| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, err.to_string())
    })?;
    let diff = mneme_memory::View::bitemporal_diff_in_layer(&view_a, &view_b, valid_window, layer)
        .map_err(|err| {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, err.to_string())
        })?;
    let queried_slots = if parsed_slots.is_empty() {
        diff.slots.clone()
    } else {
        mneme_memory::View::slot_diff(
            &view_a,
            &view_b,
            &mneme_memory::SlotDiffRequest {
                scope: scope.clone(),
                at,
                layer,
                slots: parsed_slots,
            },
        )
        .map_err(|err| mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, err.to_string()))?
    };
    Ok(serde_json::json!({
        "requestId": request_id,
        "diff": crate::memorycmd::bitemporal_diff_json(&diff, &scope, at, &queried_slots),
    }))
}

fn parse_mcp_slots(
    value: Option<&serde_json::Value>,
) -> Result<Vec<(mneme_core::RecordId, String)>, mneme_api::ApiError> {
    let Some(raw) = value else {
        return Ok(Vec::new());
    };
    let items = raw
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid("slots must be an array"))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| mneme_api::ApiError::invalid("each slot must be an object"))?;
        let subject_hex = required_non_empty_str(obj, "subject")?;
        let predicate = required_non_empty_str(obj, "predicate")?;
        let subject = mneme_core::RecordId::from_hex(subject_hex)
            .map_err(|msg| mneme_api::ApiError::invalid(msg.to_owned()))?;
        out.push((subject, predicate.to_owned()));
    }
    Ok(out)
}

fn check_dsl_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_CHECK_DSL,
        "description": "Contract version 1: zero-write consistency check for `.mneme` or AsciiDoc `[mneme]` DSL blocks evaluated in memory against a read-only vault snapshot.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope." },
                "source": { "type": "string", "description": "Raw `.mneme` or `.adoc` source text to check." },
                "format": { "type": "string", "enum": ["mneme", "asciidoc"] },
                "file": { "type": "string", "minLength": 1 },
                "layer": { "type": "string", "enum": ["certain", "shadow"] },
                "strict": { "type": "boolean" },
                "accept": { "type": "boolean" }
            },
            "required": ["contract_version", "request_id", "scope", "source"],
            "additionalProperties": false
        }
    })
}

fn bitemporal_diff_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_BITEMPORAL_DIFF,
        "description": "Contract version 1: read-only bitemporal diff and 3-way Active / Dead (retracted | superseded | defeated) / Absent slot classification across certain or shadow layers.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope." },
                "from_revision": { "type": "string", "minLength": 1 },
                "to_revision": { "type": "string", "minLength": 1 },
                "at": { "type": "string", "description": "Optional RFC 3339 cut instant." },
                "start": { "type": "string", "description": "Optional half-open window start timestamp." },
                "end": { "type": "string", "description": "Optional half-open window end timestamp." },
                "layer": { "type": "string", "enum": ["certain", "shadow"] },
                "slots": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "subject": { "type": "string", "minLength": 1 },
                            "predicate": { "type": "string", "minLength": 1 }
                        },
                        "required": ["subject", "predicate"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["contract_version", "request_id", "scope"],
            "additionalProperties": false
        }
    })
}

fn document_list_tool() -> serde_json::Value {
    serde_json::json!({
        "name": TOOL_DOCUMENT_LIST,
        "description": "Contract version 1: list indexed SQLite document metadata for an authorized scope with keyset pagination.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "contract_version": { "type": "integer", "enum": [CONTRACT_VERSION], "description": "Contract version. Version 1 is supported." },
                "request_id": { "type": "string", "minLength": 1 },
                "scope": { "type": "string", "description": "Authorized class:local scope." },
                "path": { "type": "string", "minLength": 1 },
                "after": { "type": "string", "minLength": 1, "description": "Keyset cursor (32-hex recordId)." },
                "limit": { "type": "integer", "minimum": 1, "maximum": 1000 }
            },
            "required": ["contract_version", "request_id", "scope"],
            "additionalProperties": false
        }
    })
}
