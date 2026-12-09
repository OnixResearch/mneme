//! Typed MCP tools for Global-Workspace (`#83`) and indexed SQLite metadata (`#89`).
//!
//! Every call re-reads the `LocalSession` file and enforces scope authorization
//! before opening the workspace, rejecting duplicate JSON keys and unknown
//! properties fail-closed.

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
    mneme_cli::branches::mcp::is_tool(name)
        || mneme_cli::playbooks::mcp::is_tool(name)
        || mneme_cli::watches::mcp::is_tool(name)
        || mneme_cli::scopepolicy::mcp::is_tool(name)
        || matches!(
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

/// JSON Schemas advertised by `tools/list` for Global-Workspace, DSL, diff, branch, playbook, watch, scope-policy, and indexed metadata tools.
pub(super) fn tools() -> Vec<serde_json::Value> {
    let mut all = vec![
        workspace_query_tool(),
        propose_consolidation_tool(),
        review_consolidation_tool(),
        entity_find_tool(),
        document_list_tool(),
        check_dsl_tool(),
        bitemporal_diff_tool(),
    ];
    all.extend(mneme_cli::branches::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Required,
    ));
    all.extend(mneme_cli::playbooks::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Required,
    ));
    all.extend(mneme_cli::watches::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Required,
    ));
    all.extend(mneme_cli::scopepolicy::mcp::tools(
        mneme_cli::branches::mcp::ScopeRequirement::Required,
    ));
    all
}

/// Execute one Global-Workspace or indexed metadata MCP tool call.
pub(super) fn call(
    server: &super::Server<'_>,
    request: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = match parse_arguments(request.raw) {
        Ok(arguments) => arguments,
        Err(error) => return super::structured_tool_error(error, server.diagnostics),
    };
    match execute_call(server.session, server.cache, request.name, &arguments) {
        Ok(reply) => reply.into_rpc_result(),
        Err(error) => super::structured_tool_error(error, server.diagnostics),
    }
}

fn parse_arguments(raw: &str) -> Result<serde_json::Value, mneme_api::ApiError> {
    let Some(text) = super::typed::raw_arguments(raw) else {
        return Err(mneme_api::ApiError::invalid(
            "domain tool arguments must be one unambiguous JSON object",
        ));
    };
    match serde_json::from_str::<super::typed::UniqueJson>(text) {
        Ok(super::typed::UniqueJson(value)) => Ok(value),
        Err(_) => Err(mneme_api::ApiError::invalid(
            "domain tool arguments must be valid JSON without duplicate members",
        )),
    }
}

/// A domain success owns its one MCP frame, or its RPC encoding error.
#[derive(Debug)]
struct FramedReply(Result<serde_json::Value, (i64, &'static str)>);

impl FramedReply {
    fn from_payload(payload: serde_json::Value) -> Self {
        Self(
            serde_json::to_string(&payload)
                .map(|text| super::tool_result(&text, false))
                .map_err(|_| (super::INTERNAL_ERROR, "cannot encode result")),
        )
    }

    fn from_text(text: &str) -> Self {
        Self(Ok(super::tool_result(text, false)))
    }

    fn into_rpc_result(self) -> Result<serde_json::Value, (i64, &'static str)> {
        self.0
    }
}

struct AuthorizedRequest<'a> {
    request_id: &'a str,
    scope: mneme_core::ScopeId,
}

fn execute_call(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    name: &str,
    arguments: &serde_json::Value,
) -> Result<FramedReply, mneme_api::ApiError> {
    if mneme_cli::branches::mcp::is_tool(name) {
        return run_branch_tool(session_path, cache, name, arguments);
    }
    if mneme_cli::playbooks::mcp::is_tool(name) {
        return run_playbook_tool(session_path, cache, name, arguments);
    }
    if mneme_cli::watches::mcp::is_tool(name) {
        return run_watch_tool(session_path, cache, name, arguments);
    }
    if mneme_cli::scopepolicy::mcp::is_tool(name) {
        return run_scope_policy_tool(session_path, cache, name, arguments);
    }
    let object = arguments
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("arguments must be a JSON object"))?;
    let request = validated_request(name, object)?;
    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&request.scope)?;
    dispatch_call(&local_session, cache, name, request, object)
}

fn run_branch_tool(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    name: &str,
    arguments: &serde_json::Value,
) -> Result<FramedReply, mneme_api::ApiError> {
    let call = mneme_cli::branches::mcp::parse_call(
        name,
        Some(arguments),
        mneme_cli::branches::mcp::ScopeBinding::ExplicitRequired,
    )?;
    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&call.scope)?;
    let reply = if call.is_write() {
        let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
        mneme_cli::branches::mcp::execute_write(&mut workspace, &local_session.principal, &call)?
    } else {
        let workspace = open_read_only_workspace(&local_session.workspace_root, cache)?;
        mneme_cli::branches::mcp::execute_read(&workspace, &call)?
    };
    Ok(FramedReply(Ok(super::tool_result(&reply.text, !reply.ok))))
}

fn run_playbook_tool(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    name: &str,
    arguments: &serde_json::Value,
) -> Result<FramedReply, mneme_api::ApiError> {
    let call = mneme_cli::playbooks::mcp::parse_call(
        name,
        Some(arguments),
        mneme_cli::branches::mcp::ScopeBinding::ExplicitRequired,
    )?;
    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&call.scope)?;
    let reply = if call.is_write() {
        let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
        mneme_cli::playbooks::mcp::execute_write(&mut workspace, &local_session.principal, &call)?
    } else {
        let mut workspace = open_read_only_workspace(&local_session.workspace_root, cache)?;
        mneme_cli::playbooks::mcp::execute_read(&mut workspace, &call)?
    };
    Ok(FramedReply(Ok(super::tool_result(&reply.text, !reply.ok))))
}

fn run_watch_tool(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    name: &str,
    arguments: &serde_json::Value,
) -> Result<FramedReply, mneme_api::ApiError> {
    let call = mneme_cli::watches::mcp::parse_call(
        name,
        Some(arguments),
        mneme_cli::branches::mcp::ScopeBinding::ExplicitRequired,
    )?;
    let local_session = mneme_api::LocalSession::load(session_path)?;
    local_session.authorize(&call.request.scope)?;
    let mut workspace = open_read_only_workspace(&local_session.workspace_root, cache)?;
    let reply = mneme_cli::watches::mcp::execute_read(&mut workspace, &call)?;
    Ok(FramedReply(Ok(super::tool_result(&reply.text, !reply.ok))))
}

fn run_scope_policy_tool(
    session_path: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    name: &str,
    arguments: &serde_json::Value,
) -> Result<FramedReply, mneme_api::ApiError> {
    let call = mneme_cli::scopepolicy::mcp::parse_call(
        name,
        Some(arguments),
        mneme_cli::branches::mcp::ScopeBinding::ExplicitRequired,
    )?;
    let local_session = mneme_api::LocalSession::load(session_path)?;
    let reply = match call {
        mneme_cli::scopepolicy::mcp::ParsedScopePolicyCall::ScopeTier(tier_call) => {
            local_session.authorize(&tier_call.scope)?;
            mneme_cli::scopepolicy::mcp::execute_read(&tier_call)?
        }
        mneme_cli::scopepolicy::mcp::ParsedScopePolicyCall::PromoteClaim(promote_call) => {
            local_session.authorize(&promote_call.source_scope)?;
            local_session.authorize(&promote_call.target_scope)?;
            let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
            mneme_cli::scopepolicy::mcp::execute_write(
                &mut workspace,
                &local_session.principal,
                &promote_call,
            )?
        }
    };
    Ok(FramedReply(Ok(super::tool_result(&reply.text, !reply.ok))))
}

fn validated_request<'a>(
    name: &str,
    object: &'a serde_json::Map<String, serde_json::Value>,
) -> Result<AuthorizedRequest<'a>, mneme_api::ApiError> {
    check_allowed_fields(name, object)?;
    check_contract_version(object)?;
    let request_id = required_non_empty_str(object, "request_id")?;
    let scope_text = required_non_empty_str(object, "scope")?;
    let scope = crate::parse_scope_id(scope_text)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    Ok(AuthorizedRequest { request_id, scope })
}

fn dispatch_call(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    name: &str,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<FramedReply, mneme_api::ApiError> {
    let payload = match name {
        TOOL_WORKSPACE_QUERY => return run_workspace_query(local_session, cache, request, object),
        TOOL_PROPOSE_CONSOLIDATION => {
            run_propose_consolidation(local_session, cache, request, object)
        }
        TOOL_REVIEW_CONSOLIDATION => {
            run_review_consolidation(local_session, cache, request, object)
        }
        TOOL_ENTITY_FIND => run_entity_find(local_session, cache, request, object),
        TOOL_DOCUMENT_LIST => run_document_list(local_session, cache, request, object),
        TOOL_CHECK_DSL => run_check_dsl(local_session, request, object),
        TOOL_BITEMPORAL_DIFF => run_bitemporal_diff(local_session, request, object),
        _ => Err(mneme_api::ApiError::invalid(format!(
            "unsupported domain tool {name}"
        ))),
    }?;
    Ok(FramedReply::from_payload(payload))
}

struct WorkspaceQueryInput {
    query: String,
    at: mneme_core::Timestamp,
    max_items: u64,
    max_bytes: u64,
    disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy,
    actor: String,
}

fn run_workspace_query(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<FramedReply, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let input = parse_workspace_query(object, local_session.principal.as_str())?;
    let mut workspace = open_read_only_workspace(&local_session.workspace_root, cache)?;
    let bounded = workspace_query_bundle(&mut workspace, scope, input)?;
    workspace_query_result(&workspace, request_id, &bounded)
}

fn workspace_query_result(
    workspace: &mneme_store::Workspace,
    request_id: &str,
    bounded: &mneme_cli::globalworkspace::read::dto::BoundedWorkspaceBundle,
) -> Result<FramedReply, mneme_api::ApiError> {
    let id = serde_json::to_string(request_id).map_err(|_| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, "cannot encode request ID")
    })?;
    // Only the nested bundle is budgeted; embed its prepacked bytes verbatim.
    let text = format!(
        r#"{{"requestId":{id},"result":{}}}"#,
        bounded.serialized_json
    );
    let reply = FramedReply::from_text(&text);
    // Framing is complete. Never hand a stale bundle to the stdio adapter.
    bounded
        .recheck_eligibility(workspace)
        .map_err(gw_api_error)?;
    Ok(reply)
}

/// Bind consolidation and review attribution to the authenticated session.
///
/// An explicit actor is accepted only when it names the same principal; the
/// principal itself is always what the receipt records.
fn consolidation_actor<'a>(
    session: &'a mneme_api::LocalSession,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<&'a str, mneme_api::ApiError> {
    let actor = optional_non_empty_str(object, "actor")?;
    if actor.is_some_and(|actor| actor != session.principal.as_str()) {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            "actor must match the authenticated session principal",
        ));
    }
    Ok(&session.principal)
}

fn parse_workspace_query(
    object: &serde_json::Map<String, serde_json::Value>,
    default_actor: &str,
) -> Result<WorkspaceQueryInput, mneme_api::ApiError> {
    Ok(WorkspaceQueryInput {
        query: required_str(object, "query")?.to_owned(),
        at: parse_optional_timestamp(object.get("at"))?,
        max_items: optional_positive_u64(object, "max_items")?
            .unwrap_or(DEFAULT_WORKSPACE_MAX_ITEMS),
        max_bytes: optional_positive_u64(object, "max_bytes")?
            .unwrap_or(DEFAULT_WORKSPACE_MAX_BYTES),
        disputed_policy: parse_disputed_policy(object)?,
        actor: workspace_query_actor(object, default_actor)?,
    })
}

fn workspace_query_actor(
    object: &serde_json::Map<String, serde_json::Value>,
    default_actor: &str,
) -> Result<String, mneme_api::ApiError> {
    Ok(optional_non_empty_str(object, "actor")?
        .unwrap_or(default_actor)
        .to_owned())
}

fn parse_disputed_policy(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<mneme_cli::globalworkspace::read::support::DisputedPolicy, mneme_api::ApiError> {
    if optional_bool(object, "include_disputed")?.unwrap_or(false) {
        Ok(mneme_cli::globalworkspace::read::support::DisputedPolicy::Include)
    } else {
        Ok(mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude)
    }
}

fn workspace_query_bundle(
    workspace: &mut mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    input: WorkspaceQueryInput,
) -> Result<mneme_cli::globalworkspace::read::dto::BoundedWorkspaceBundle, mneme_api::ApiError> {
    mneme_cli::globalworkspace::read::workspace_query(
        workspace,
        &mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
            query: input.query,
            scope: Some(scope),
            at: input.at,
            max_items: input.max_items,
            max_bytes: input.max_bytes,
            disputed_policy: input.disputed_policy,
            actor: input.actor,
        },
    )
    .map_err(gw_api_error)
}

fn run_propose_consolidation(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let actor = consolidation_actor(local_session, object)?;
    let proposal = parse_proposal(object, scope, actor)?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    let receipt =
        mneme_cli::globalworkspace::proposals::propose_consolidation(&mut workspace, &proposal)
            .map_err(gw_api_error)?;
    let receipt_json = serde_json::to_value(&receipt)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "receipt": receipt_json,
    }))
}

fn parse_proposal(
    object: &serde_json::Map<String, serde_json::Value>,
    scope: mneme_core::ScopeId,
    actor: &str,
) -> Result<mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest, mneme_api::ApiError>
{
    let proposal_value = object
        .get("proposal")
        .ok_or_else(|| mneme_api::ApiError::invalid("proposal object is required"))?;
    let input = parse_proposal_input(proposal_value, scope)?;
    let at = parse_optional_timestamp(object.get("at"))?;
    let idempotency_key = optional_non_empty_str(object, "idempotency_key")?.map(ToOwned::to_owned);
    Ok(
        mneme_cli::globalworkspace::proposals::ProposeConsolidationRequest {
            input,
            actor: actor.to_owned(),
            idempotency_key,
            at,
        },
    )
}

fn parse_proposal_input(
    value: &serde_json::Value,
    scope: mneme_core::ScopeId,
) -> Result<mneme_cli::globalworkspace::proposals::ProvisionalConsolidationInput, mneme_api::ApiError>
{
    let mut input: mneme_cli::globalworkspace::proposals::ProvisionalConsolidationInput =
        serde_json::from_value(value.clone()).map_err(|error| {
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
    Ok(input)
}

fn run_review_consolidation(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let actor = consolidation_actor(local_session, object)?;
    let review = parse_review(object, actor)?;
    let mut workspace = open_workspace(&local_session.workspace_root, cache)?;
    ensure_review_target_in_scope(&workspace, review.proposal_id, scope)?;
    let receipt =
        mneme_cli::globalworkspace::proposals::review_consolidation(&mut workspace, &review)
            .map_err(gw_api_error)?;
    let receipt_json = serde_json::to_value(&receipt)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "receipt": receipt_json,
    }))
}

/// Fail closed if the target proposal does not exist in the authorized scope.
fn ensure_review_target_in_scope(
    workspace: &mneme_store::Workspace,
    proposal_id: mneme_core::RecordId,
    scope: mneme_core::ScopeId,
) -> Result<(), mneme_api::ApiError> {
    let target = workspace
        .current_record(proposal_id)
        .map_err(mneme_api::ApiError::from_store)?
        .ok_or_else(mneme_api::ApiError::missing)?;
    if target.scope != scope {
        return Err(mneme_api::ApiError::missing());
    }
    Ok(())
}

fn parse_review(
    object: &serde_json::Map<String, serde_json::Value>,
    actor: &str,
) -> Result<mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest, mneme_api::ApiError>
{
    let proposal_id = parse_record_id(required_non_empty_str(object, "proposal_id")?)?;
    let action = parse_review_action(required_non_empty_str(object, "action")?)?;
    let options = parse_review_options(object, action, actor)?;
    Ok(
        mneme_cli::globalworkspace::proposals::ReviewConsolidationRequest {
            proposal_id,
            action,
            actor: options.actor,
            policy: options.policy,
            rationale: options.rationale,
            at: options.at,
            idempotency_key: options.idempotency_key,
        },
    )
}

struct ReviewOptions {
    actor: String,
    policy: String,
    rationale: String,
    at: mneme_core::Timestamp,
    idempotency_key: Option<String>,
}

fn parse_review_options(
    object: &serde_json::Map<String, serde_json::Value>,
    action: mneme_cli::globalworkspace::proposals::ReviewAction,
    actor: &str,
) -> Result<ReviewOptions, mneme_api::ApiError> {
    let at = parse_optional_timestamp(object.get("at"))?;
    let policy = optional_non_empty_str(object, "policy")?
        .unwrap_or(DEFAULT_REVIEW_POLICY)
        .to_owned();
    let rationale = review_rationale(object, action)?;
    let idempotency_key = optional_non_empty_str(object, "idempotency_key")?.map(ToOwned::to_owned);
    Ok(ReviewOptions {
        actor: actor.to_owned(),
        policy,
        rationale,
        at,
        idempotency_key,
    })
}

fn parse_review_action(
    text: &str,
) -> Result<mneme_cli::globalworkspace::proposals::ReviewAction, mneme_api::ApiError> {
    match text {
        "validate" => Ok(mneme_cli::globalworkspace::proposals::ReviewAction::Validate),
        "promote" => Ok(mneme_cli::globalworkspace::proposals::ReviewAction::Promote),
        "reject" => Ok(mneme_cli::globalworkspace::proposals::ReviewAction::Reject),
        other => Err(mneme_api::ApiError::invalid(format!(
            "unsupported review action {other:?}; expected validate, promote, or reject"
        ))),
    }
}

fn review_rationale(
    object: &serde_json::Map<String, serde_json::Value>,
    action: mneme_cli::globalworkspace::proposals::ReviewAction,
) -> Result<String, mneme_api::ApiError> {
    Ok(optional_non_empty_str(object, "rationale")?
        .unwrap_or_else(|| action.default_rationale())
        .to_owned())
}

fn parse_record_id(text: &str) -> Result<mneme_core::RecordId, mneme_api::ApiError> {
    mneme_core::RecordId::from_hex(text)
        .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))
}

fn run_entity_find(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let input = parse_entity_query(object)?;
    let workspace = open_workspace(&local_session.workspace_root, cache)?;
    let page = entity_page(&workspace, scope, input)?;
    let entities = page.items.iter().map(entity_json).collect::<Vec<_>>();
    Ok(serde_json::json!({
        "requestId": request_id,
        "entities": entities,
        "hasMore": page.has_more,
        "nextAfter": page.next_after.map(|id| id.to_hex()),
    }))
}

struct EntityQueryInput {
    external_id: Option<String>,
    entity_type: Option<String>,
    after: Option<mneme_core::RecordId>,
    limit: Option<u32>,
}

fn parse_entity_query(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<EntityQueryInput, mneme_api::ApiError> {
    Ok(EntityQueryInput {
        external_id: optional_non_empty_str(object, "external_id")?.map(ToOwned::to_owned),
        entity_type: optional_non_empty_str(object, "entity_type")?.map(ToOwned::to_owned),
        after: optional_record_id(object, "after")?,
        limit: optional_positive_u32(object, "limit")?,
    })
}

fn entity_page(
    workspace: &mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    input: EntityQueryInput,
) -> Result<mneme_store::MetadataPage<mneme_store::EntityMetadata>, mneme_api::ApiError> {
    workspace
        .query_entities(&mneme_store::EntityQuery {
            scope: Some(scope),
            entity_type: input.entity_type,
            external_id: input.external_id,
            after: input.after,
            limit: input.limit,
        })
        .map_err(mneme_api::ApiError::from_store)
}

fn entity_json(entity: &mneme_store::EntityMetadata) -> serde_json::Value {
    serde_json::json!({
        "recordId": entity.record_id.to_hex(),
        "revisionId": entity.revision_id.to_hex(),
        "scope": entity.scope.to_string(),
        "entityType": entity.entity_type,
        "label": entity.label,
        "externalId": entity.external_id,
    })
}

fn run_document_list(
    local_session: &mneme_api::LocalSession,
    cache: &mneme_store::SharedRecordCache,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let input = parse_document_query(object)?;
    let workspace = open_workspace(&local_session.workspace_root, cache)?;
    let page = document_page(&workspace, scope, input)?;
    let documents = page.items.iter().map(document_json).collect::<Vec<_>>();
    Ok(serde_json::json!({
        "requestId": request_id,
        "documents": documents,
        "hasMore": page.has_more,
        "nextAfter": page.next_after.map(|id| id.to_hex()),
    }))
}

struct DocumentQueryInput {
    path: Option<String>,
    after: Option<mneme_core::RecordId>,
    limit: Option<u32>,
}

fn parse_document_query(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<DocumentQueryInput, mneme_api::ApiError> {
    Ok(DocumentQueryInput {
        path: optional_non_empty_str(object, "path")?.map(ToOwned::to_owned),
        after: optional_record_id(object, "after")?,
        limit: optional_positive_u32(object, "limit")?,
    })
}

fn document_page(
    workspace: &mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    input: DocumentQueryInput,
) -> Result<mneme_store::MetadataPage<mneme_store::DocumentMetadata>, mneme_api::ApiError> {
    workspace
        .query_documents(&mneme_store::DocumentQuery {
            scope: Some(scope),
            path: input.path,
            after: input.after,
            limit: input.limit,
        })
        .map_err(mneme_api::ApiError::from_store)
}

fn document_json(document: &mneme_store::DocumentMetadata) -> serde_json::Value {
    serde_json::json!({
        "recordId": document.record_id.to_hex(),
        "revisionId": document.revision_id.to_hex(),
        "scope": document.scope.to_string(),
        "path": document.path,
        "title": document.title,
        "sourceRevisionId": document.source_revision_id.map(|id| id.to_hex()),
    })
}

fn optional_record_id(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<Option<mneme_core::RecordId>, mneme_api::ApiError> {
    let Some(hex) = optional_non_empty_str(object, field)? else {
        return Ok(None);
    };
    parse_record_id(hex).map(Some)
}

const WORKSPACE_QUERY_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "query",
    "at",
    "max_items",
    "max_bytes",
    "include_disputed",
    "actor",
];
const PROPOSE_CONSOLIDATION_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "proposal",
    "actor",
    "idempotency_key",
    "at",
];
const REVIEW_CONSOLIDATION_FIELDS: &[&str] = &[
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
];
const ENTITY_FIND_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "external_id",
    "entity_type",
    "after",
    "limit",
];
const DOCUMENT_LIST_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "path",
    "after",
    "limit",
];
const CHECK_DSL_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "source",
    "format",
    "file",
    "layer",
    "strict",
    "accept",
];
const BITEMPORAL_DIFF_FIELDS: &[&str] = &[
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
];

fn allowed_fields(name: &str) -> &'static [&'static str] {
    match name {
        TOOL_WORKSPACE_QUERY => WORKSPACE_QUERY_FIELDS,
        TOOL_PROPOSE_CONSOLIDATION => PROPOSE_CONSOLIDATION_FIELDS,
        TOOL_REVIEW_CONSOLIDATION => REVIEW_CONSOLIDATION_FIELDS,
        TOOL_ENTITY_FIND => ENTITY_FIND_FIELDS,
        TOOL_DOCUMENT_LIST => DOCUMENT_LIST_FIELDS,
        TOOL_CHECK_DSL => CHECK_DSL_FIELDS,
        TOOL_BITEMPORAL_DIFF => BITEMPORAL_DIFF_FIELDS,
        _ => &[],
    }
}

fn check_allowed_fields(
    name: &str,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), mneme_api::ApiError> {
    let allowed = allowed_fields(name);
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

fn open_read_only_workspace(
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

fn gw_api_error(error: mneme_cli::globalworkspace::WorkspaceError) -> mneme_api::ApiError {
    match error {
        mneme_cli::globalworkspace::WorkspaceError::InvalidInput(message) => {
            mneme_api::ApiError::invalid(message)
        }
        error @ mneme_cli::globalworkspace::WorkspaceError::BudgetTooSmall { .. } => {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Limit, error.to_string())
        }
        mneme_cli::globalworkspace::WorkspaceError::StaleEligibility { pinned, current } => {
            mneme_api::ApiError::from_store(mneme_store::Failure::BarrierAdvanced {
                pinned,
                current,
            })
        }
        mneme_cli::globalworkspace::WorkspaceError::NotFound(_) => mneme_api::ApiError::missing(),
        mneme_cli::globalworkspace::WorkspaceError::PolicyRefused(message) => {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Conflict, message)
        }
        mneme_cli::globalworkspace::WorkspaceError::Store(message)
        | mneme_cli::globalworkspace::WorkspaceError::Memory(message)
        | mneme_cli::globalworkspace::WorkspaceError::Recall(message)
        | mneme_cli::globalworkspace::WorkspaceError::Serialization(message) => {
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
                "actor": { "type": "string", "minLength": 1, "description": "Optional; must exactly match the authenticated session principal, which is recorded as the actor." },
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
                "actor": { "type": "string", "minLength": 1, "description": "Optional; must exactly match the authenticated session principal, which is recorded as the actor." },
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
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let report = check_dsl_report(local_session, object, scope)?;
    let report_json = serde_json::to_value(&report)
        .map_err(|err| mneme_api::ApiError::invalid(err.to_string()))?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "report": report_json,
    }))
}

fn check_dsl_report(
    local_session: &mneme_api::LocalSession,
    object: &serde_json::Map<String, serde_json::Value>,
    scope: mneme_core::ScopeId,
) -> Result<mneme_cli::dsl::check::Report, mneme_api::ApiError> {
    let source = required_str(object, "source")?;
    let file = optional_non_empty_str(object, "file")?.unwrap_or("<mcp-inline>.mneme");
    let (options, format) = parse_check_options(object, &local_session.workspace_root)?;
    let scoped_source = scoped_dsl_source(source, format, scope);
    let input = mneme_cli::dsl::parser::SourceInput {
        file,
        text: &scoped_source,
        format,
    };
    mneme_cli::dsl::check::eval_text(input, &options)
        .map_err(|err| mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, err))
}

fn parse_check_options(
    object: &serde_json::Map<String, serde_json::Value>,
    vault: &std::path::Path,
) -> Result<
    (
        mneme_cli::dsl::check::Options,
        mneme_cli::dsl::parser::SourceFormat,
    ),
    mneme_api::ApiError,
> {
    let format = parse_dsl_format(object)?;
    let layer = parse_check_layer(object)?;
    let (strict, ratification) = parse_check_modes(object)?;
    let options = mneme_cli::dsl::check::Options {
        vault: Some(vault.to_path_buf()),
        layer,
        strict,
        ratification,
    };
    Ok((options, format))
}

fn parse_check_modes(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<
    (
        mneme_cli::dsl::check::StrictMode,
        mneme_cli::dsl::compiler::RatificationMode,
    ),
    mneme_api::ApiError,
> {
    let is_strict = optional_bool(object, "strict")?.unwrap_or(false);
    let is_accept = optional_bool(object, "accept")?.unwrap_or(false);
    let strict = if is_strict {
        mneme_cli::dsl::check::StrictMode::Strict
    } else {
        mneme_cli::dsl::check::StrictMode::Normal
    };
    let ratification = if is_accept {
        mneme_cli::dsl::compiler::RatificationMode::AcceptAllAsserts
    } else {
        mneme_cli::dsl::compiler::RatificationMode::ExplicitRatifyOnly
    };
    Ok((strict, ratification))
}

fn parse_dsl_format(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<mneme_cli::dsl::parser::SourceFormat, mneme_api::ApiError> {
    match optional_non_empty_str(object, "format")? {
        None | Some("mneme") => Ok(mneme_cli::dsl::parser::SourceFormat::Mneme),
        Some("asciidoc") | Some("adoc") => Ok(mneme_cli::dsl::parser::SourceFormat::AsciiDoc),
        Some(other) => Err(mneme_api::ApiError::invalid(format!(
            "unsupported format {other:?}; expected mneme or asciidoc"
        ))),
    }
}

fn parse_check_layer(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<mneme_memory::QueryLayer, mneme_api::ApiError> {
    match optional_non_empty_str(object, "layer")? {
        None | Some("shadow") => Ok(mneme_memory::QueryLayer::Shadow),
        Some("certain") => Ok(mneme_memory::QueryLayer::Certain),
        Some(other) => Err(mneme_api::ApiError::invalid(format!(
            "unsupported layer {other:?}; expected certain or shadow"
        ))),
    }
}

fn scoped_dsl_source(
    source: &str,
    format: mneme_cli::dsl::parser::SourceFormat,
    scope: mneme_core::ScopeId,
) -> String {
    if source
        .lines()
        .any(|line| line.trim_start().starts_with("scope "))
    {
        source.to_owned()
    } else if matches!(format, mneme_cli::dsl::parser::SourceFormat::Mneme) {
        format!("scope {scope}\n{source}")
    } else {
        source.to_owned()
    }
}

struct SlotQuery {
    scope: mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    layer: mneme_memory::QueryLayer,
    slots: Vec<(mneme_core::RecordId, String)>,
}

fn run_bitemporal_diff(
    local_session: &mneme_api::LocalSession,
    request: AuthorizedRequest<'_>,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let AuthorizedRequest { request_id, scope } = request;
    let at = parse_optional_timestamp(object.get("at"))?;
    let layer = parse_diff_layer(object)?;
    let (diff, queried_slots) =
        compute_bitemporal_diff(local_session, object, scope.clone(), at, layer)?;
    Ok(serde_json::json!({
        "requestId": request_id,
        "diff": crate::memorycmd::bitemporal_diff_json(&diff, &scope, at, &queried_slots),
    }))
}

fn compute_bitemporal_diff(
    local_session: &mneme_api::LocalSession,
    object: &serde_json::Map<String, serde_json::Value>,
    scope: mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    layer: mneme_memory::QueryLayer,
) -> Result<
    (
        mneme_memory::BitemporalDiff,
        Vec<mneme_memory::SlotDiffEntry>,
    ),
    mneme_api::ApiError,
> {
    let setup = prepare_diff(local_session, object)?;
    compute_diff(
        &setup.workspace,
        setup.revisions,
        DiffQuery {
            valid_window: setup.valid_window,
            slots: SlotQuery {
                scope,
                at,
                layer,
                slots: setup.slots,
            },
        },
    )
}

struct DiffSetup {
    workspace: mneme_store::Workspace,
    revisions: (
        mneme_core::WorkspaceRevisionId,
        mneme_core::WorkspaceRevisionId,
    ),
    valid_window: mneme_kernel::temporal::Period,
    slots: Vec<(mneme_core::RecordId, String)>,
}

fn prepare_diff(
    local_session: &mneme_api::LocalSession,
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<DiffSetup, mneme_api::ApiError> {
    let workspace = read_only_workspace(&local_session.workspace_root)?;
    let head = workspace
        .current_revision()
        .map_err(mneme_api::ApiError::from_store)?;
    let revisions = parse_diff_revisions(object, head)?;
    let valid_window = parse_valid_window(object)?;
    let slots = parse_mcp_slots(object.get("slots"))?;
    Ok(DiffSetup {
        workspace,
        revisions,
        valid_window,
        slots,
    })
}

struct DiffQuery {
    valid_window: mneme_kernel::temporal::Period,
    slots: SlotQuery,
}

fn compute_diff(
    workspace: &mneme_store::Workspace,
    revisions: (
        mneme_core::WorkspaceRevisionId,
        mneme_core::WorkspaceRevisionId,
    ),
    query: DiffQuery,
) -> Result<
    (
        mneme_memory::BitemporalDiff,
        Vec<mneme_memory::SlotDiffEntry>,
    ),
    mneme_api::ApiError,
> {
    let (view_a, view_b) = load_views(workspace, revisions)?;
    let diff = bitemporal_diff(&view_a, &view_b, query.valid_window, query.slots.layer)?;
    let slots = requested_slots(&view_a, &view_b, query.slots, &diff)?;
    Ok((diff, slots))
}

fn bitemporal_diff(
    view_a: &mneme_memory::View,
    view_b: &mneme_memory::View,
    valid_window: mneme_kernel::temporal::Period,
    layer: mneme_memory::QueryLayer,
) -> Result<mneme_memory::BitemporalDiff, mneme_api::ApiError> {
    mneme_memory::View::bitemporal_diff_in_layer(view_a, view_b, valid_window, layer).map_err(
        |error| mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, error.to_string()),
    )
}

fn read_only_workspace(
    root: &std::path::Path,
) -> Result<mneme_store::Workspace, mneme_api::ApiError> {
    mneme_store::Workspace::open_read_only(
        root,
        mneme_store::WorkspaceConfig {
            clock: Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(0),
            )),
            faults: Box::new(mneme_store::NoFaults),
        },
    )
    .map_err(mneme_api::ApiError::from_store)
}

fn parse_diff_layer(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<mneme_memory::QueryLayer, mneme_api::ApiError> {
    match optional_non_empty_str(object, "layer")? {
        None | Some("certain") => Ok(mneme_memory::QueryLayer::Certain),
        Some("shadow") => Ok(mneme_memory::QueryLayer::Shadow),
        Some(other) => Err(mneme_api::ApiError::invalid(format!(
            "unsupported layer {other:?}; expected certain or shadow"
        ))),
    }
}

fn parse_diff_revisions(
    object: &serde_json::Map<String, serde_json::Value>,
    head: mneme_core::WorkspaceRevisionId,
) -> Result<
    (
        mneme_core::WorkspaceRevisionId,
        mneme_core::WorkspaceRevisionId,
    ),
    mneme_api::ApiError,
> {
    let rev_a = match optional_non_empty_str(object, "from_revision")? {
        Some(hex) => parse_workspace_revision(hex)?,
        None => head,
    };
    let rev_b = match optional_non_empty_str(object, "to_revision")? {
        Some(hex) => parse_workspace_revision(hex)?,
        None => head,
    };
    Ok((rev_a, rev_b))
}

fn parse_workspace_revision(
    text: &str,
) -> Result<mneme_core::WorkspaceRevisionId, mneme_api::ApiError> {
    mneme_core::WorkspaceRevisionId::from_hex(text)
        .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))
}

fn parse_valid_window(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<mneme_kernel::temporal::Period, mneme_api::ApiError> {
    let start_bound = match optional_non_empty_str(object, "start")? {
        Some(text) => i128::from(parse_timestamp_nanos(text)?),
        None => mneme_kernel::temporal::NEG_INF,
    };
    let end_bound = match optional_non_empty_str(object, "end")? {
        Some(text) => i128::from(parse_timestamp_nanos(text)?),
        None => mneme_kernel::temporal::POS_INF,
    };
    Ok(mneme_kernel::temporal::Period {
        start: start_bound,
        stop: end_bound,
    })
}

fn parse_timestamp_nanos(text: &str) -> Result<i64, mneme_api::ApiError> {
    mneme_core::Timestamp::parse(text)
        .map(mneme_core::Timestamp::nanos)
        .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))
}

fn load_views(
    workspace: &mneme_store::Workspace,
    revisions: (
        mneme_core::WorkspaceRevisionId,
        mneme_core::WorkspaceRevisionId,
    ),
) -> Result<(mneme_memory::View, mneme_memory::View), mneme_api::ApiError> {
    let view_a = load_view(workspace, revisions.0)?;
    let view_b = load_view(workspace, revisions.1)?;
    Ok((view_a, view_b))
}

fn load_view(
    workspace: &mneme_store::Workspace,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_memory::View, mneme_api::ApiError> {
    crate::memorycmd::load_view_at(workspace, revision).map_err(|error| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, error.to_string())
    })
}

fn requested_slots(
    view_a: &mneme_memory::View,
    view_b: &mneme_memory::View,
    query: SlotQuery,
    diff: &mneme_memory::BitemporalDiff,
) -> Result<Vec<mneme_memory::SlotDiffEntry>, mneme_api::ApiError> {
    if query.slots.is_empty() {
        return Ok(diff.slots.clone());
    }
    mneme_memory::View::slot_diff(
        view_a,
        view_b,
        &mneme_memory::SlotDiffRequest {
            scope: query.scope,
            at: query.at,
            layer: query.layer,
            slots: query.slots,
        },
    )
    .map_err(|error| mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, error.to_string()))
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
    items.iter().map(parse_mcp_slot).collect()
}

fn parse_mcp_slot(
    item: &serde_json::Value,
) -> Result<(mneme_core::RecordId, String), mneme_api::ApiError> {
    let object = item
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("each slot must be an object"))?;
    let subject_hex = required_non_empty_str(object, "subject")?;
    let predicate = required_non_empty_str(object, "predicate")?;
    let subject = mneme_core::RecordId::from_hex(subject_hex)
        .map_err(|msg| mneme_api::ApiError::invalid(msg.to_owned()))?;
    Ok((subject, predicate.to_owned()))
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

#[cfg(test)]
#[allow(clippy::expect_used)] // assertion context for synthetic fixtures
mod tests {
    #[test]
    fn consolidation_actor_must_match_authenticated_principal() {
        let scope = mneme_cli::globalworkspace::parse_scope_id("project:demo").expect("scope");
        let principal = " session-operator ";
        let session =
            mneme_api::LocalSession::for_scope(principal, "unused", scope).expect("session");
        let mut args = serde_json::Map::new();
        assert_eq!(
            super::consolidation_actor(&session, &args).expect("omitted actor"),
            principal
        );

        args.insert("actor".to_owned(), serde_json::json!(principal));
        assert_eq!(
            super::consolidation_actor(&session, &args).expect("match"),
            principal
        );

        args.insert("actor".to_owned(), serde_json::json!(principal.trim()));
        let error = super::consolidation_actor(&session, &args).expect_err("actor mismatch");
        assert_eq!(error.code, mneme_api::ApiErrorCode::Denied);
    }

    #[test]
    fn workspace_query_result_preserves_bytes_and_refuses_stale_output() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut workspace = mneme_store::Workspace::create(temp.path(), crate::workspace_config())
            .expect("workspace");
        let query = "synthetic workspace query";
        let request = mneme_cli::globalworkspace::read::WorkspaceQueryRequest {
            query: query.to_owned(),
            scope: Some(mneme_cli::globalworkspace::parse_scope_id("project:demo").expect("scope")),
            at: mneme_core::Timestamp::parse("2026-11-24T18:00:00Z").expect("time"),
            max_items: 1,
            max_bytes: 1024,
            disputed_policy: mneme_cli::globalworkspace::read::support::DisputedPolicy::Exclude,
            actor: "session-operator".to_owned(),
        };
        let packed = mneme_cli::globalworkspace::read::workspace_query(&mut workspace, &request)
            .expect("query");
        let result = super::workspace_query_result(&workspace, "q1", &packed)
            .expect("current result")
            .into_rpc_result()
            .expect("encoded MCP result");
        assert_eq!(result["isError"], false);
        let text = result["content"][0]["text"].as_str().expect("tool text");
        assert!(text.contains(packed.serialized_json.as_str()));
        let response: serde_json::Value = serde_json::from_str(text).expect("response envelope");
        assert_eq!(
            response["result"]["budget"]["serialized_bytes"],
            packed.serialized_json.len() as u64
        );

        workspace
            .advance_eligibility_barrier()
            .expect("advance barrier");
        let error =
            super::workspace_query_result(&workspace, "q1", &packed).expect_err("stale result");
        assert_eq!(error.code, mneme_api::ApiErrorCode::Conflict);
        let diagnostics = super::super::DiagnosticOutput::new();
        let result =
            super::super::structured_tool_error(error, &diagnostics).expect("encode tool error");
        assert_eq!(result["isError"], true);
        let text = result["content"][0]["text"].as_str().expect("tool text");
        assert!(!text.contains(mneme_cli::globalworkspace::GLOBAL_WORKSPACE_BUNDLE_SCHEMA));
        assert!(!text.contains(query));
    }
}
