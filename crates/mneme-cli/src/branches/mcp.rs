//! Typed MCP tool schemas, strict argument parsing, and scope-isolated
//! execution for copy-on-write memory branches (`mneme_branch_*`).
//!
//! Shared by both `mneme agent mcp` (stdio) and `mnemed` (Unix/HTTP/Iroh MCP).

use super::{
    AbortRequest, ConflictResolutionAction, CreateRequest, DEFAULT_DIFF_LIMIT, DEFAULT_LIST_LIMIT,
    DiffRequest, IncludeClosed, ListRequest, MAX_DIFF_LIMIT, MAX_KEY_BYTES, MAX_LIST_LIMIT,
    MAX_MCP_RESPONSE_BYTES, MAX_NAME_BYTES, MAX_TEXT_BYTES, abort_branch, abort_json,
    create_branch, create_json, diff_branch, diff_json, list_branches, list_json,
    merge::{MergeOutcomeReport, MergeRequest, merge_branch, merge_json},
};

const CONTRACT_VERSION: u64 = 1;
const MAX_RESOLUTIONS: usize = 256;

pub const TOOL_CREATE: &str = "mneme_branch_create";
pub const TOOL_LIST: &str = "mneme_branch_list";
pub const TOOL_DIFF: &str = "mneme_branch_diff";
pub const TOOL_MERGE: &str = "mneme_branch_merge";
pub const TOOL_ABORT: &str = "mneme_branch_abort";

/// Whether `name` is one of the five CoW branch MCP tools.
pub fn is_tool(name: &str) -> bool {
    matches!(
        name,
        TOOL_CREATE | TOOL_LIST | TOOL_DIFF | TOOL_MERGE | TOOL_ABORT
    )
}

/// Whether `name` mutates workspace branch state (requires write / `SyncPush` authority).
pub fn is_write_tool(name: &str) -> bool {
    matches!(name, TOOL_CREATE | TOOL_MERGE | TOOL_ABORT)
}

/// How `scope` is resolved when omitted by the caller.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ScopeBinding<'a> {
    /// Caller must supply `scope` explicitly (used by `mneme agent mcp`).
    ExplicitRequired,
    /// Omitting `scope` defaults to the single bound scope (used by `mnemed`).
    Bound(&'a std::collections::BTreeSet<mneme_core::ScopeId>),
}

/// Parsed, validated branch MCP operation ready for authorized execution.
#[derive(Clone, Debug)]
pub struct ParsedBranchCall {
    pub request_id: String,
    pub scope: mneme_core::ScopeId,
    pub op: BranchOp,
}

impl ParsedBranchCall {
    /// Whether this call mutates branch or workspace state.
    pub const fn is_write(&self) -> bool {
        matches!(
            self.op,
            BranchOp::Create(_) | BranchOp::Merge(_) | BranchOp::Abort(_)
        )
    }
}

/// Typed operation payload for one branch MCP call.
#[derive(Clone, Debug)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum BranchOp {
    Create(CreateArgs),
    List(ListArgs),
    Diff(DiffArgs),
    Merge(MergeArgs),
    Abort(AbortArgs),
}

#[derive(Clone, Debug)]
pub struct CreateArgs {
    pub name: String,
    pub base_revision: Option<mneme_core::WorkspaceRevisionId>,
    pub actor: Option<String>,
    pub purpose: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ListArgs {
    pub include_closed: IncludeClosed,
    pub limit: u32,
}

#[derive(Clone, Debug)]
pub struct DiffArgs {
    pub branch: String,
    pub max_entries: u32,
}

#[derive(Clone, Debug)]
pub struct MergeArgs {
    pub branch: String,
    pub actor: Option<String>,
    pub idempotency_key: Option<String>,
    pub resolutions: std::collections::BTreeMap<String, ConflictResolutionAction>,
}

#[derive(Clone, Debug)]
pub struct AbortArgs {
    pub branch: String,
    pub actor: Option<String>,
    pub reason: Option<String>,
}

/// Encoded response from one branch write MCP call.
#[derive(Clone, Debug)]
pub struct BranchReply {
    pub text: String,
    pub ok: bool,
}

const CREATE_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "name",
    "base_revision",
    "actor",
    "purpose",
];
const LIST_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "include_closed",
    "limit",
];
const DIFF_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "branch",
    "max_entries",
];
const MERGE_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "branch",
    "actor",
    "idempotency_key",
    "resolutions",
];
const ABORT_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "branch",
    "actor",
    "reason",
];

/// Validate and parse one branch MCP tool call before any store access occurs.
pub fn parse_call(
    name: &str,
    arguments: Option<&serde_json::Value>,
    binding: ScopeBinding<'_>,
) -> Result<ParsedBranchCall, mneme_api::ApiError> {
    let object = arguments
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{name} arguments must be an object"))
        })?;
    let allowed = allowed_fields(name)?;
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported argument {key:?} for {name}"
            )));
        }
    }
    check_contract_version(object)?;
    let request_id = required_bounded_str(object, "request_id", MAX_KEY_BYTES)?.to_owned();
    let scope = resolve_scope(object, binding)?;
    let op = match name {
        TOOL_CREATE => BranchOp::Create(parse_create(object)?),
        TOOL_LIST => BranchOp::List(parse_list(object)?),
        TOOL_DIFF => BranchOp::Diff(parse_diff(object)?),
        TOOL_MERGE => BranchOp::Merge(parse_merge(object)?),
        TOOL_ABORT => BranchOp::Abort(parse_abort(object)?),
        _ => {
            return Err(mneme_api::ApiError::invalid(format!(
                "unknown branch MCP tool {name:?}"
            )));
        }
    };
    Ok(ParsedBranchCall {
        request_id,
        scope,
        op,
    })
}

/// Execute one read-only branch MCP call (`list` or `diff`) strictly within `call.scope`.
pub fn execute_read(
    workspace: &mneme_store::Workspace,
    call: &ParsedBranchCall,
) -> Result<BranchReply, mneme_api::ApiError> {
    let payload = match &call.op {
        BranchOp::List(args) => {
            let listed = list_branches(
                workspace,
                &ListRequest {
                    scope: Some(call.scope.clone()),
                    include_closed: args.include_closed,
                    limit: args.limit,
                },
            )
            .map_err(super::BranchError::into_api_error)?;
            let mut body = list_json(&listed);
            if let Some(map) = body.as_object_mut() {
                map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
                map.insert(
                    "scope".to_owned(),
                    serde_json::json!(call.scope.to_string()),
                );
            }
            body
        }
        BranchOp::Diff(args) => {
            let diffed = diff_branch(
                workspace,
                &DiffRequest {
                    selector: args.branch.clone(),
                    expected_scope: Some(call.scope.clone()),
                    max_entries: args.max_entries,
                },
            )
            .map_err(super::BranchError::into_api_error)?;
            let mut body = diff_json(&diffed);
            if let Some(map) = body.as_object_mut() {
                map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
            }
            body
        }
        BranchOp::Create(_) | BranchOp::Merge(_) | BranchOp::Abort(_) => {
            return Err(mneme_api::ApiError::invalid(
                "write branch operation cannot execute on read path",
            ));
        }
    };
    encode_bounded(&payload, true)
}

/// Execute one mutating branch MCP call (`create`, `merge`, `abort`) strictly within `call.scope`.
pub fn execute_write(
    workspace: &mut mneme_store::Workspace,
    principal: &str,
    call: &ParsedBranchCall,
) -> Result<BranchReply, mneme_api::ApiError> {
    match &call.op {
        BranchOp::Create(args) => {
            let actor = bound_actor(principal, args.actor.as_deref())?;
            let created = create_branch(
                workspace,
                &CreateRequest {
                    scope: call.scope.clone(),
                    name: args.name.clone(),
                    base_revision: args.base_revision,
                    actor,
                    purpose: args.purpose.clone(),
                },
            )
            .map_err(super::BranchError::into_api_error)?;
            let mut body = create_json(&created);
            if let Some(map) = body.as_object_mut() {
                map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
            }
            encode_bounded(&body, true)
        }
        BranchOp::Merge(args) => {
            let actor = bound_actor(principal, args.actor.as_deref())?;
            let outcome = merge_branch(
                workspace,
                &MergeRequest {
                    selector: args.branch.clone(),
                    expected_scope: Some(call.scope.clone()),
                    actor,
                    idempotency_key: args.idempotency_key.clone(),
                    resolutions: args.resolutions.clone(),
                },
            )
            .map_err(super::BranchError::into_api_error)?;
            let is_ok = matches!(outcome, MergeOutcomeReport::Merged(_));
            let mut body = merge_json(&outcome);
            if let Some(map) = body.as_object_mut() {
                map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
                if !is_ok {
                    map.insert("code".to_owned(), serde_json::json!("conflict"));
                }
            }
            encode_bounded(&body, is_ok)
        }
        BranchOp::Abort(args) => {
            let actor = bound_actor(principal, args.actor.as_deref())?;
            let aborted = abort_branch(
                workspace,
                &AbortRequest {
                    selector: args.branch.clone(),
                    expected_scope: Some(call.scope.clone()),
                    actor,
                    reason: args.reason.clone(),
                },
            )
            .map_err(super::BranchError::into_api_error)?;
            let mut body = abort_json(&aborted);
            if let Some(map) = body.as_object_mut() {
                map.insert("requestId".to_owned(), serde_json::json!(call.request_id));
            }
            encode_bounded(&body, true)
        }
        BranchOp::List(_) | BranchOp::Diff(_) => Err(mneme_api::ApiError::invalid(
            "read branch operation cannot execute on write path",
        )),
    }
}

/// JSON Schemas for all five branch MCP tools advertised by `tools/list`.
pub fn tools(scope_required: ScopeRequirement) -> Vec<serde_json::Value> {
    vec![
        create_tool(scope_required),
        list_tool(scope_required),
        diff_tool(scope_required),
        merge_tool(scope_required),
        abort_tool(scope_required),
    ]
}

/// Whether `scope` is listed as required in the advertised JSON Schema.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ScopeRequirement {
    Required,
    Optional,
}

fn bound_actor(principal: &str, explicit: Option<&str>) -> Result<String, mneme_api::ApiError> {
    if let Some(actor) = explicit
        && actor != principal
    {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "actor must match the authenticated session principal",
        ));
    }
    Ok(principal.to_owned())
}

fn encode_bounded(
    payload: &serde_json::Value,
    ok: bool,
) -> Result<BranchReply, mneme_api::ApiError> {
    let text = serde_json::to_string(payload).map_err(|_| {
        mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Failed,
            "cannot encode branch response",
        )
    })?;
    let bytes = u64::try_from(text.len()).map_err(|_| {
        mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            "branch response length is out of range",
        )
    })?;
    if bytes > MAX_MCP_RESPONSE_BYTES {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!(
                "branch response exceeds maximum bounded size of {MAX_MCP_RESPONSE_BYTES} bytes"
            ),
        ));
    }
    Ok(BranchReply { text, ok })
}

fn allowed_fields(name: &str) -> Result<&'static [&'static str], mneme_api::ApiError> {
    match name {
        TOOL_CREATE => Ok(CREATE_FIELDS),
        TOOL_LIST => Ok(LIST_FIELDS),
        TOOL_DIFF => Ok(DIFF_FIELDS),
        TOOL_MERGE => Ok(MERGE_FIELDS),
        TOOL_ABORT => Ok(ABORT_FIELDS),
        _ => Err(mneme_api::ApiError::invalid(format!(
            "unknown branch MCP tool {name:?}"
        ))),
    }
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

fn resolve_scope(
    object: &serde_json::Map<String, serde_json::Value>,
    binding: ScopeBinding<'_>,
) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
    if let Some(raw) = object.get("scope") {
        let text = raw
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("scope must be a string"))?;
        return parse_scope_label(text);
    }
    match binding {
        ScopeBinding::ExplicitRequired => Err(mneme_api::ApiError::invalid("scope is required")),
        ScopeBinding::Bound(scopes) => {
            let mut iter = scopes.iter();
            match (iter.next(), iter.next()) {
                (Some(only), None) => Ok(only.clone()),
                _ => Err(mneme_api::ApiError::invalid(
                    "scope is required when the session binds multiple scopes",
                )),
            }
        }
    }
}

fn parse_scope_label(text: &str) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
    let (class, local) = text
        .split_once(':')
        .ok_or_else(|| mneme_api::ApiError::invalid("scope must be class:local"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown scope class {class}")))?;
    mneme_core::ScopeId::new(class, local).map_err(mneme_api::ApiError::invalid)
}

fn parse_create(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<CreateArgs, mneme_api::ApiError> {
    let name = required_bounded_str(object, "name", MAX_NAME_BYTES)?.to_owned();
    let base_revision = match object.get("base_revision") {
        None => None,
        Some(value) => {
            let text = value.as_str().ok_or_else(|| {
                mneme_api::ApiError::invalid("base_revision must be a 32-hex string")
            })?;
            let rev = mneme_core::WorkspaceRevisionId::from_hex(text)
                .map_err(mneme_api::ApiError::invalid)?;
            Some(rev)
        }
    };
    let actor = optional_bounded_str(object, "actor", MAX_NAME_BYTES)?.map(ToOwned::to_owned);
    let purpose = optional_bounded_str(object, "purpose", MAX_TEXT_BYTES)?.map(ToOwned::to_owned);
    Ok(CreateArgs {
        name,
        base_revision,
        actor,
        purpose,
    })
}

fn parse_list(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<ListArgs, mneme_api::ApiError> {
    let include_closed = match object.get("include_closed") {
        None => IncludeClosed::OpenOnly,
        Some(value) => {
            let flag = value
                .as_bool()
                .ok_or_else(|| mneme_api::ApiError::invalid("include_closed must be a boolean"))?;
            if flag {
                IncludeClosed::All
            } else {
                IncludeClosed::OpenOnly
            }
        }
    };
    let limit = optional_bounded_u32(object, "limit", DEFAULT_LIST_LIMIT, MAX_LIST_LIMIT)?;
    Ok(ListArgs {
        include_closed,
        limit,
    })
}

fn parse_diff(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<DiffArgs, mneme_api::ApiError> {
    let branch = required_bounded_str(object, "branch", MAX_NAME_BYTES)?.to_owned();
    let max_entries =
        optional_bounded_u32(object, "max_entries", DEFAULT_DIFF_LIMIT, MAX_DIFF_LIMIT)?;
    Ok(DiffArgs {
        branch,
        max_entries,
    })
}

fn parse_merge(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<MergeArgs, mneme_api::ApiError> {
    let branch = required_bounded_str(object, "branch", MAX_NAME_BYTES)?.to_owned();
    let actor = optional_bounded_str(object, "actor", MAX_NAME_BYTES)?.map(ToOwned::to_owned);
    let idempotency_key =
        optional_bounded_str(object, "idempotency_key", MAX_KEY_BYTES)?.map(ToOwned::to_owned);
    let mut resolutions = std::collections::BTreeMap::new();
    if let Some(raw) = object.get("resolutions") {
        let map = raw.as_object().ok_or_else(|| {
            mneme_api::ApiError::invalid(
                "resolutions must be an object mapping conflictId to keep-parent|take-branch|mark-disputed",
            )
        })?;
        if map.len() > MAX_RESOLUTIONS {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!("resolutions cannot exceed {MAX_RESOLUTIONS} entries"),
            ));
        }
        let max_key_len = usize::try_from(MAX_KEY_BYTES)
            .map_err(|_| mneme_api::ApiError::invalid("conflict id limit is out of range"))?;
        for (id, value) in map {
            let trimmed_id = id.trim();
            if trimmed_id.is_empty()
                || trimmed_id != id.as_str()
                || trimmed_id.len() > max_key_len
                || trimmed_id
                    .chars()
                    .any(|ch| ch.is_whitespace() || ch.is_control())
            {
                return Err(mneme_api::ApiError::invalid(format!(
                    "conflict id in resolutions must be non-empty, trimmed, at most {MAX_KEY_BYTES} bytes, and contain no whitespace or control characters"
                )));
            }
            let action_text = value.as_str().ok_or_else(|| {
                mneme_api::ApiError::invalid(format!(
                    "resolution action for {id:?} must be a string"
                ))
            })?;
            let action = ConflictResolutionAction::parse(action_text).ok_or_else(|| {
                mneme_api::ApiError::invalid(format!(
                    "unsupported resolution action {action_text:?} for {id:?}; expected keep-parent, take-branch, or mark-disputed"
                ))
            })?;
            resolutions.insert(trimmed_id.to_owned(), action);
        }
    }
    Ok(MergeArgs {
        branch,
        actor,
        idempotency_key,
        resolutions,
    })
}

fn parse_abort(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<AbortArgs, mneme_api::ApiError> {
    let branch = required_bounded_str(object, "branch", MAX_NAME_BYTES)?.to_owned();
    let actor = optional_bounded_str(object, "actor", MAX_NAME_BYTES)?.map(ToOwned::to_owned);
    let reason = optional_bounded_str(object, "reason", MAX_TEXT_BYTES)?.map(ToOwned::to_owned);
    Ok(AbortArgs {
        branch,
        actor,
        reason,
    })
}

fn required_bounded_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
    max_bytes: u32,
) -> Result<&'a str, mneme_api::ApiError> {
    let text = object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
    let trimmed = text.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit is out of range")))?;
    if trimmed.is_empty() || trimmed.len() > max_len {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must be non-empty and at most {max_bytes} bytes"
        )));
    }
    Ok(trimmed)
}

fn optional_bounded_str<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
    max_bytes: u32,
) -> Result<Option<&'a str>, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))?;
    let trimmed = text.trim();
    let max_len = usize::try_from(max_bytes)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} limit is out of range")))?;
    if trimmed.is_empty() || trimmed.len() > max_len {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must be non-empty and at most {max_bytes} bytes"
        )));
    }
    Ok(Some(trimmed))
}

fn optional_bounded_u32(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    default: u32,
    max: u32,
) -> Result<u32, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(default);
    };
    let raw = value.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{field} must be a positive integer"))
    })?;
    let parsed = u32::try_from(raw)
        .map_err(|_| mneme_api::ApiError::invalid(format!("{field} exceeds u32 range")))?;
    if parsed == 0 || parsed > max {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} must be between 1 and {max}"),
        ));
    }
    Ok(parsed)
}

fn base_properties() -> serde_json::Map<String, serde_json::Value> {
    let mut props = serde_json::Map::new();
    props.insert(
        "contract_version".to_owned(),
        serde_json::json!({
            "type": "integer",
            "const": 1,
            "description": "Required typed-tool contract version. Version 1 is supported."
        }),
    );
    props.insert(
        "request_id".to_owned(),
        serde_json::json!({
            "type": "string",
            "minLength": 1,
            "maxLength": MAX_KEY_BYTES
        }),
    );
    props.insert(
        "scope".to_owned(),
        serde_json::json!({
            "type": "string",
            "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$"
        }),
    );
    props
}

fn base_required(scope_required: ScopeRequirement, extra: &[&str]) -> Vec<&'static str> {
    let mut req = vec!["contract_version", "request_id"];
    if scope_required == ScopeRequirement::Required {
        req.push("scope");
    }
    for field in extra {
        match *field {
            "name" => req.push("name"),
            "branch" => req.push("branch"),
            _ => {}
        }
    }
    req
}

fn create_tool(scope_required: ScopeRequirement) -> serde_json::Value {
    let mut props = base_properties();
    props.insert(
        "name".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "base_revision".to_owned(),
        serde_json::json!({ "type": "string", "pattern": "^[0-9a-f]{32}$" }),
    );
    props.insert(
        "actor".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "purpose".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_TEXT_BYTES }),
    );
    serde_json::json!({
        "name": TOOL_CREATE,
        "description": "Contract version 1: create an O(1) copy-on-write epistemic memory branch in an authorized scope (requires write capability).",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(props),
            "required": base_required(scope_required, &["name"]),
            "additionalProperties": false
        }
    })
}

fn list_tool(scope_required: ScopeRequirement) -> serde_json::Value {
    let mut props = base_properties();
    props.insert(
        "include_closed".to_owned(),
        serde_json::json!({ "type": "boolean", "default": false }),
    );
    props.insert(
        "limit".to_owned(),
        serde_json::json!({ "type": "integer", "minimum": 1, "maximum": MAX_LIST_LIMIT, "default": DEFAULT_LIST_LIMIT }),
    );
    serde_json::json!({
        "name": TOOL_LIST,
        "description": "Contract version 1: list copy-on-write memory branches strictly within the authorized scope.",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(props),
            "required": base_required(scope_required, &[]),
            "additionalProperties": false
        }
    })
}

fn diff_tool(scope_required: ScopeRequirement) -> serde_json::Value {
    let mut props = base_properties();
    props.insert(
        "branch".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "max_entries".to_owned(),
        serde_json::json!({ "type": "integer", "minimum": 1, "maximum": MAX_DIFF_LIMIT, "default": DEFAULT_DIFF_LIMIT }),
    );
    serde_json::json!({
        "name": TOOL_DIFF,
        "description": "Contract version 1: inspect typed Memory PR diff (added, updated, retracted, conflicts, blast radius) for one branch in the authorized scope.",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(props),
            "required": base_required(scope_required, &["branch"]),
            "additionalProperties": false
        }
    })
}

fn merge_tool(scope_required: ScopeRequirement) -> serde_json::Value {
    let mut props = base_properties();
    props.insert(
        "branch".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "actor".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "idempotency_key".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_KEY_BYTES }),
    );
    props.insert(
        "resolutions".to_owned(),
        serde_json::json!({
            "type": "object",
            "additionalProperties": {
                "type": "string",
                "enum": ["keep-parent", "take-branch", "mark-disputed"]
            },
            "description": "Explicit per-conflict resolutions keyed by deterministic conflictId. Never performs silent LWW; erasure violations always fail closed."
        }),
    );
    serde_json::json!({
        "name": TOOL_MERGE,
        "description": "Contract version 1: merge an open memory branch into its parent workspace fail-closed (requires write capability).",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(props),
            "required": base_required(scope_required, &["branch"]),
            "additionalProperties": false
        }
    })
}

fn abort_tool(scope_required: ScopeRequirement) -> serde_json::Value {
    let mut props = base_properties();
    props.insert(
        "branch".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "actor".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_NAME_BYTES }),
    );
    props.insert(
        "reason".to_owned(),
        serde_json::json!({ "type": "string", "minLength": 1, "maxLength": MAX_TEXT_BYTES }),
    );
    serde_json::json!({
        "name": TOOL_ABORT,
        "description": "Contract version 1: abort and delete an open memory branch in the authorized scope without affecting parent blobs or sibling branches (requires write capability).",
        "inputSchema": {
            "type": "object",
            "properties": serde_json::Value::Object(props),
            "required": base_required(scope_required, &["branch"]),
            "additionalProperties": false
        }
    })
}
