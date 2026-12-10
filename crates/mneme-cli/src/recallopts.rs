//! Wave 6/7 recall options (`lexical_version`, `language_hint`, `temporal_constraint`,
//! `relative_temporal_policy`, `query_budget_bytes`, `chunk_overlap_bytes`,
//! `shard_search`) for MCP (`mneme_recall`) and CLI (`mneme memory recall`).
//!
//! Every transport lowers its arguments directly into [`mneme_api::ApiCommand::Recall`]
//! and executes through [`mneme_api::ApiService`], eliminating envelope duplication
//! while keeping full backwards compatibility when options are omitted.

const MAX_LANGUAGE_TAG_BYTES: usize = mneme_api::MAX_LANGUAGE_HINT_BYTES;

/// Maximum serialized byte size of one `mneme_recall` MCP response.
pub const MAX_MCP_RESPONSE_BYTES: u64 = crate::branches::MAX_MCP_RESPONSE_BYTES;
/// Maximum `max_items` budget accepted by `mneme_recall`.
pub const MAX_RECALL_ITEMS: u64 = 128;
/// Maximum `max_context_bytes` budget accepted by `mneme_recall`.
pub const MAX_RECALL_CONTEXT_BYTES: u64 = 131_072;
/// Maximum `max_quote_bytes` budget accepted by `mneme_recall`.
pub const MAX_RECALL_QUOTE_BYTES: u64 = 16_384;
/// Maximum `max_time_ms` budget accepted by `mneme_recall`.
pub const MAX_RECALL_TIME_MS: u64 = 30_000;
/// Maximum UTF-8 byte overlap accepted for hierarchical semantic chunking (`#63`).
pub const MAX_CHUNK_OVERLAP_BYTES: u32 = mneme_api::MAX_CHUNK_OVERLAP_BYTES;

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
    "chunk_overlap_bytes",
    "shard_search",
];

/// Full allowed argument set for `mneme_recall` on `mnemed`.
pub const DAEMON_RECALL_ARGUMENTS: &[&str] = AGENT_RECALL_ARGUMENTS;

/// How byte/count/time budget integers are encoded by the caller transport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum BudgetEncoding {
    /// Canonical decimal string (`mneme agent mcp`).
    DecimalString,
    /// Non-negative JSON integer (`mnemed`).
    JsonInteger,
}

/// Validate that a recall budget field respects the bounded MCP transport caps.
pub fn validate_recall_budget(field: &str, value: u64) -> Result<(), mneme_api::ApiError> {
    let max = match field {
        "max_items" => MAX_RECALL_ITEMS,
        "max_context_bytes" => MAX_RECALL_CONTEXT_BYTES,
        "max_quote_bytes" => MAX_RECALL_QUOTE_BYTES,
        "max_time_ms" => MAX_RECALL_TIME_MS,
        _ => return Ok(()),
    };
    if value > max {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} cannot exceed {max}"),
        ));
    }
    Ok(())
}

/// Validate and lower optional Wave 6/7 fields from a JSON object into
/// `mneme_api` Preserves command payload members.
///
/// When none of the Wave 6/7 fields are present, nothing is pushed so
/// `mneme_api::ApiCommand::from_value` produces `options: None` and preserves
/// byte-identical backwards-compatible responses.
pub fn lower_wave6_7_fields(
    object: &serde_json::Map<String, serde_json::Value>,
    budget_encoding: BudgetEncoding,
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
) -> Result<(), mneme_api::ApiError> {
    if let Some(raw) = object.get("lexical_version") {
        let text = raw
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("lexical_version must be a string"))?;
        let parsed = parse_lexical_version(text).map_err(mneme_api::ApiError::invalid)?;
        payload.push((
            sym("lexical-version"),
            mneme_core::Value::string(lexical_version_name(parsed)),
        ));
    }
    if let Some(raw) = object.get("language_hint") {
        let text = raw
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("language_hint must be a string"))?;
        let validated = validate_language_hint(text).map_err(mneme_api::ApiError::invalid)?;
        payload.push((sym("language-hint"), mneme_core::Value::string(validated)));
    }
    if let Some(raw) = object.get("temporal_constraint") {
        payload.push((sym("temporal-constraint"), lower_temporal_constraint(raw)?));
    }
    if let Some(raw) = object.get("relative_temporal_policy") {
        let text = raw.as_str().ok_or_else(|| {
            mneme_api::ApiError::invalid("relative_temporal_policy must be a string")
        })?;
        let parsed = parse_relative_temporal_policy(text).map_err(mneme_api::ApiError::invalid)?;
        payload.push((
            sym("relative-temporal-policy"),
            mneme_core::Value::string(relative_temporal_policy_name(parsed)),
        ));
    }
    if let Some(raw) = object.get("query_budget_bytes") {
        let bytes = parse_budget_value("query_budget_bytes", raw, budget_encoding)?;
        if bytes == 0 || bytes > mneme_recall::HARD_MAX_QUERY_BYTES {
            return Err(mneme_api::ApiError::new(
                mneme_api::ApiErrorCode::Limit,
                format!(
                    "query_budget_bytes must be between 1 and {}",
                    mneme_recall::HARD_MAX_QUERY_BYTES
                ),
            ));
        }
        let int_bytes = i64::try_from(bytes)
            .map_err(|_| mneme_api::ApiError::invalid("query_budget_bytes is out of range"))?;
        payload.push((
            sym("query-budget-bytes"),
            mneme_core::Value::integer(int_bytes),
        ));
    }
    if let Some(raw) = object.get("chunk_overlap_bytes") {
        let overlap = parse_u32_limit("chunk_overlap_bytes", raw, MAX_CHUNK_OVERLAP_BYTES)?;
        payload.push((
            sym("chunk-overlap-bytes"),
            mneme_core::Value::integer(i64::from(overlap)),
        ));
    }
    if let Some(raw) = object.get("shard_search") {
        payload.push((sym("shard-search"), lower_shard_search(raw)?));
    }
    Ok(())
}

/// JSON Schema properties for the optional Wave 6/7 `mneme_recall` parameters.
pub fn recall_option_schema_properties(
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
        (
            "chunk_overlap_bytes",
            serde_json::json!({
                "type": "integer",
                "minimum": 0,
                "maximum": MAX_CHUNK_OVERLAP_BYTES,
                "description": "Optional UTF-8 byte overlap for hierarchical semantic chunking (0..=4096)."
            }),
        ),
        (
            "shard_search",
            serde_json::json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "quantization": {
                        "type": "string",
                        "enum": ["int8", "binary-prefilter-int8", "float32"],
                        "default": "int8",
                        "description": "Quantization mode for scope-isolated vector shard search."
                    },
                    "rescore_top_m": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": mneme_recall::MAX_SHARD_CHUNKS,
                        "description": "Number of top quantized candidates to rescore at higher precision."
                    },
                    "binary_prefilter_candidates": {
                        "type": "integer",
                        "minimum": 0,
                        "maximum": mneme_recall::MAX_SHARD_CHUNKS,
                        "description": "Candidate shortlist width for binary-prefilter-int8 mode."
                    }
                },
                "description": "Optional scope-isolated vector shard quantization and rescoring parameters (#63)."
            }),
        ),
    ]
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

const fn relative_temporal_policy_name(
    policy: mneme_recall::RelativeTemporalPolicy,
) -> &'static str {
    match policy {
        mneme_recall::RelativeTemporalPolicy::SoftProximity => "soft-proximity",
        mneme_recall::RelativeTemporalPolicy::HardFilter => "hard-filter",
    }
}

/// Parse a vector shard quantization mode (`"int8"` | `"binary-prefilter-int8"` | `"float32"`).
pub fn parse_quantization_mode(text: &str) -> Result<mneme_recall::QuantizationMode, String> {
    match text {
        "int8" => Ok(mneme_recall::QuantizationMode::Int8),
        "binary-prefilter-int8" => Ok(mneme_recall::QuantizationMode::BinaryPrefilterInt8),
        "float32" => Ok(mneme_recall::QuantizationMode::Float32),
        other => Err(format!(
            "unsupported quantization {other:?}; expected \"int8\", \"binary-prefilter-int8\", or \"float32\""
        )),
    }
}

/// Opt-in post-fusion reranker backend selectable via `--reranker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum RerankerChoice {
    /// Disabled (default): preserve RRF ordering without reranking.
    None,
    /// Deterministic fixed-point ScholarCatalyst catalytic-utility reranker (`#85`).
    Catalytic,
}

/// Parse a `--reranker` option (`"none"` | `"catalytic"`).
pub fn parse_reranker_choice(text: &str) -> Result<RerankerChoice, String> {
    match text {
        "none" => Ok(RerankerChoice::None),
        "catalytic" => Ok(RerankerChoice::Catalytic),
        other => Err(format!(
            "unsupported reranker {other:?}; expected \"none\" or \"catalytic\""
        )),
    }
}

/// Canonical CLI name for [`RerankerChoice`].
pub const fn reranker_choice_name(choice: RerankerChoice) -> &'static str {
    match choice {
        RerankerChoice::None => "none",
        RerankerChoice::Catalytic => "catalytic",
    }
}

/// Build an opt-in [`mneme_recall::RerankerBinding`] for `choice`.
pub fn build_reranker_binding(
    choice: RerankerChoice,
    config: mneme_recall::catalytic::CatalyticConfig,
) -> Result<Option<mneme_recall::RerankerBinding>, String> {
    match choice {
        RerankerChoice::None => Ok(None),
        RerankerChoice::Catalytic => {
            let reranker = mneme_recall::catalytic::CatalyticReranker::new(config)
                .map_err(|error| error.to_string())?;
            Ok(Some(
                reranker.into_binding(mneme_recall::RerankerConfig::default()),
            ))
        }
    }
}

/// Validate a `chunk_overlap_bytes` override (`0..=4096`).
pub fn validate_chunk_overlap_bytes(overlap: u32) -> Result<u32, String> {
    if overlap > MAX_CHUNK_OVERLAP_BYTES {
        return Err(format!(
            "chunk_overlap_bytes must be between 0 and {MAX_CHUNK_OVERLAP_BYTES}"
        ));
    }
    Ok(overlap)
}

/// Validate a [`mneme_recall::ShardSearchConfig`] fail-closed.
pub fn validate_shard_search_config(
    config: &mneme_recall::ShardSearchConfig,
) -> Result<(), String> {
    if config.rescore_top_m > mneme_recall::MAX_SHARD_CHUNKS {
        return Err(format!(
            "shard_search.rescore_top_m must be between 0 and {}",
            mneme_recall::MAX_SHARD_CHUNKS
        ));
    }
    if config.binary_prefilter_candidates > mneme_recall::MAX_SHARD_CHUNKS {
        return Err(format!(
            "shard_search.binary_prefilter_candidates must be between 0 and {}",
            mneme_recall::MAX_SHARD_CHUNKS
        ));
    }
    Ok(())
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

/// Project an upstream [`mneme_api::CallResponse`] for `ApiCommand::Recall`
/// into plain camelCase JSON for the `mneme memory recall` CLI.
pub fn api_recall_plain_json(
    response: &mneme_api::CallResponse,
) -> Result<serde_json::Value, String> {
    if let Some(error) = field(&response.value, "error") {
        let code = field(error, "code")
            .and_then(mneme_core::Value::as_symbol)
            .map_or("failed", mneme_core::Symbol::as_str);
        let message = field(error, "message")
            .and_then(mneme_core::Value::as_string)
            .unwrap_or("recall failed");
        return Err(format!("{code}: {message}"));
    }
    let data = field(&response.value, "data")
        .ok_or_else(|| "missing data in recall API response".to_owned())?;
    let ctx = field(data, "context")
        .ok_or_else(|| "missing context in recall API response".to_owned())?;
    let status = req_symbol(data, "execution-status")?;
    let context_json = project_context(ctx)?;
    let candidates = project_candidates(data)?;
    let query_budget = field(data, "query-budget")
        .map(project_query_budget)
        .transpose()?;
    let temporal_plan = field(data, "temporal-plan")
        .map(project_temporal_plan)
        .transpose()?;
    let shard = field(data, "shard").map(project_shard).transpose()?;
    let rerank = field(data, "rerank").map(project_rerank).transpose()?;
    let lexical_version = field(data, "lexical-version")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("bm25f-v3");
    let language_hint = field(data, "language-hint").and_then(mneme_core::Value::as_string);
    let mut output = serde_json::json!({
        "status": status,
        "context": context_json,
        "lexicalVersion": lexical_version,
        "languageHint": language_hint,
        "queryBudget": query_budget,
        "temporalPlan": temporal_plan,
        "candidates": candidates,
        "exhaustive": req_bool(data, "exhaustive")?,
        "absenceEstablished": req_bool(data, "absence-established")?,
        "truncated": req_bool(data, "truncated")?,
        "reason": optional_string(field(data, "reason")),
    });
    if let (Some(map), Some(shard_json)) = (output.as_object_mut(), shard) {
        map.insert("shard".to_owned(), shard_json);
    }
    if let (Some(map), Some(rerank_json)) = (output.as_object_mut(), rerank) {
        map.insert("rerank".to_owned(), rerank_json);
    }
    Ok(output)
}

fn lower_temporal_constraint(
    value: &serde_json::Value,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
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
    if object.is_empty() {
        return Err(mneme_api::ApiError::invalid(
            "temporal_constraint must specify at least one of valid_at, valid_between, or recorded_between",
        ));
    }
    if object.contains_key("valid_at") && object.contains_key("valid_between") {
        return Err(mneme_api::ApiError::invalid(
            "temporal_constraint cannot specify both valid_at and valid_between",
        ));
    }
    let mut fields = Vec::with_capacity(object.len());
    if let Some(raw) = object.get("valid_at") {
        let ts = parse_timestamp_value("valid_at", raw)?;
        fields.push((sym("valid-at"), mneme_core::Value::string(ts.to_rfc3339())));
    }
    if let Some(raw) = object.get("valid_between") {
        let (start, end) = parse_timestamp_pair("valid_between", raw)?;
        fields.push((
            sym("valid-between"),
            mneme_core::Value::sequence(vec![
                mneme_core::Value::string(start.to_rfc3339()),
                mneme_core::Value::string(end.to_rfc3339()),
            ]),
        ));
    }
    if let Some(raw) = object.get("recorded_between") {
        let (start, end) = parse_timestamp_pair("recorded_between", raw)?;
        fields.push((
            sym("recorded-between"),
            mneme_core::Value::sequence(vec![
                mneme_core::Value::string(start.to_rfc3339()),
                mneme_core::Value::string(end.to_rfc3339()),
            ]),
        ));
    }
    Ok(mneme_core::Value::symbol_dictionary(fields))
}

fn lower_shard_search(value: &serde_json::Value) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("shard_search must be a JSON object"))?;
    const ALLOWED: &[&str] = &[
        "quantization",
        "rescore_top_m",
        "binary_prefilter_candidates",
    ];
    for key in object.keys() {
        if !ALLOWED.contains(&key.as_str()) {
            return Err(mneme_api::ApiError::invalid(format!(
                "unsupported shard_search field {key:?}"
            )));
        }
    }
    let mut fields = Vec::with_capacity(object.len());
    if let Some(raw) = object.get("quantization") {
        let text = raw.as_str().ok_or_else(|| {
            mneme_api::ApiError::invalid("shard_search.quantization must be a string")
        })?;
        let mode = parse_quantization_mode(text).map_err(mneme_api::ApiError::invalid)?;
        fields.push((sym("quantization"), mneme_core::Value::symbol(mode.name())));
    }
    if let Some(raw) = object.get("rescore_top_m") {
        let value = parse_u32_limit(
            "shard_search.rescore_top_m",
            raw,
            mneme_recall::MAX_SHARD_CHUNKS,
        )?;
        fields.push((
            sym("rescore-top-m"),
            mneme_core::Value::integer(i64::from(value)),
        ));
    }
    if let Some(raw) = object.get("binary_prefilter_candidates") {
        let value = parse_u32_limit(
            "shard_search.binary_prefilter_candidates",
            raw,
            mneme_recall::MAX_SHARD_CHUNKS,
        )?;
        fields.push((
            sym("binary-prefilter-candidates"),
            mneme_core::Value::integer(i64::from(value)),
        ));
    }
    Ok(mneme_core::Value::symbol_dictionary(fields))
}

fn parse_budget_value(
    field: &str,
    value: &serde_json::Value,
    encoding: BudgetEncoding,
) -> Result<u64, mneme_api::ApiError> {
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

fn parse_u32_limit(
    field: &str,
    value: &serde_json::Value,
    max: u32,
) -> Result<u32, mneme_api::ApiError> {
    let raw = value.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{field} must be a non-negative integer"))
    })?;
    if raw > u64::from(max) {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} must be between 0 and {max}"),
        ));
    }
    u32::try_from(raw).map_err(|_| {
        mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            format!("{field} must be between 0 and {max}"),
        )
    })
}

/// Whether `text` is a canonical non-negative base-10 integer without leading
/// zeros (except `"0"`).
pub fn is_canonical_decimal(text: &str) -> bool {
    if text == "0" {
        return true;
    }
    let Some(first) = text.as_bytes().first() else {
        return false;
    };
    matches!(first, b'1'..=b'9') && text.as_bytes().iter().all(u8::is_ascii_digit)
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

fn project_context(ctx: &mneme_core::Value) -> Result<serde_json::Value, String> {
    let path = mneme_core::Path::root();
    let scope_val = field(ctx, "scope").ok_or_else(|| "missing context.scope".to_owned())?;
    let scope = mneme_core::ScopeId::from_value(scope_val, &path).map_err(|diag| diag.message)?;
    let served_val = field(ctx, "served-revision")
        .ok_or_else(|| "missing context.served-revision".to_owned())?;
    let served = mneme_core::WorkspaceRevisionId::from_value(served_val, &path)
        .map_err(|diag| diag.message)?;
    let current_val = field(ctx, "current-revision")
        .ok_or_else(|| "missing context.current-revision".to_owned())?;
    let current = mneme_core::WorkspaceRevisionId::from_value(current_val, &path)
        .map_err(|diag| diag.message)?;
    let mut index_versions = serde_json::Map::new();
    if let Some(versions) = field(ctx, "index-versions").and_then(mneme_core::Value::as_dictionary)
    {
        for (key, value) in versions {
            if let (Some(k), Some(v)) = (key.as_symbol(), value.as_string()) {
                index_versions.insert(
                    k.as_str().to_owned(),
                    serde_json::Value::String(v.to_owned()),
                );
            }
        }
    }
    Ok(serde_json::json!({
        "scope": scope.to_string(),
        "servedRevision": served.to_hex(),
        "currentRevision": current.to_hex(),
        "eligibilityGeneration": req_i64(ctx, "eligibility-generation")?,
        "temporal": req_symbol(ctx, "temporal")?,
        "at": req_string(ctx, "at")?,
        "fusionPolicy": req_string(ctx, "fusion-policy")?,
        "indexVersions": serde_json::Value::Object(index_versions),
    }))
}

fn project_candidates(data: &mneme_core::Value) -> Result<Vec<serde_json::Value>, String> {
    let items = field(data, "candidates")
        .and_then(mneme_core::Value::as_sequence)
        .ok_or_else(|| "missing candidates in recall API response".to_owned())?;
    let mut out = Vec::with_capacity(items.len());
    for candidate in items {
        let origins: Vec<&str> = field(candidate, "origins")
            .and_then(mneme_core::Value::as_sequence)
            .map(|seq| {
                seq.iter()
                    .filter_map(mneme_core::Value::as_symbol)
                    .map(mneme_core::Symbol::as_str)
                    .collect()
            })
            .unwrap_or_default();
        let score = field(candidate, "score")
            .and_then(mneme_core::Value::as_double)
            .map(mneme_core::Double::value)
            .unwrap_or(0.0);
        out.push(serde_json::json!({
            "id": req_string(candidate, "id")?,
            "contentKind": req_symbol(candidate, "content-kind")?,
            "text": req_string(candidate, "text")?,
            "textTruncated": req_bool(candidate, "text-truncated")?,
            "quote": req_bool(candidate, "quote")?,
            "source": optional_record_hex(field(candidate, "source")),
            "sourceRevision": optional_revision_hex(field(candidate, "source-revision")),
            "assertion": optional_record_hex(field(candidate, "assertion")),
            "episode": optional_record_hex(field(candidate, "episode")),
            "entity": optional_record_hex(field(candidate, "entity")),
            "score": score,
            "origins": origins,
        }));
    }
    Ok(out)
}

fn project_query_budget(budget: &mneme_core::Value) -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "strategy": req_string(budget, "strategy")?,
        "truncated": req_bool(budget, "truncated")?,
        "originalBytes": req_i64(budget, "original-bytes")?,
        "selectedBytes": req_i64(budget, "selected-bytes")?,
        "budgetBytes": req_i64(budget, "budget-bytes")?,
        "hardLimitBytes": req_i64(budget, "hard-limit-bytes")?,
        "segmentsConsidered": req_i64(budget, "segments-considered")?,
        "segmentsSelected": req_i64(budget, "segments-selected")?,
        "termsRetained": req_i64(budget, "terms-retained")?,
        "termsDropped": req_i64(budget, "terms-dropped")?,
    }))
}

fn project_temporal_plan(plan: &mneme_core::Value) -> Result<serde_json::Value, String> {
    let anchor_window = field(plan, "anchor-window").and_then(|window| {
        let start = field(window, "start").and_then(mneme_core::Value::as_string)?;
        let end = field(window, "end").and_then(mneme_core::Value::as_string)?;
        Some(serde_json::json!([start, end]))
    });
    Ok(serde_json::json!({
        "axis": req_symbol(plan, "axis")?,
        "explanation": req_string(plan, "explanation")?,
        "cleanedQuery": req_string(plan, "cleaned-query")?,
        "isHardFilter": req_bool(plan, "is-hard-filter")?,
        "anchorWindow": anchor_window,
        "nodesVisited": optional_i64(field(plan, "nodes-visited")),
        "filteredDocs": optional_i64(field(plan, "filtered-docs")),
    }))
}

fn project_shard(shard: &mneme_core::Value) -> Result<serde_json::Value, String> {
    let hashes: Vec<&str> = field(shard, "shard-hashes")
        .and_then(mneme_core::Value::as_sequence)
        .map(|seq| {
            seq.iter()
                .filter_map(mneme_core::Value::as_string)
                .collect()
        })
        .unwrap_or_default();
    Ok(serde_json::json!({
        "status": req_symbol(shard, "status")?,
        "quantization": req_symbol(shard, "quantization")?,
        "rescoreTopM": req_i64(shard, "rescore-top-m")?,
        "chunkCount": req_i64(shard, "chunk-count")?,
        "scopeShardsTouched": req_i64(shard, "scope-shards-touched")?,
        "shardHashes": hashes,
        "purgeReason": optional_string(field(shard, "purge-reason")),
    }))
}

fn project_rerank(rerank: &mneme_core::Value) -> Result<serde_json::Value, String> {
    let identity = field(rerank, "identity")
        .ok_or_else(|| "missing identity in rerank response".to_owned())?;
    Ok(serde_json::json!({
        "contractVersion": req_string(rerank, "contract-version")?,
        "identity": {
            "adapterId": req_string(identity, "adapter-id")?,
            "modelId": req_string(identity, "model-id")?,
            "modelRevision": req_string(identity, "model-revision")?,
            "artifactDigest": req_string(identity, "artifact-digest")?,
        },
        "identityDigest": req_string(rerank, "identity-digest")?,
        "status": req_symbol(rerank, "status")?,
        "candidatesSubmitted": req_i64(rerank, "candidates-submitted")?,
        "candidatesReranked": req_i64(rerank, "candidates-reranked")?,
        "candidatesFilteredMinScore": req_i64(rerank, "candidates-filtered-min-score")?,
        "queryTruncated": req_bool(rerank, "query-truncated")?,
        "reason": optional_string(field(rerank, "reason")),
    }))
}

fn sym(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

fn field<'a>(value: &'a mneme_core::Value, name: &str) -> Option<&'a mneme_core::Value> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
}

fn req_string<'a>(value: &'a mneme_core::Value, name: &str) -> Result<&'a str, String> {
    field(value, name)
        .and_then(mneme_core::Value::as_string)
        .ok_or_else(|| format!("missing string field {name:?} in recall response"))
}

fn req_symbol<'a>(value: &'a mneme_core::Value, name: &str) -> Result<&'a str, String> {
    field(value, name)
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str)
        .ok_or_else(|| format!("missing symbol field {name:?} in recall response"))
}

fn req_bool(value: &mneme_core::Value, name: &str) -> Result<bool, String> {
    match field(value, name) {
        Some(mneme_core::Value::Boolean(flag)) => Ok(*flag),
        _ => Err(format!("missing boolean field {name:?} in recall response")),
    }
}

fn req_i64(value: &mneme_core::Value, name: &str) -> Result<i64, String> {
    field(value, name)
        .and_then(mneme_core::Value::as_integer)
        .and_then(mneme_core::SignedInteger::to_i64)
        .ok_or_else(|| format!("missing integer field {name:?} in recall response"))
}

fn optional_i64(value: Option<&mneme_core::Value>) -> Option<i64> {
    value
        .and_then(mneme_core::Value::as_integer)
        .and_then(mneme_core::SignedInteger::to_i64)
}

fn optional_string(value: Option<&mneme_core::Value>) -> Option<&str> {
    value.and_then(mneme_core::Value::as_string)
}

fn optional_record_hex(value: Option<&mneme_core::Value>) -> Option<String> {
    let raw = value?;
    if raw.as_symbol().is_some_and(|s| s.as_str() == "none") {
        return None;
    }
    mneme_core::RecordId::from_value(raw, &mneme_core::Path::root())
        .ok()
        .map(mneme_core::RecordId::to_hex)
}

fn optional_revision_hex(value: Option<&mneme_core::Value>) -> Option<String> {
    let raw = value?;
    if raw.as_symbol().is_some_and(|s| s.as_str() == "none") {
        return None;
    }
    mneme_core::RevisionId::from_value(raw, &mneme_core::Path::root())
        .ok()
        .map(mneme_core::RevisionId::to_hex)
}
