//! Wave 6 recall options (`lexical_version`, `language_hint`, `temporal_constraint`,
//! `relative_temporal_policy`, `query_budget_bytes`) for MCP (`mneme_recall`)
//! and CLI (`mneme memory recall`).
//!
//! Calls without any Wave 6 options continue to route through `mneme_api`
//! untouched for 100% backwards compatibility. Calls specifying Wave 6 options
//! execute through `mneme_recall::Service::recall_with_options` and emit the
//! same `mneme.agent-result` v1 envelope enriched with transparent
//! `query-budget`, `temporal-plan`, `lexical-version`, and `index-versions`
//! metadata.

const CONTRACT_VERSION: u64 = 1;
const MAX_LANGUAGE_TAG_BYTES: usize = 32;
const DEFAULT_MAX_ITEMS: u64 = 8;
const DEFAULT_MAX_CONTEXT_BYTES: u64 = 4096;
const DEFAULT_MAX_QUOTE_BYTES: u64 = 1024;
const DEFAULT_MAX_TIME_MS: u64 = 500;
const MAX_REQUEST_ID_BYTES: usize = 256;

/// Maximum serialized byte size of one Wave 6 `mneme_recall` MCP response.
pub const MAX_MCP_RESPONSE_BYTES: u64 = crate::branches::MAX_MCP_RESPONSE_BYTES;
/// Maximum `max_items` budget accepted by Wave 6 `mneme_recall`.
pub const MAX_RECALL_ITEMS: u64 = 128;
/// Maximum `max_context_bytes` budget accepted by Wave 6 `mneme_recall`.
pub const MAX_RECALL_CONTEXT_BYTES: u64 = 131_072;
/// Maximum `max_quote_bytes` budget accepted by Wave 6 `mneme_recall`.
pub const MAX_RECALL_QUOTE_BYTES: u64 = 16_384;
/// Maximum `max_time_ms` budget accepted by Wave 6 `mneme_recall`.
pub const MAX_RECALL_TIME_MS: u64 = 30_000;

/// Optional Wave 6 argument names accepted by `mneme_recall`.
pub const WAVE6_FIELDS: &[&str] = &[
    "lexical_version",
    "language_hint",
    "temporal_constraint",
    "relative_temporal_policy",
    "query_budget_bytes",
];

/// Full allowed argument set for `mneme_recall` on `mneme agent mcp`.
pub const AGENT_RECALL_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "revision",
    "query",
    "at",
    "temporal",
    "modes",
    "allow_stale",
    "allow_fallback",
    "allow_partial",
    "include_disputed",
    "include_hypothetical",
    "max_items",
    "max_context_bytes",
    "max_quote_bytes",
    "max_time_ms",
    "lexical_version",
    "language_hint",
    "temporal_constraint",
    "relative_temporal_policy",
    "query_budget_bytes",
];

/// Full allowed argument set for `mneme_recall` on `mnemed`.
pub const DAEMON_RECALL_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "revision",
    "query",
    "at",
    "temporal",
    "modes",
    "allow_stale",
    "allow_fallback",
    "allow_partial",
    "include_disputed",
    "include_hypothetical",
    "max_items",
    "max_context_bytes",
    "max_quote_bytes",
    "max_time_ms",
    "lexical_version",
    "language_hint",
    "temporal_constraint",
    "relative_temporal_policy",
    "query_budget_bytes",
];

/// How budget integers are encoded by the caller transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum BudgetEncoding {
    /// Canonical decimal string (`mneme agent mcp`).
    DecimalString,
    /// Non-negative JSON integer (`mnemed`).
    JsonInteger,
}

/// Whether `arguments` contains any Wave 6 `RecallOptions` field.
pub fn has_wave6_options(arguments: Option<&serde_json::Value>) -> bool {
    let Some(object) = arguments.and_then(serde_json::Value::as_object) else {
        return false;
    };
    WAVE6_FIELDS.iter().any(|field| object.contains_key(*field))
}

/// Validated `mneme_recall` call carrying Wave 6 `RecallOptions`.
#[derive(Clone, Debug)]
pub struct PlannedRecallCall {
    pub request_id: String,
    pub scope: mneme_core::ScopeId,
    pub revision: Option<mneme_core::WorkspaceRevisionId>,
    pub query: String,
    pub at: mneme_core::Timestamp,
    pub temporal: mneme_recall::TemporalMode,
    pub modes: std::collections::BTreeSet<mneme_recall::Mode>,
    pub allow_stale: bool,
    pub allow_fallback: bool,
    pub allow_partial: bool,
    pub include_disputed: bool,
    pub include_hypothetical: bool,
    pub max_items: u64,
    pub max_context_bytes: u64,
    pub max_quote_bytes: u64,
    pub max_time_ms: u64,
    pub options: mneme_recall::RecallOptions,
}

/// Parse and validate a `mneme_recall` call carrying Wave 6 options.
pub fn parse_call(
    arguments: Option<&serde_json::Value>,
    scope_binding: crate::branches::mcp::ScopeBinding<'_>,
    budget_encoding: BudgetEncoding,
) -> Result<PlannedRecallCall, mneme_api::ApiError> {
    let object = arguments
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| mneme_api::ApiError::invalid("mneme_recall arguments must be an object"))?;
    let allowed = match budget_encoding {
        BudgetEncoding::DecimalString => AGENT_RECALL_ARGUMENTS,
        BudgetEncoding::JsonInteger => DAEMON_RECALL_ARGUMENTS,
    };
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "mneme_recall does not accept the argument {key:?}"
            )));
        }
    }
    let version = object
        .get("contract_version")
        .and_then(serde_json::Value::as_u64);
    if version != Some(CONTRACT_VERSION) {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::UnsupportedVersion,
            "mneme_recall requires contract_version 1",
        ));
    }
    let request_id = required_text(object, "request_id")?;
    if request_id.trim().is_empty() || request_id.len() > MAX_REQUEST_ID_BYTES {
        return Err(mneme_api::ApiError::invalid(
            "request_id must be non-empty and at most 256 bytes",
        ));
    }
    let scope = resolve_scope(object, scope_binding)?;
    let revision = match object.get("revision") {
        None => None,
        Some(value) => {
            let text = value
                .as_str()
                .ok_or_else(|| mneme_api::ApiError::invalid("revision must be a 32-hex string"))?;
            Some(
                mneme_core::WorkspaceRevisionId::from_hex(text)
                    .map_err(mneme_api::ApiError::invalid)?,
            )
        }
    };
    let query = required_text(object, "query")?.to_owned();
    let at_text = required_text(object, "at")?;
    let at = mneme_core::Timestamp::parse(at_text)
        .map_err(|msg| mneme_api::ApiError::invalid(format!("invalid at timestamp: {msg}")))?;
    let temporal = parse_temporal_mode(object.get("temporal"))?;
    let modes = parse_modes(object.get("modes"))?;
    let allow_stale = optional_bool(object, "allow_stale", false)?;
    let allow_fallback = optional_bool(object, "allow_fallback", true)?;
    let allow_partial = optional_bool(object, "allow_partial", true)?;
    let include_disputed = optional_bool(object, "include_disputed", false)?;
    let include_hypothetical = optional_bool(object, "include_hypothetical", false)?;
    let max_items = bounded_budget(
        object,
        "max_items",
        DEFAULT_MAX_ITEMS,
        MAX_RECALL_ITEMS,
        budget_encoding,
    )?;
    let max_context_bytes = bounded_budget(
        object,
        "max_context_bytes",
        DEFAULT_MAX_CONTEXT_BYTES,
        MAX_RECALL_CONTEXT_BYTES,
        budget_encoding,
    )?;
    let max_quote_bytes = bounded_budget(
        object,
        "max_quote_bytes",
        DEFAULT_MAX_QUOTE_BYTES,
        MAX_RECALL_QUOTE_BYTES,
        budget_encoding,
    )?;
    let max_time_ms = bounded_budget(
        object,
        "max_time_ms",
        DEFAULT_MAX_TIME_MS,
        MAX_RECALL_TIME_MS,
        budget_encoding,
    )?;
    let options = parse_options(object, budget_encoding)?;
    Ok(PlannedRecallCall {
        request_id: request_id.to_owned(),
        scope,
        revision,
        query,
        at,
        temporal,
        modes,
        allow_stale,
        allow_fallback,
        allow_partial,
        include_disputed,
        include_hypothetical,
        max_items,
        max_context_bytes,
        max_quote_bytes,
        max_time_ms,
        options,
    })
}

/// Execution context for one Wave 6 planned recall call.
pub struct ExecuteInput<'a> {
    pub workspace: &'a mut mneme_store::Workspace,
    pub actor: &'a str,
    pub access: mneme_memory::Access,
    pub semantic: Option<&'a mneme_recall::semantic::SemanticRequest>,
    pub call: &'a PlannedRecallCall,
}

/// Execute `call` through `mneme_recall::Service::recall_with_options` and
/// return a tagged `mneme.agent-result` v1 document with transparent Wave 6
/// diagnostics.
pub fn execute_planned_recall(
    input: ExecuteInput<'_>,
) -> Result<mneme_api::CallResponse, mneme_api::ApiError> {
    let ExecuteInput {
        workspace,
        actor,
        access,
        semantic,
        call,
    } = input;
    let revision = match call.revision {
        Some(rev) => rev,
        None => workspace
            .current_revision()
            .map_err(mneme_api::ApiError::from_store)?,
    };
    let request = mneme_recall::Request {
        actor: actor.to_owned(),
        scope: call.scope.clone(),
        access,
        revision,
        query: call.query.clone(),
        at: call.at,
        temporal: call.temporal,
        modes: call.modes.clone(),
        structured: None,
        semantic: semantic.cloned(),
        graph_ppr: None,
        calibration: None,
        allow_stale: call.allow_stale || call.revision.is_none(),
        allow_fallback: call.allow_fallback,
        allow_partial: call.allow_partial,
        include_disputed: call.include_disputed,
        include_hypothetical: call.include_hypothetical,
        max_items: usize::try_from(call.max_items)
            .map_err(|_| mneme_api::ApiError::invalid("max_items is out of range"))?,
        max_context_bytes: usize::try_from(call.max_context_bytes)
            .map_err(|_| mneme_api::ApiError::invalid("max_context_bytes is out of range"))?,
        max_quote_bytes: usize::try_from(call.max_quote_bytes)
            .map_err(|_| mneme_api::ApiError::invalid("max_quote_bytes is out of range"))?,
        max_time_ms: u128::from(call.max_time_ms),
        cancellation: None,
    };
    let planned = mneme_recall::Service::new(workspace)
        .recall_with_options(request, call.options.clone())
        .map_err(mneme_api::ApiError::from_recall)?;
    let status = execution_status(planned.response.status);
    let ok = status == "ok";
    let value = planned_envelope(&call.request_id, status, &planned, &call.options);
    Ok(mneme_api::CallResponse { value, ok })
}

/// Parse a `lexical_version` string (`"bm25f-v3"` | `"bm25-v2"`).
pub fn parse_lexical_version(text: &str) -> Result<mneme_recall::LexicalVersion, String> {
    match text {
        "bm25f-v3" => Ok(mneme_recall::LexicalVersion::Bm25fV3),
        "bm25-v2" => Ok(mneme_recall::LexicalVersion::Bm25V2),
        other => Err(format!(
            "unsupported lexical_version {other:?}; expected \"bm25f-v3\" or \"bm25-v2\""
        )),
    }
}

/// Canonical CLI/MCP symbol for [`mneme_recall::LexicalVersion`].
pub const fn lexical_version_name(version: mneme_recall::LexicalVersion) -> &'static str {
    match version {
        mneme_recall::LexicalVersion::Bm25fV3 => "bm25f-v3",
        mneme_recall::LexicalVersion::Bm25V2 => "bm25-v2",
    }
}

/// Parse a `relative_temporal_policy` string (`"soft-proximity"` | `"hard-filter"`).
pub fn parse_relative_temporal_policy(
    text: &str,
) -> Result<mneme_recall::RelativeTemporalPolicy, String> {
    match text {
        "soft-proximity" => Ok(mneme_recall::RelativeTemporalPolicy::SoftProximity),
        "hard-filter" => Ok(mneme_recall::RelativeTemporalPolicy::HardFilter),
        other => Err(format!(
            "unsupported relative_temporal_policy {other:?}; expected \"soft-proximity\" or \"hard-filter\""
        )),
    }
}

/// Validate a BCP-47 language tag hint.
pub fn validate_language_hint(text: &str) -> Result<String, String> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed != text
        || trimmed.len() > MAX_LANGUAGE_TAG_BYTES
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(format!(
            "invalid language_hint {text:?}; expected a BCP-47 language tag (1..={MAX_LANGUAGE_TAG_BYTES} ASCII chars)"
        ));
    }
    Ok(trimmed.to_owned())
}

/// Parse a `temporal_constraint` JSON object `{ valid_at?, valid_between?, recorded_between? }`.
pub fn parse_temporal_constraint(
    value: &serde_json::Value,
) -> Result<mneme_recall::TemporalConstraint, mneme_api::ApiError> {
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("temporal_constraint must be a JSON object"))?;
    const ALLOWED: &[&str] = &["valid_at", "valid_between", "recorded_between"];
    for key in object.keys() {
        if !ALLOWED.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported temporal_constraint field {key:?}"
            )));
        }
    }
    let valid_at = match object.get("valid_at") {
        None => None,
        Some(raw) => Some(parse_timestamp_value("valid_at", raw)?),
    };
    let valid_between = match object.get("valid_between") {
        None => None,
        Some(raw) => Some(parse_timestamp_pair("valid_between", raw)?),
    };
    let recorded_between = match object.get("recorded_between") {
        None => None,
        Some(raw) => Some(parse_timestamp_pair("recorded_between", raw)?),
    };
    if valid_at.is_some() && valid_between.is_some() {
        return Err(mneme_api::ApiError::invalid(
            "temporal_constraint cannot specify both valid_at and valid_between",
        ));
    }
    match (valid_at, valid_between, recorded_between) {
        (Some(at), None, None) => Ok(mneme_recall::TemporalConstraint::ValidAt { at }),
        (None, Some((start, end)), None) => {
            Ok(mneme_recall::TemporalConstraint::ValidBetween { start, end })
        }
        (None, None, Some((start, end))) => {
            Ok(mneme_recall::TemporalConstraint::RecordedBetween { start, end })
        }
        (Some(at), None, Some(recorded)) => Ok(mneme_recall::TemporalConstraint::Bitemporal {
            valid: Some((at, at)),
            recorded: Some(recorded),
        }),
        (None, Some(valid), Some(recorded)) => Ok(mneme_recall::TemporalConstraint::Bitemporal {
            valid: Some(valid),
            recorded: Some(recorded),
        }),
        _ => Err(mneme_api::ApiError::invalid(
            "temporal_constraint must specify at least one of valid_at, valid_between, or recorded_between",
        )),
    }
}

/// JSON Schema properties for the optional Wave 6 `mneme_recall` parameters.
pub fn wave6_schema_properties(
    budget_encoding: BudgetEncoding,
) -> Vec<(&'static str, serde_json::Value)> {
    let query_budget_schema = match budget_encoding {
        BudgetEncoding::DecimalString => serde_json::json!({
            "type": "string",
            "pattern": "^[1-9][0-9]*$",
            "description": "Optional active query byte budget override (must be in [1, 262144])."
        }),
        BudgetEncoding::JsonInteger => serde_json::json!({
            "type": "integer",
            "minimum": 1,
            "maximum": mneme_recall::HARD_MAX_QUERY_BYTES,
            "description": "Optional active query byte budget override."
        }),
    };
    vec![
        (
            "lexical_version",
            serde_json::json!({
                "type": "string",
                "enum": ["bm25f-v3", "bm25-v2"],
                "default": "bm25f-v3",
                "description": "Lexical analyzer/scorer version (bm25f-v3 field-weighted BM25F or legacy bm25-v2)."
            }),
        ),
        (
            "language_hint",
            serde_json::json!({
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_LANGUAGE_TAG_BYTES,
                "description": "Optional BCP-47 language tag hint (non-English hints bypass English stemming deterministically)."
            }),
        ),
        (
            "temporal_constraint",
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "valid_at": { "type": "string", "format": "date-time" },
                    "valid_between": {
                        "type": "array",
                        "items": { "type": "string", "format": "date-time" },
                        "minItems": 2,
                        "maxItems": 2
                    },
                    "recorded_between": {
                        "type": "array",
                        "items": { "type": "string", "format": "date-time" },
                        "minItems": 2,
                        "maxItems": 2
                    }
                },
                "description": "Optional bitemporal pushdown filter evaluated against the scope-isolated interval index before scoring."
            }),
        ),
        (
            "relative_temporal_policy",
            serde_json::json!({
                "type": "string",
                "enum": ["soft-proximity", "hard-filter"],
                "default": "soft-proximity",
                "description": "Whether natural-language relative temporal cues act as soft proximity boosts or hard pre-scoring filters."
            }),
        ),
        ("query_budget_bytes", query_budget_schema),
    ]
}

/// Plain JSON serialization of [`mneme_recall::PlannedResponse`] for CLI `mneme memory recall`.
pub fn planned_recall_plain_json(
    planned: &mneme_recall::PlannedResponse,
    options: &mneme_recall::RecallOptions,
) -> serde_json::Value {
    let response = &planned.response;
    let diag = &planned.diagnostics;
    let candidates: Vec<serde_json::Value> = response
        .candidates
        .iter()
        .map(|candidate| {
            serde_json::json!({
                "id": candidate.id,
                "contentKind": candidate.content_kind.name(),
                "text": candidate.text,
                "textTruncated": candidate.text_truncated,
                "quote": candidate.quote,
                "source": candidate.source.map(mneme_core::RecordId::to_hex),
                "sourceRevision": candidate.source_revision.map(mneme_core::RevisionId::to_hex),
                "assertion": candidate.assertion.map(mneme_core::RecordId::to_hex),
                "episode": candidate.episode.map(mneme_core::RecordId::to_hex),
                "entity": candidate.entity.map(mneme_core::RecordId::to_hex),
                "score": candidate.score,
                "origins": candidate.origins.iter().map(|m| m.name()).collect::<Vec<_>>(),
            })
        })
        .collect();
    let temporal_plan = diag.temporal_plan.as_ref().map(|plan| {
        serde_json::json!({
            "axis": plan.axis.name(),
            "explanation": plan.explanation,
            "cleanedQuery": plan.cleaned_query,
            "isHardFilter": plan.is_hard_filter,
            "anchorWindow": plan.anchor_window.map(|(s, e)| [s.to_rfc3339(), e.to_rfc3339()]),
            "nodesVisited": diag.temporal_nodes_visited,
            "filteredDocs": diag.temporal_filtered_docs,
        })
    });
    serde_json::json!({
        "status": response.status.name(),
        "context": {
            "scope": response.context.scope.to_string(),
            "servedRevision": response.context.served_revision.to_hex(),
            "currentRevision": response.context.current_revision.to_hex(),
            "eligibilityGeneration": response.context.eligibility_generation,
            "temporal": response.context.temporal.name(),
            "at": response.context.at.to_rfc3339(),
            "fusionPolicy": response.context.fusion_policy,
            "indexVersions": response.context.index_versions,
        },
        "lexicalVersion": lexical_version_name(diag.lexical_version),
        "languageHint": options.language_hint,
        "queryBudget": {
            "strategy": diag.query_budget.strategy,
            "truncated": diag.query_budget.truncated,
            "originalBytes": diag.query_budget.original_bytes,
            "selectedBytes": diag.query_budget.selected_bytes,
            "budgetBytes": diag.query_budget.budget_bytes,
            "hardLimitBytes": diag.query_budget.hard_limit_bytes,
            "segmentsConsidered": diag.query_budget.segments_considered,
            "segmentsSelected": diag.query_budget.segments_selected,
            "termsRetained": diag.query_budget.terms_retained,
            "termsDropped": diag.query_budget.terms_dropped,
        },
        "temporalPlan": temporal_plan,
        "candidates": candidates,
        "exhaustive": response.exhaustive,
        "absenceEstablished": response.absence_established,
        "truncated": response.truncated,
        "reason": response.reason,
    })
}

fn parse_options(
    object: &serde_json::Map<String, serde_json::Value>,
    budget_encoding: BudgetEncoding,
) -> Result<mneme_recall::RecallOptions, mneme_api::ApiError> {
    let mut options = mneme_recall::RecallOptions::default();
    if let Some(raw) = object.get("lexical_version") {
        let text = raw
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("lexical_version must be a string"))?;
        options.lexical_version =
            parse_lexical_version(text).map_err(mneme_api::ApiError::invalid)?;
    }
    if let Some(raw) = object.get("language_hint") {
        let text = raw
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("language_hint must be a string"))?;
        options.language_hint =
            Some(validate_language_hint(text).map_err(mneme_api::ApiError::invalid)?);
    }
    if let Some(raw) = object.get("temporal_constraint") {
        options.temporal_constraint = Some(parse_temporal_constraint(raw)?);
    }
    if let Some(raw) = object.get("relative_temporal_policy") {
        let text = raw.as_str().ok_or_else(|| {
            mneme_api::ApiError::invalid("relative_temporal_policy must be a string")
        })?;
        options.relative_temporal_policy =
            parse_relative_temporal_policy(text).map_err(mneme_api::ApiError::invalid)?;
    }
    if object.contains_key("query_budget_bytes") {
        let bytes = optional_budget(
            object,
            "query_budget_bytes",
            mneme_recall::DEFAULT_QUERY_BUDGET_BYTES,
            budget_encoding,
        )?;
        if bytes == 0 || bytes > mneme_recall::HARD_MAX_QUERY_BYTES {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!(
                    "query_budget_bytes must be between 1 and {}",
                    mneme_recall::HARD_MAX_QUERY_BYTES
                ),
            ));
        }
        options.query_budget_bytes = Some(bytes);
    }
    Ok(options)
}

fn parse_timestamp_value(
    field: &str,
    value: &serde_json::Value,
) -> Result<mneme_core::Timestamp, mneme_api::ApiError> {
    let text = value.as_str().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{field} must be an RFC 3339 timestamp string"))
    })?;
    mneme_core::Timestamp::parse(text)
        .map_err(|msg| mneme_api::ApiError::invalid(format!("invalid {field} timestamp: {msg}")))
}

fn parse_timestamp_pair(
    field: &str,
    value: &serde_json::Value,
) -> Result<(mneme_core::Timestamp, mneme_core::Timestamp), mneme_api::ApiError> {
    let items = value.as_array().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!(
            "{field} must be a 2-element array [from, until] of RFC 3339 timestamps"
        ))
    })?;
    if items.len() != 2 {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} must contain exactly two RFC 3339 timestamps [from, until]"
        )));
    }
    let start = parse_timestamp_value(field, &items[0])?;
    let end = parse_timestamp_value(field, &items[1])?;
    if start > end {
        return Err(mneme_api::ApiError::invalid(format!(
            "{field} start timestamp must not exceed end timestamp"
        )));
    }
    Ok((start, end))
}

fn resolve_scope(
    object: &serde_json::Map<String, serde_json::Value>,
    binding: crate::branches::mcp::ScopeBinding<'_>,
) -> Result<mneme_core::ScopeId, mneme_api::ApiError> {
    if let Some(raw) = object.get("scope") {
        let text = raw
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("scope must be a string"))?;
        let (class, local) = text
            .split_once(':')
            .ok_or_else(|| mneme_api::ApiError::invalid("scope must be class:local"))?;
        let class = mneme_core::ScopeClass::parse(class)
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown scope class {class}")))?;
        return mneme_core::ScopeId::new(class, local).map_err(mneme_api::ApiError::invalid);
    }
    match binding {
        crate::branches::mcp::ScopeBinding::ExplicitRequired => {
            Err(mneme_api::ApiError::invalid("scope is required"))
        }
        crate::branches::mcp::ScopeBinding::Bound(scopes) => {
            let mut iter = scopes.iter();
            match (iter.next(), iter.next()) {
                (Some(only), None) => Ok(only.clone()),
                _ => Err(mneme_api::ApiError::invalid(
                    "mneme_recall needs a scope when the session binds several",
                )),
            }
        }
    }
}

fn required_text<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    field: &str,
) -> Result<&'a str, mneme_api::ApiError> {
    object
        .get(field)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a string")))
}

fn optional_bool(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    default: bool,
) -> Result<bool, mneme_api::ApiError> {
    match object.get(field) {
        None => Ok(default),
        Some(value) => value
            .as_bool()
            .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a boolean"))),
    }
}

fn bounded_budget(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    default: u64,
    max: u64,
    encoding: BudgetEncoding,
) -> Result<u64, mneme_api::ApiError> {
    let parsed = optional_budget(object, field, default, encoding)?;
    if parsed > max {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} cannot exceed {max}"),
        ));
    }
    Ok(parsed)
}

fn optional_budget(
    object: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    default: u64,
    encoding: BudgetEncoding,
) -> Result<u64, mneme_api::ApiError> {
    let Some(value) = object.get(field) else {
        return Ok(default);
    };
    match encoding {
        BudgetEncoding::DecimalString => {
            let text = value.as_str().ok_or_else(|| {
                mneme_api::ApiError::invalid(format!(
                    "{field} must be a canonical non-negative decimal string"
                ))
            })?;
            if !is_canonical_decimal(text) {
                return Err(mneme_api::ApiError::invalid(format!(
                    "{field} must be canonical non-negative decimal text without sign or leading zero"
                )));
            }
            text.parse::<u64>().map_err(|_| {
                mneme_api::ApiError::invalid(format!("{field} exceeds supported integer range"))
            })
        }
        BudgetEncoding::JsonInteger => value.as_u64().ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{field} must be a non-negative integer"))
        }),
    }
}

fn is_canonical_decimal(text: &str) -> bool {
    if text == "0" {
        return true;
    }
    let Some(first) = text.as_bytes().first() else {
        return false;
    };
    matches!(first, b'1'..=b'9') && text.as_bytes().iter().all(u8::is_ascii_digit)
}

fn parse_temporal_mode(
    value: Option<&serde_json::Value>,
) -> Result<mneme_recall::TemporalMode, mneme_api::ApiError> {
    let Some(raw) = value else {
        return Ok(mneme_recall::TemporalMode::Current);
    };
    match raw.as_str() {
        Some("current") => Ok(mneme_recall::TemporalMode::Current),
        Some("historical") => Ok(mneme_recall::TemporalMode::Historical),
        Some("inspection") => Ok(mneme_recall::TemporalMode::Inspection),
        _ => Err(mneme_api::ApiError::invalid(
            "temporal must be one of current, historical, or inspection",
        )),
    }
}

fn parse_modes(
    value: Option<&serde_json::Value>,
) -> Result<std::collections::BTreeSet<mneme_recall::Mode>, mneme_api::ApiError> {
    let Some(raw) = value else {
        return Ok(std::collections::BTreeSet::from([
            mneme_recall::Mode::Lexical,
        ]));
    };
    let items = raw.as_array().ok_or_else(|| {
        mneme_api::ApiError::invalid("modes must be an array of recall mode names")
    })?;
    if items.is_empty() {
        return Err(mneme_api::ApiError::invalid(
            "modes must include at least one recall mode",
        ));
    }
    let mut modes = std::collections::BTreeSet::new();
    for item in items {
        let mode = match item.as_str() {
            Some("lexical") => mneme_recall::Mode::Lexical,
            Some("vector") => mneme_recall::Mode::Vector,
            Some("semantic") => mneme_recall::Mode::Semantic,
            _ => {
                return Err(mneme_api::ApiError::invalid(
                    "typed recall supports only lexical, vector, and semantic modes",
                ));
            }
        };
        modes.insert(mode);
    }
    Ok(modes)
}

const fn execution_status(status: mneme_recall::Execution) -> &'static str {
    match status {
        mneme_recall::Execution::Complete => "ok",
        mneme_recall::Execution::Partial => "partial",
        mneme_recall::Execution::Timeout => "timeout",
        mneme_recall::Execution::Cancelled => "cancelled",
        mneme_recall::Execution::Failed => "failed",
    }
}

fn sym(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

fn none_value() -> mneme_core::Value {
    mneme_core::Value::symbol("none")
}

fn planned_envelope(
    request_id: &str,
    status: &str,
    planned: &mneme_recall::PlannedResponse,
    options: &mneme_recall::RecallOptions,
) -> mneme_core::Value {
    let response = &planned.response;
    let context = mneme_core::Value::symbol_dictionary([
        (sym("scope"), response.context.scope.to_value()),
        (sym("revision"), response.context.served_revision.to_value()),
        (
            sym("eligibility-generation"),
            mneme_core::Value::integer(response.context.eligibility_generation),
        ),
    ]);
    mneme_core::Value::symbol_dictionary([
        (
            sym("format"),
            mneme_core::Value::string(mneme_api::RESULT_FORMAT),
        ),
        (
            sym("version"),
            mneme_core::Value::integer(mneme_api::RESULT_VERSION),
        ),
        (sym("request-id"), mneme_core::Value::string(request_id)),
        (sym("operation"), mneme_core::Value::symbol("recall")),
        (sym("status"), mneme_core::Value::symbol(status)),
        (sym("context"), context),
        (sym("data"), planned_data_value(planned, options)),
    ])
}

fn planned_data_value(
    planned: &mneme_recall::PlannedResponse,
    options: &mneme_recall::RecallOptions,
) -> mneme_core::Value {
    let response = &planned.response;
    let diag = &planned.diagnostics;
    let mut fields = vec![
        (sym("context"), recall_context_value(response)),
        (
            sym("budget"),
            budget_value(&response.budget, response.status),
        ),
        (
            sym("execution-status"),
            mneme_core::Value::symbol(response.status.name()),
        ),
        (
            sym("modes"),
            mneme_core::Value::sequence(response.modes.iter().map(mode_value).collect()),
        ),
        (
            sym("candidates"),
            mneme_core::Value::sequence(response.candidates.iter().map(candidate_value).collect()),
        ),
        (
            sym("exhaustive"),
            mneme_core::Value::Boolean(response.exhaustive),
        ),
        (
            sym("absence-established"),
            mneme_core::Value::Boolean(response.absence_established),
        ),
        (
            sym("truncated"),
            mneme_core::Value::Boolean(response.truncated),
        ),
        (sym("omissions"), omissions_value(response)),
        (
            sym("reason"),
            response
                .reason
                .as_ref()
                .map(|r| mneme_core::Value::string(r.clone()))
                .unwrap_or_else(none_value),
        ),
        (sym("boundary"), boundary_value(response)),
        (
            sym("lexical-version"),
            mneme_core::Value::string(lexical_version_name(diag.lexical_version)),
        ),
        (sym("query-budget"), query_budget_value(&diag.query_budget)),
    ];
    if let Some(hint) = &options.language_hint {
        fields.push((
            sym("language-hint"),
            mneme_core::Value::string(hint.clone()),
        ));
    }
    if let Some(plan) = &diag.temporal_plan {
        fields.push((sym("temporal-plan"), temporal_plan_value(plan, diag)));
    }
    mneme_core::Value::symbol_dictionary(fields)
}

fn query_budget_value(meta: &mneme_recall::QueryBudgetMetadata) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (sym("strategy"), mneme_core::Value::string(meta.strategy)),
        (sym("truncated"), mneme_core::Value::Boolean(meta.truncated)),
        (
            sym("original-bytes"),
            mneme_core::Value::integer(meta.original_bytes),
        ),
        (
            sym("selected-bytes"),
            mneme_core::Value::integer(meta.selected_bytes),
        ),
        (
            sym("budget-bytes"),
            mneme_core::Value::integer(meta.budget_bytes),
        ),
        (
            sym("hard-limit-bytes"),
            mneme_core::Value::integer(meta.hard_limit_bytes),
        ),
        (
            sym("segments-considered"),
            mneme_core::Value::integer(meta.segments_considered),
        ),
        (
            sym("segments-selected"),
            mneme_core::Value::integer(meta.segments_selected),
        ),
        (
            sym("terms-retained"),
            mneme_core::Value::integer(meta.terms_retained),
        ),
        (
            sym("terms-dropped"),
            mneme_core::Value::integer(meta.terms_dropped),
        ),
    ])
}

fn temporal_plan_value(
    plan: &mneme_recall::TemporalPlan,
    diag: &mneme_recall::RecallDiagnostics,
) -> mneme_core::Value {
    let mut fields = vec![
        (sym("axis"), mneme_core::Value::symbol(plan.axis.name())),
        (
            sym("explanation"),
            mneme_core::Value::string(plan.explanation.clone()),
        ),
        (
            sym("cleaned-query"),
            mneme_core::Value::string(plan.cleaned_query.clone()),
        ),
        (
            sym("is-hard-filter"),
            mneme_core::Value::Boolean(plan.is_hard_filter),
        ),
        (
            sym("nodes-visited"),
            diag.temporal_nodes_visited
                .map(mneme_core::Value::integer)
                .unwrap_or_else(none_value),
        ),
        (
            sym("filtered-docs"),
            diag.temporal_filtered_docs
                .map(mneme_core::Value::integer)
                .unwrap_or_else(none_value),
        ),
    ];
    if let Some((start, end)) = plan.anchor_window {
        fields.push((
            sym("anchor-window"),
            mneme_core::Value::symbol_dictionary([
                (sym("start"), mneme_core::Value::string(start.to_rfc3339())),
                (sym("end"), mneme_core::Value::string(end.to_rfc3339())),
            ]),
        ));
    }
    mneme_core::Value::symbol_dictionary(fields)
}

fn recall_context_value(response: &mneme_recall::Response) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            sym("schema-version"),
            mneme_core::Value::integer(response.context.schema_version),
        ),
        (sym("scope"), response.context.scope.to_value()),
        (
            sym("requested-revision"),
            response.context.requested_revision.to_value(),
        ),
        (
            sym("served-revision"),
            response.context.served_revision.to_value(),
        ),
        (
            sym("current-revision"),
            response.context.current_revision.to_value(),
        ),
        (
            sym("stale"),
            mneme_core::Value::Boolean(response.context.stale),
        ),
        (
            sym("eligibility-generation"),
            mneme_core::Value::integer(response.context.eligibility_generation),
        ),
        (
            sym("temporal"),
            mneme_core::Value::symbol(response.context.temporal.name()),
        ),
        (
            sym("at"),
            mneme_core::Value::string(response.context.at.to_rfc3339()),
        ),
        (
            sym("fusion-policy"),
            mneme_core::Value::string(response.context.fusion_policy.clone()),
        ),
        (
            sym("index-versions"),
            mneme_core::Value::symbol_dictionary(response.context.index_versions.iter().map(
                |(mode, version)| {
                    (
                        sym(mode.as_str()),
                        mneme_core::Value::string(version.clone()),
                    )
                },
            )),
        ),
    ])
}

fn budget_value(
    budget: &mneme_recall::BudgetUse,
    status: mneme_recall::Execution,
) -> mneme_core::Value {
    let pair = |used: u64, allowed: u64| {
        mneme_core::Value::symbol_dictionary([
            (sym("used"), mneme_core::Value::integer(used)),
            (sym("allowed"), mneme_core::Value::integer(allowed)),
        ])
    };
    mneme_core::Value::symbol_dictionary([
        (sym("items"), pair(budget.items_used, budget.items_allowed)),
        (
            sym("context-bytes"),
            pair(budget.text_bytes_used, budget.text_bytes_allowed),
        ),
        (
            sym("quote-bytes"),
            pair(budget.excerpt_bytes_used, budget.excerpt_bytes_allowed),
        ),
        (
            sym("time-ms"),
            mneme_core::Value::symbol_dictionary([
                (
                    sym("allowed"),
                    mneme_core::Value::integer(budget.elapsed_ms_allowed),
                ),
                (
                    sym("exhausted"),
                    mneme_core::Value::Boolean(status == mneme_recall::Execution::Timeout),
                ),
            ]),
        ),
        (sym("work"), pair(budget.work_used, budget.work_allowed)),
    ])
}

fn mode_value(mode: &mneme_recall::ModeReport) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (sym("mode"), mneme_core::Value::symbol(mode.mode.name())),
        (sym("status"), mneme_core::Value::symbol(mode.status.name())),
        (
            sym("revision"),
            mode.revision
                .map(mneme_core::WorkspaceRevisionId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("index-version"),
            mode.index_version
                .as_ref()
                .map(|v| mneme_core::Value::string(v.clone()))
                .unwrap_or_else(none_value),
        ),
        (
            sym("relation-exhaustive"),
            mode.relation_exhaustive
                .map(mneme_core::Value::Boolean)
                .unwrap_or_else(none_value),
        ),
        (
            sym("reason"),
            mode.reason
                .as_ref()
                .map(|r| mneme_core::Value::string(r.clone()))
                .unwrap_or_else(none_value),
        ),
        (
            sym("coverage"),
            mneme_core::Value::symbol_dictionary([
                (
                    sym("complete"),
                    mneme_core::Value::Boolean(mode.coverage.complete),
                ),
                (
                    sym("documents-indexed"),
                    mneme_core::Value::integer(mode.coverage.documents_indexed),
                ),
                (
                    sym("documents-skipped"),
                    mneme_core::Value::integer(mode.coverage.documents_skipped),
                ),
                (
                    sym("reason"),
                    mode.coverage
                        .reason
                        .as_ref()
                        .map(|r| mneme_core::Value::string(r.clone()))
                        .unwrap_or_else(none_value),
                ),
            ]),
        ),
        (
            sym("candidates"),
            mneme_core::Value::integer(mode.candidates),
        ),
    ])
}

fn candidate_value(candidate: &mneme_recall::Candidate) -> mneme_core::Value {
    let origins = mneme_core::Value::sequence(
        candidate
            .origins
            .iter()
            .map(|mode| mneme_core::Value::symbol(mode.name()))
            .collect(),
    );
    let evidence =
        mneme_core::Value::sequence(candidate.evidence.iter().map(evidence_value).collect());
    let ancestry_roots = ancestry_roots_value(&candidate.ancestry_roots);
    let claim_status = candidate
        .claim_status
        .as_ref()
        .map(claim_status_value)
        .unwrap_or_else(none_value);
    mneme_core::Value::symbol_dictionary([
        (sym("id"), mneme_core::Value::string(candidate.id.clone())),
        (
            sym("content-kind"),
            mneme_core::Value::symbol(candidate.content_kind.name()),
        ),
        (
            sym("text"),
            mneme_core::Value::string(candidate.text.clone()),
        ),
        (
            sym("text-truncated"),
            mneme_core::Value::Boolean(candidate.text_truncated),
        ),
        (sym("quote"), mneme_core::Value::Boolean(candidate.quote)),
        (
            sym("source"),
            candidate
                .source
                .map(mneme_core::RecordId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("source-revision"),
            candidate
                .source_revision
                .map(mneme_core::RevisionId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("span"),
            candidate
                .span
                .map(mneme_core::SourceSpan::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("field-path"),
            mneme_core::Value::string(candidate.field_path.clone()),
        ),
        (
            sym("assertion"),
            candidate
                .assertion
                .map(mneme_core::RecordId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("episode"),
            candidate
                .episode
                .map(mneme_core::RecordId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("entity"),
            candidate
                .entity
                .map(mneme_core::RecordId::to_value)
                .unwrap_or_else(none_value),
        ),
        (sym("claim-status"), claim_status),
        (
            sym("independent-support"),
            mneme_core::Value::Boolean(candidate.independent_support),
        ),
        (
            sym("support-limited"),
            mneme_core::Value::Boolean(candidate.support_limited),
        ),
        (sym("origins"), origins),
        (sym("score"), mneme_core::Value::double(candidate.score)),
        (sym("evidence"), evidence),
        (
            sym("derivations"),
            mneme_core::Value::sequence(
                candidate.derivations.iter().map(derivation_value).collect(),
            ),
        ),
        (sym("ancestry-roots"), ancestry_roots),
        (
            sym("media-locations"),
            mneme_core::Value::sequence(
                candidate
                    .media_locations
                    .iter()
                    .map(media_citation_value)
                    .collect(),
            ),
        ),
    ])
}

fn derivation_value(derivation: &mneme_datalog::Derivation) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            sym("rule-id"),
            mneme_core::Value::string(derivation.rule_id.clone()),
        ),
        (
            sym("rule-version"),
            mneme_core::Value::string(derivation.rule_version.clone()),
        ),
        (sym("revision"), derivation.revision.to_value()),
        (sym("scope"), derivation.scope.to_value()),
        (
            sym("truncated"),
            mneme_core::Value::Boolean(derivation.truncated),
        ),
        (
            sym("epistemic"),
            mneme_core::Value::symbol(derivation.epistemic.name()),
        ),
        (
            sym("premises"),
            mneme_core::Value::sequence(
                derivation
                    .premises
                    .iter()
                    .map(|premise| {
                        mneme_core::Value::symbol_dictionary([
                            (
                                sym("predicate"),
                                mneme_core::Value::string(premise.predicate.clone()),
                            ),
                            (
                                sym("terms"),
                                mneme_core::Value::sequence(premise.terms.clone()),
                            ),
                            (
                                sym("canonical"),
                                premise
                                    .canonical
                                    .map(mneme_core::RecordId::to_value)
                                    .unwrap_or_else(none_value),
                            ),
                            (sym("absent"), mneme_core::Value::Boolean(premise.absent)),
                        ])
                    })
                    .collect(),
            ),
        ),
    ])
}

fn media_citation_value(citation: &mneme_recall::MediaCitation) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (sym("segment"), citation.segment.to_value()),
        (
            sym("segment-revision"),
            citation.segment_revision.to_value(),
        ),
        (sym("text-span"), citation.text_span.to_value()),
        (sym("media-source"), citation.media_source.to_value()),
        (sym("media-digest"), citation.media_digest.to_value()),
        (
            sym("availability"),
            mneme_core::Value::symbol(citation.availability.name()),
        ),
        (sym("location"), citation.location.to_value()),
    ])
}

fn claim_status_value(status: &mneme_recall::ClaimStatus) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            sym("lifecycle"),
            mneme_core::Value::symbol(status.lifecycle.clone()),
        ),
        (
            sym("stance"),
            mneme_core::Value::symbol(status.stance.clone()),
        ),
        (sym("valid-time"), status.valid_time.to_value()),
        (sym("recorded"), status.recorded.to_value()),
        (
            sym("superseded-by"),
            status
                .superseded_by
                .map(mneme_core::RecordId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("decision"),
            status
                .decision
                .map(mneme_core::RecordId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("asserted-by"),
            mneme_core::Value::string(status.asserted_by.clone()),
        ),
    ])
}

fn evidence_value(evidence: &mneme_recall::Evidence) -> mneme_core::Value {
    let relation = match evidence.relation {
        mneme_memory::SupportRelation::Supports => "supports",
        mneme_memory::SupportRelation::Challenges => "challenges",
    };
    mneme_core::Value::symbol_dictionary([
        (sym("evidence"), evidence.evidence.to_value()),
        (sym("source"), evidence.source.to_value()),
        (
            sym("source-revision"),
            evidence
                .source_revision
                .map(mneme_core::RevisionId::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("span"),
            evidence
                .span
                .map(mneme_core::SourceSpan::to_value)
                .unwrap_or_else(none_value),
        ),
        (
            sym("availability"),
            mneme_core::Value::symbol(evidence.availability.name()),
        ),
        (sym("relation"), mneme_core::Value::symbol(relation)),
        (
            sym("withdrawn"),
            mneme_core::Value::Boolean(evidence.withdrawn),
        ),
        (
            sym("eligible"),
            mneme_core::Value::Boolean(evidence.eligible),
        ),
        (
            sym("ancestry-roots"),
            ancestry_roots_value(&evidence.ancestry_roots),
        ),
    ])
}

fn ancestry_roots_value(
    roots: &std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RevisionId)>,
) -> mneme_core::Value {
    mneme_core::Value::sequence(
        roots
            .iter()
            .map(|(source, revision)| {
                mneme_core::Value::symbol_dictionary([
                    (sym("source"), source.to_value()),
                    (sym("revision"), revision.to_value()),
                ])
            })
            .collect(),
    )
}

fn omissions_value(response: &mneme_recall::Response) -> mneme_core::Value {
    mneme_core::Value::sequence(
        response
            .omissions
            .iter()
            .map(|omission| {
                mneme_core::Value::symbol_dictionary([
                    (
                        sym("candidate"),
                        mneme_core::Value::string(omission.candidate.clone()),
                    ),
                    (
                        sym("reason"),
                        mneme_core::Value::string(omission.reason.clone()),
                    ),
                ])
            })
            .collect(),
    )
}

fn boundary_value(response: &mneme_recall::Response) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        (
            sym("kind"),
            mneme_core::Value::string(response.boundary.kind.clone()),
        ),
        (
            sym("instructions-are-data"),
            mneme_core::Value::Boolean(response.boundary.instructions_are_data),
        ),
        (
            sym("may-change-scope"),
            mneme_core::Value::Boolean(response.boundary.may_change_scope),
        ),
        (
            sym("may-execute-code"),
            mneme_core::Value::Boolean(response.boundary.may_execute_code),
        ),
        (
            sym("may-register-rules"),
            mneme_core::Value::Boolean(response.boundary.may_register_rules),
        ),
    ])
}
