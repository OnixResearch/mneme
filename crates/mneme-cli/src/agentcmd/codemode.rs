//! Default-ON Code Mode progressive-discovery surface for local stdio MCP (`#87`).
//!
//! By default (and whenever `--code-mode` or `MNEME_MCP_CODE_MODE=1` is set),
//! `tools/list` advertises only two compact tools — `mneme_search_tools` and
//! `mneme_execute_tool` — instead of the full catalog of individual tool
//! schemas. Clients discover matching tool schemas on demand and dispatch
//! validated JSON arguments strictly to Mneme's existing registered MCP
//! handlers. Legacy clients can opt out with `--full-catalog` or
//! `MNEME_MCP_CODE_MODE=0` (`false`/`no`/`off`). There is no host shell
//! execution, no arbitrary script evaluation, and no bypass of per-call
//! `LocalSession` scope/capability authorization.

pub(super) const SEARCH_TOOL_NAME: &str = "mneme_search_tools";
pub(super) const EXECUTE_TOOL_NAME: &str = "mneme_execute_tool";
pub(super) const ENV_VAR: &str = "MNEME_MCP_CODE_MODE";

const CONTRACT_VERSION: u64 = 1;
const DEFAULT_SEARCH_LIMIT: usize = 8;
const MAX_SEARCH_LIMIT: usize = 16;
const MAX_QUERY_BYTES: usize = 512;
const MAX_TOOL_NAME_BYTES: usize = 128;
const MAX_TOOL_NAMES_FILTER: usize = 16;
const MAX_SEARCH_RESPONSE_BYTES: usize = 131_072;
const SEARCH_ENVELOPE_OVERHEAD_BYTES: usize = 512;
const SCORE_EXACT_NAME: u32 = 100;
const SCORE_NAME_SUBSTRING: u32 = 40;
const SCORE_CATEGORY_MATCH: u32 = 25;
const SCORE_PROPERTY_MATCH: u32 = 15;
const SCORE_SUMMARY_MATCH: u32 = 12;
const SCORE_DESCRIPTION_MATCH: u32 = 5;
#[cfg(test)]
const TOKEN_BYTES_DIVISOR: usize = 4;
#[cfg(test)]
const PERCENT_TENTHS_SCALE: u64 = 1_000;
#[cfg(test)]
const PERCENT_TENTHS_DIVISOR: u64 = 10;

/// Progressive-discovery mode for `mneme agent mcp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum DiscoveryMode {
    /// Explicit compatibility opt-out (`--full-catalog` or `MNEME_MCP_CODE_MODE=0`): advertise all registered tools in `tools/list`.
    FullCatalog,
    /// Default progressive-discovery mode (`--code-mode` / default ON): advertise only `mneme_search_tools` and `mneme_execute_tool`.
    CodeMode,
}

/// High-level functional category for progressive tool discovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ToolCategory {
    Core,
    Memory,
    Context,
    Reasoning,
    Epistemic,
    Workspace,
    Branches,
    Playbooks,
    Watches,
    ScopePolicy,
    Direction,
    Media,
}

impl ToolCategory {
    const ALL: [Self; 12] = [
        Self::Core,
        Self::Memory,
        Self::Context,
        Self::Reasoning,
        Self::Epistemic,
        Self::Workspace,
        Self::Branches,
        Self::Playbooks,
        Self::Watches,
        Self::ScopePolicy,
        Self::Direction,
        Self::Media,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Memory => "memory",
            Self::Context => "context",
            Self::Reasoning => "reasoning",
            Self::Epistemic => "epistemic",
            Self::Workspace => "workspace",
            Self::Branches => "branches",
            Self::Playbooks => "playbooks",
            Self::Watches => "watches",
            Self::ScopePolicy => "scope_policy",
            Self::Direction => "direction",
            Self::Media => "media",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "core" => Some(Self::Core),
            "memory" => Some(Self::Memory),
            "context" => Some(Self::Context),
            "reasoning" => Some(Self::Reasoning),
            "epistemic" => Some(Self::Epistemic),
            "workspace" => Some(Self::Workspace),
            "branches" => Some(Self::Branches),
            "playbooks" => Some(Self::Playbooks),
            "watches" => Some(Self::Watches),
            "scope_policy" => Some(Self::ScopePolicy),
            "direction" => Some(Self::Direction),
            "media" => Some(Self::Media),
            _ => None,
        }
    }
}

/// Side-effect classification exposed by `mneme_search_tools`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ToolMode {
    ReadOnly,
    Proposal,
    Mutation,
}

impl ToolMode {
    const fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::Proposal => "proposal",
            Self::Mutation => "mutation",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "read_only" => Some(Self::ReadOnly),
            "proposal" => Some(Self::Proposal),
            "mutation" => Some(Self::Mutation),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct ToolMeta {
    category: ToolCategory,
    mode: ToolMode,
    summary: &'static str,
}

/// Resolve the active MCP discovery mode from CLI flags and `MNEME_MCP_CODE_MODE`.
///
/// Default is `DiscoveryMode::CodeMode` (`<= 4 KiB` upfront `tools/list`).
/// Explicit CLI flags (`--full-catalog` / `--code-mode`) override the
/// environment variable, while `MNEME_MCP_CODE_MODE=0|false|no|off` opts out to
/// `DiscoveryMode::FullCatalog`. An invalid environment variable value always
/// fails closed at startup instead of silently falling back.
pub(super) fn resolve_mode(
    cli_override: Option<DiscoveryMode>,
    env_value: Option<std::ffi::OsString>,
) -> Result<DiscoveryMode, crate::CliError> {
    let env_mode = match env_value {
        None => None,
        Some(raw) => {
            let text = raw.to_str().ok_or_else(|| {
                crate::CliError::Message(format!("{ENV_VAR} must be valid UTF-8"))
            })?;
            parse_env_mode(text)?
        }
    };
    Ok(cli_override
        .or(env_mode)
        .unwrap_or(DiscoveryMode::CodeMode))
}

fn parse_env_mode(raw: &str) -> Result<Option<DiscoveryMode>, crate::CliError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => Ok(None),
        "0" | "false" | "no" | "off" => Ok(Some(DiscoveryMode::FullCatalog)),
        "1" | "true" | "yes" | "on" => Ok(Some(DiscoveryMode::CodeMode)),
        other => Err(crate::CliError::Message(format!(
            "invalid {ENV_VAR} value {other:?}; expected 1/0, true/false, yes/no, or on/off"
        ))),
    }
}

/// The compact 2-tool `tools/list` schema advertised in Code Mode.
pub(super) fn tools() -> Vec<serde_json::Value> {
    vec![search_tool_schema(), execute_tool_schema()]
}

fn search_tool_schema() -> serde_json::Value {
    let categories: Vec<&str> = ToolCategory::ALL.iter().map(|c| c.as_str()).collect();
    serde_json::json!({
        "name": SEARCH_TOOL_NAME,
        "description": "Search Mneme's registered MCP tool catalog by keyword, category, side-effect mode, or exact name. Returns bounded structured schemas and minimal valid examples on demand without accessing workspace records.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "query": {
                    "type": "string",
                    "maxLength": MAX_QUERY_BYTES,
                    "description": "Case-insensitive keywords matched against tool name, category, summary, description, and argument names."
                },
                "category": {
                    "type": "string",
                    "enum": categories,
                    "description": "Optional tool category filter."
                },
                "mode": {
                    "type": "string",
                    "enum": ["read_only", "proposal", "mutation"],
                    "description": "Optional side-effect filter."
                },
                "tool_names": {
                    "type": "array",
                    "items": { "type": "string", "minLength": 1, "maxLength": MAX_TOOL_NAME_BYTES },
                    "maxItems": MAX_TOOL_NAMES_FILTER,
                    "description": "Optional exact tool names to fetch directly."
                },
                "include_schema": {
                    "type": "boolean",
                    "default": true,
                    "description": "Include full inputSchema for each match."
                },
                "include_example": {
                    "type": "boolean",
                    "default": true,
                    "description": "Include minimal valid example_arguments for each match."
                },
                "limit": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": MAX_SEARCH_LIMIT,
                    "default": DEFAULT_SEARCH_LIMIT,
                    "description": "Maximum tools returned (1..=16)."
                }
            },
            "additionalProperties": false
        }
    })
}

fn execute_tool_schema() -> serde_json::Value {
    serde_json::json!({
        "name": EXECUTE_TOOL_NAME,
        "description": "Execute one registered Mneme MCP tool by exact name with schema-validated JSON arguments. Routes strictly to Mneme's existing read-only and explicit-proposal/mutation handlers with full LocalSession scope enforcement; no shell execution or arbitrary code evaluation.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "tool": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_TOOL_NAME_BYTES,
                    "description": "Exact registered Mneme MCP tool name discovered via mneme_search_tools."
                },
                "arguments": {
                    "type": "object",
                    "description": "JSON argument object matching the target tool's inputSchema (optional when no arguments are required)."
                }
            },
            "required": ["tool"],
            "additionalProperties": false
        }
    })
}

/// Dispatch one Code Mode `tools/call`.
pub(super) fn call(
    server: &super::Server<'_>,
    repl_registry: &mut super::repl::Registry,
    tool: super::ToolCall<'_>,
    params: &serde_json::Map<String, serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    match tool.name {
        SEARCH_TOOL_NAME => search_tools(server, tool.raw, params.get("arguments")),
        EXECUTE_TOOL_NAME => execute_tool(server, repl_registry, tool),
        _ => Err((
            super::INVALID_PARAMS,
            "unknown tool in code mode; use mneme_search_tools and mneme_execute_tool",
        )),
    }
}

struct SearchQuery {
    tokens: Vec<String>,
    category: Option<ToolCategory>,
    mode: Option<ToolMode>,
    tool_names: Vec<String>,
    include_schema: bool,
    include_example: bool,
    limit: usize,
}

fn search_tools(
    server: &super::Server<'_>,
    raw: &str,
    present_arguments: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let args_value = match parse_search_arguments_value(raw, present_arguments) {
        Ok(value) => value,
        Err(error) => return super::structured_tool_error(error, server.diagnostics),
    };
    let query = match parse_search_query(&args_value) {
        Ok(query) => query,
        Err(error) => return super::structured_tool_error(error, server.diagnostics),
    };
    let catalog = super::tools();
    let payload = build_search_response(&catalog, &query);
    let text = serde_json::to_string(&payload)
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode tool search result"))?;
    Ok(super::tool_result(&text, false))
}

fn parse_search_arguments_value(
    raw: &str,
    present_arguments: Option<&serde_json::Value>,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    if present_arguments.is_none() {
        return Ok(serde_json::Value::Object(serde_json::Map::new()));
    }
    let Some(text) = super::typed::raw_arguments(raw) else {
        return Err(mneme_api::ApiError::invalid(
            "mneme_search_tools arguments must be one unambiguous JSON object",
        ));
    };
    let super::typed::UniqueJson(value) = serde_json::from_str(text).map_err(|_| {
        mneme_api::ApiError::invalid(
            "mneme_search_tools arguments must be valid JSON without duplicate members",
        )
    })?;
    if value.is_object() {
        Ok(value)
    } else {
        Err(mneme_api::ApiError::invalid(
            "mneme_search_tools arguments must be a JSON object",
        ))
    }
}

fn parse_search_query(value: &serde_json::Value) -> Result<SearchQuery, mneme_api::ApiError> {
    let Some(map) = value.as_object() else {
        return Err(mneme_api::ApiError::invalid(
            "mneme_search_tools arguments must be a JSON object",
        ));
    };
    const ALLOWED: &[&str] = &[
        "query",
        "category",
        "mode",
        "tool_names",
        "include_schema",
        "include_example",
        "limit",
    ];
    for key in map.keys() {
        if ALLOWED.contains(&key.as_str()) {
            continue;
        }
        return Err(mneme_api::ApiError::invalid(format!(
            "unknown mneme_search_tools argument {key:?}"
        )));
    }
    let tokens = parse_query_tokens(map.get("query"))?;
    let category = parse_category_filter(map.get("category"))?;
    let mode = parse_mode_filter(map.get("mode"))?;
    let tool_names = parse_tool_names_filter(map.get("tool_names"))?;
    let include_schema = parse_default_true_flag(map.get("include_schema"), "include_schema")?;
    let include_example = parse_default_true_flag(map.get("include_example"), "include_example")?;
    let limit = parse_search_limit(map.get("limit"))?;
    Ok(SearchQuery {
        tokens,
        category,
        mode,
        tool_names,
        include_schema,
        include_example,
        limit,
    })
}

fn parse_query_tokens(
    value: Option<&serde_json::Value>,
) -> Result<Vec<String>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(text) = value.as_str() else {
        return Err(mneme_api::ApiError::invalid("query must be a string"));
    };
    if text.len() > MAX_QUERY_BYTES {
        return Err(mneme_api::ApiError::invalid(format!(
            "query exceeds maximum length of {MAX_QUERY_BYTES} bytes"
        )));
    }
    let tokens = text
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    Ok(tokens)
}

fn parse_category_filter(
    value: Option<&serde_json::Value>,
) -> Result<Option<ToolCategory>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(mneme_api::ApiError::invalid("category must be a string"));
    };
    ToolCategory::parse(text)
        .map(Some)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown tool category {text:?}")))
}

fn parse_mode_filter(
    value: Option<&serde_json::Value>,
) -> Result<Option<ToolMode>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(mneme_api::ApiError::invalid("mode must be a string"));
    };
    ToolMode::parse(text)
        .map(Some)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("unknown tool mode {text:?}")))
}

fn parse_tool_names_filter(
    value: Option<&serde_json::Value>,
) -> Result<Vec<String>, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(mneme_api::ApiError::invalid(
            "tool_names must be an array of strings",
        ));
    };
    if items.len() > MAX_TOOL_NAMES_FILTER {
        return Err(mneme_api::ApiError::invalid(format!(
            "tool_names exceeds maximum of {MAX_TOOL_NAMES_FILTER} entries"
        )));
    }
    let mut names = Vec::with_capacity(items.len());
    for item in items {
        let Some(name) = item.as_str() else {
            return Err(mneme_api::ApiError::invalid(
                "each tool_names entry must be a string",
            ));
        };
        if name.is_empty() || name.len() > MAX_TOOL_NAME_BYTES {
            return Err(mneme_api::ApiError::invalid(
                "each tool_names entry must be 1..=128 bytes",
            ));
        }
        names.push(name.to_owned());
    }
    Ok(names)
}

fn parse_default_true_flag(
    value: Option<&serde_json::Value>,
    field: &str,
) -> Result<bool, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(true);
    };
    value
        .as_bool()
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{field} must be a boolean")))
}

fn parse_search_limit(value: Option<&serde_json::Value>) -> Result<usize, mneme_api::ApiError> {
    let Some(value) = value else {
        return Ok(DEFAULT_SEARCH_LIMIT);
    };
    let Some(raw) = value.as_u64() else {
        return Err(mneme_api::ApiError::invalid(format!(
            "limit must be an integer in 1..={MAX_SEARCH_LIMIT}"
        )));
    };
    let max_u64 = u64::try_from(MAX_SEARCH_LIMIT)
        .map_err(|_| mneme_api::ApiError::invalid("internal search limit configuration error"))?;
    if raw == 0 || raw > max_u64 {
        return Err(mneme_api::ApiError::invalid(format!(
            "limit must be an integer in 1..={MAX_SEARCH_LIMIT}"
        )));
    }
    usize::try_from(raw).map_err(|_| mneme_api::ApiError::invalid("limit exceeds supported range"))
}

struct RankedMatch<'a> {
    score: u32,
    catalog_index: usize,
    name: &'a str,
    description: &'a str,
    input_schema: &'a serde_json::Value,
    meta: ToolMeta,
}

fn build_search_response(catalog: &[serde_json::Value], query: &SearchQuery) -> serde_json::Value {
    let mut matches = Vec::new();
    for (catalog_index, schema) in catalog.iter().enumerate() {
        let Some(name) = schema.get("name").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let description = schema
            .get("description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let input_schema = schema
            .get("inputSchema")
            .unwrap_or(&serde_json::Value::Null);
        let meta = classify_tool(name, description);
        if let Some(category) = query.category
            && meta.category != category
        {
            continue;
        }
        if let Some(mode) = query.mode
            && meta.mode != mode
        {
            continue;
        }
        if let Some(score) = match_score(name, description, input_schema, meta, query) {
            matches.push(RankedMatch {
                score,
                catalog_index,
                name,
                description,
                input_schema,
                meta,
            });
        }
    }
    matches.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then_with(|| left.catalog_index.cmp(&right.catalog_index))
    });
    let matched_count = matches.len();
    let mut rendered_tools = Vec::new();
    let mut estimated_bytes = SEARCH_ENVELOPE_OVERHEAD_BYTES;
    let mut truncated = false;
    for entry in matches {
        if rendered_tools.len() >= query.limit {
            truncated = true;
            break;
        }
        let item = render_search_entry(&entry, query);
        let item_bytes = serde_json::to_string(&item).map_or(usize::MAX, |text| text.len());
        let has_existing = !rendered_tools.is_empty();
        if estimated_bytes.saturating_add(item_bytes) > MAX_SEARCH_RESPONSE_BYTES && has_existing {
            truncated = true;
            break;
        }
        estimated_bytes = estimated_bytes.saturating_add(item_bytes);
        rendered_tools.push(item);
    }
    let categories: Vec<&str> = ToolCategory::ALL.iter().map(|c| c.as_str()).collect();
    serde_json::json!({
        "format": "mneme.mcp-tool-search",
        "version": CONTRACT_VERSION,
        "total_catalog_tools": catalog.len(),
        "matched": matched_count,
        "returned": rendered_tools.len(),
        "truncated": truncated,
        "available_categories": categories,
        "tools": rendered_tools
    })
}

fn match_score(
    name: &str,
    description: &str,
    input_schema: &serde_json::Value,
    meta: ToolMeta,
    query: &SearchQuery,
) -> Option<u32> {
    if !query.tool_names.is_empty() {
        let matched_name = query.tool_names.iter().any(|wanted| wanted == name);
        if matched_name {
            // Keep evaluating keyword filters when both tool_names and query are supplied.
        } else {
            return None;
        }
    }
    if query.tokens.is_empty() {
        return Some(1);
    }
    let name_lower = name.to_ascii_lowercase();
    let category_lower = meta.category.as_str();
    let summary_lower = meta.summary.to_ascii_lowercase();
    let desc_lower = description.to_ascii_lowercase();
    let prop_names: Vec<String> = input_schema
        .get("properties")
        .and_then(serde_json::Value::as_object)
        .map(|props| props.keys().map(|key| key.to_ascii_lowercase()).collect())
        .unwrap_or_default();
    let mut total_score = 0u32;
    for token in &query.tokens {
        let mut token_score = 0u32;
        if name_lower == *token {
            token_score = token_score.saturating_add(SCORE_EXACT_NAME);
        } else if name_lower.contains(token.as_str()) {
            token_score = token_score.saturating_add(SCORE_NAME_SUBSTRING);
        }
        if category_lower == token.as_str() || category_lower.contains(token.as_str()) {
            token_score = token_score.saturating_add(SCORE_CATEGORY_MATCH);
        }
        if prop_names.iter().any(|prop| prop.contains(token.as_str())) {
            token_score = token_score.saturating_add(SCORE_PROPERTY_MATCH);
        }
        if summary_lower.contains(token.as_str()) {
            token_score = token_score.saturating_add(SCORE_SUMMARY_MATCH);
        }
        if desc_lower.contains(token.as_str()) {
            token_score = token_score.saturating_add(SCORE_DESCRIPTION_MATCH);
        }
        if token_score == 0 {
            return None;
        }
        total_score = total_score.saturating_add(token_score);
    }
    Some(total_score)
}

fn render_search_entry(entry: &RankedMatch<'_>, query: &SearchQuery) -> serde_json::Value {
    let required: Vec<String> = entry
        .input_schema
        .get("required")
        .and_then(serde_json::Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut object = serde_json::Map::new();
    object.insert("name".to_owned(), serde_json::json!(entry.name));
    object.insert(
        "category".to_owned(),
        serde_json::json!(entry.meta.category.as_str()),
    );
    object.insert(
        "mode".to_owned(),
        serde_json::json!(entry.meta.mode.as_str()),
    );
    object.insert("summary".to_owned(), serde_json::json!(entry.meta.summary));
    object.insert(
        "description".to_owned(),
        serde_json::json!(entry.description),
    );
    object.insert("required_arguments".to_owned(), serde_json::json!(required));
    if query.include_example {
        object.insert(
            "example_arguments".to_owned(),
            example_arguments_for(entry.name, entry.input_schema),
        );
    }
    if query.include_schema {
        object.insert("inputSchema".to_owned(), entry.input_schema.clone());
    }
    serde_json::Value::Object(object)
}

fn execute_tool(
    server: &super::Server<'_>,
    repl_registry: &mut super::repl::Registry,
    tool: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let Some(outer_raw) = super::typed::raw_arguments(tool.raw) else {
        return Err((
            super::INVALID_PARAMS,
            "mneme_execute_tool arguments must be one unambiguous JSON object",
        ));
    };
    let parsed_outer = parse_execute_outer(outer_raw)?;
    if parsed_outer.tool_name == SEARCH_TOOL_NAME || parsed_outer.tool_name == EXECUTE_TOOL_NAME {
        return Err((
            super::INVALID_PARAMS,
            "meta tools cannot be invoked via mneme_execute_tool",
        ));
    }
    let catalog = super::tools();
    let Some(target_schema) = catalog.iter().find(|entry| {
        entry.get("name").and_then(serde_json::Value::as_str)
            == Some(parsed_outer.tool_name.as_str())
    }) else {
        return Err((super::INVALID_PARAMS, "unknown or forbidden target tool"));
    };
    let inner_value = match serde_json::from_str::<super::typed::UniqueJson>(parsed_outer.inner_raw)
    {
        Ok(super::typed::UniqueJson(value)) => value,
        Err(_) => {
            return super::structured_tool_error(
                mneme_api::ApiError::invalid(
                    "tool arguments must be valid JSON without duplicate members",
                ),
                server.diagnostics,
            );
        }
    };
    let Some(inner_map) = inner_value.as_object() else {
        return Err((
            super::INVALID_PARAMS,
            "execute arguments must be a JSON object",
        ));
    };
    let input_schema = target_schema
        .get("inputSchema")
        .unwrap_or(&serde_json::Value::Null);
    if let Err(detail) = validate_arguments_against_schema(input_schema, inner_map) {
        return super::structured_tool_error(
            mneme_api::ApiError::invalid(detail),
            server.diagnostics,
        );
    }
    let id_json = serde_json::to_string(tool.id)
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode request id"))?;
    let name_json = serde_json::to_string(&parsed_outer.tool_name)
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode tool name"))?;
    let synthetic_raw = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{id_json},\"method\":\"tools/call\",\"params\":{{\"name\":{name_json},\"arguments\":{}}}}}",
        parsed_outer.inner_raw
    );
    let mut inner_params = serde_json::Map::new();
    inner_params.insert(
        "name".to_owned(),
        serde_json::Value::String(parsed_outer.tool_name.clone()),
    );
    inner_params.insert("arguments".to_owned(), inner_value);
    let inner_tool = super::ToolCall {
        raw: &synthetic_raw,
        name: &parsed_outer.tool_name,
        id: tool.id,
    };
    server.call_registered_tool(repl_registry, inner_tool, &inner_params)
}

struct ParsedExecuteOuter<'a> {
    tool_name: String,
    inner_raw: &'a str,
}

fn parse_execute_outer(outer_raw: &str) -> Result<ParsedExecuteOuter<'_>, (i64, &'static str)> {
    let outer_value: serde_json::Value = serde_json::from_str(outer_raw).map_err(|_| {
        (
            super::INVALID_PARAMS,
            "mneme_execute_tool arguments must be valid JSON",
        )
    })?;
    let Some(outer_map) = outer_value.as_object() else {
        return Err((
            super::INVALID_PARAMS,
            "mneme_execute_tool arguments must be a JSON object",
        ));
    };
    for key in outer_map.keys() {
        if key != "tool" && key != "arguments" {
            return Err((
                super::INVALID_PARAMS,
                "unknown execute argument; only 'tool' and 'arguments' are allowed",
            ));
        }
    }
    let Some(tool_range) = super::member_value_range(outer_raw.as_bytes(), 0, "tool") else {
        return Err((
            super::INVALID_PARAMS,
            "missing or duplicate 'tool' argument",
        ));
    };
    let tool_slice = outer_raw
        .get(tool_range)
        .ok_or((super::INVALID_PARAMS, "malformed 'tool' argument"))?;
    let tool_name: String = serde_json::from_str(tool_slice)
        .map_err(|_| (super::INVALID_PARAMS, "'tool' must be a string"))?;
    if tool_name.is_empty() || tool_name.len() > MAX_TOOL_NAME_BYTES {
        return Err((
            super::INVALID_PARAMS,
            "'tool' must be a non-empty string of at most 128 bytes",
        ));
    }
    let inner_raw = if outer_map.contains_key("arguments") {
        let Some(args_range) = super::member_value_range(outer_raw.as_bytes(), 0, "arguments")
        else {
            return Err((
                super::INVALID_PARAMS,
                "duplicate or malformed 'arguments' member",
            ));
        };
        outer_raw
            .get(args_range)
            .ok_or((super::INVALID_PARAMS, "malformed 'arguments' member"))?
    } else {
        "{}"
    };
    Ok(ParsedExecuteOuter {
        tool_name,
        inner_raw,
    })
}

/// Strictly validate top-level arguments against a registered tool's JSON Schema.
///
/// Downstream tool handlers remain the final authority for deep tagged-JSON,
/// hex-ID, scope-authorization, and budget-ceiling enforcement.
fn validate_arguments_against_schema(
    schema: &serde_json::Value,
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    let Some(schema_obj) = schema.as_object() else {
        return Err("target tool schema is unavailable".to_owned());
    };
    let properties = schema_obj
        .get("properties")
        .and_then(serde_json::Value::as_object);
    let forbid_additional = schema_obj
        .get("additionalProperties")
        .and_then(serde_json::Value::as_bool)
        == Some(false)
        || properties.is_some_and(serde_json::Map::is_empty);
    if forbid_additional {
        for key in arguments.keys() {
            let is_known = properties.is_some_and(|props| props.contains_key(key));
            if is_known {
                continue;
            }
            return Err(format!("unknown argument {key:?} for target tool"));
        }
    }
    if let Some(required) = schema_obj
        .get("required")
        .and_then(serde_json::Value::as_array)
    {
        for field in required {
            if let Some(name) = field.as_str()
                && !arguments.contains_key(name)
            {
                return Err(format!("missing required argument {name:?}"));
            }
        }
    }
    if let Some(props) = properties {
        for (key, value) in arguments {
            if let Some(prop_schema) = props.get(key) {
                validate_property_value(key, prop_schema, value)?;
            }
        }
    }
    Ok(())
}

fn validate_property_value(
    key: &str,
    prop_schema: &serde_json::Value,
    value: &serde_json::Value,
) -> Result<(), String> {
    let Some(schema_obj) = prop_schema.as_object() else {
        return Ok(());
    };
    if let Some(expected_type) = schema_obj.get("type")
        && !json_matches_type(value, expected_type)
    {
        return Err(format!(
            "argument {key:?} does not match expected JSON type {expected_type}"
        ));
    }
    if let Some(expected_const) = schema_obj.get("const")
        && value != expected_const
    {
        return Err(format!("argument {key:?} must equal {expected_const}"));
    }
    if let Some(allowed_values) = schema_obj.get("enum").and_then(serde_json::Value::as_array)
        && !allowed_values.iter().any(|candidate| candidate == value)
    {
        return Err(format!(
            "argument {key:?} must be one of the schema-declared enum values"
        ));
    }
    if let Some(text) = value.as_str() {
        if let Some(min_len) = schema_obj
            .get("minLength")
            .and_then(serde_json::Value::as_u64)
            && u64::try_from(text.len()).is_ok_and(|len| len < min_len)
        {
            return Err(format!(
                "argument {key:?} length must be at least {min_len}"
            ));
        }
        if let Some(max_len) = schema_obj
            .get("maxLength")
            .and_then(serde_json::Value::as_u64)
            && u64::try_from(text.len()).is_ok_and(|len| len > max_len)
        {
            return Err(format!("argument {key:?} length must be at most {max_len}"));
        }
    }
    if let Some(number) = value.as_i64() {
        if let Some(minimum) = schema_obj
            .get("minimum")
            .and_then(serde_json::Value::as_i64)
            && number < minimum
        {
            return Err(format!("argument {key:?} must be >= {minimum}"));
        }
        if let Some(maximum) = schema_obj
            .get("maximum")
            .and_then(serde_json::Value::as_i64)
            && number > maximum
        {
            return Err(format!("argument {key:?} must be <= {maximum}"));
        }
    }
    Ok(())
}

fn json_matches_type(value: &serde_json::Value, expected: &serde_json::Value) -> bool {
    match expected {
        serde_json::Value::String(kind) => json_matches_single_type(value, kind),
        serde_json::Value::Array(kinds) => kinds.iter().any(|entry| {
            entry
                .as_str()
                .is_some_and(|kind| json_matches_single_type(value, kind))
        }),
        _ => true,
    }
}

fn json_matches_single_type(value: &serde_json::Value, kind: &str) -> bool {
    match kind {
        "string" => value.is_string(),
        "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "null" => value.is_null(),
        _ => true,
    }
}

fn classify_tool(name: &str, description: &str) -> ToolMeta {
    if let Some(meta) = known_tool_meta(name) {
        return meta;
    }
    let category = if name.starts_with("mneme_branch_") {
        ToolCategory::Branches
    } else if name.starts_with("mneme_playbook_") {
        ToolCategory::Playbooks
    } else if name.starts_with("mneme_watch_") {
        ToolCategory::Watches
    } else if name.contains("scope") || name.contains("promote") {
        ToolCategory::ScopePolicy
    } else if name.contains("lineage")
        || name.contains("calibration")
        || name.contains("regime")
        || name.contains("bounds")
        || name.contains("experiments")
        || name.contains("causal")
        || name.contains("disagreement")
        || name.contains("warrant")
    {
        ToolCategory::Epistemic
    } else if name.contains("datalog") || name.contains("prolog") || name.contains("blast") {
        ToolCategory::Reasoning
    } else if name.contains("context") {
        ToolCategory::Context
    } else if name.contains("direction") {
        ToolCategory::Direction
    } else if name.contains("image") {
        ToolCategory::Media
    } else if name.contains("workspace") || name.contains("entity") || name.contains("document") {
        ToolCategory::Workspace
    } else {
        ToolCategory::Memory
    };
    let lower = description.to_ascii_lowercase();
    let mode = if lower.contains("read-only") || lower.contains("zero-write") {
        ToolMode::ReadOnly
    } else if lower.contains("propos") {
        ToolMode::Proposal
    } else {
        ToolMode::Mutation
    };
    ToolMeta {
        category,
        mode,
        summary: "Registered Mneme MCP tool.",
    }
}

fn known_tool_meta(name: &str) -> Option<ToolMeta> {
    let meta = match name {
        "mneme_capabilities" => ToolMeta {
            category: ToolCategory::Core,
            mode: ToolMode::ReadOnly,
            summary: "List API versions, supported operations, and configured recall modes.",
        },
        "mneme_command" => ToolMeta {
            category: ToolCategory::Core,
            mode: ToolMode::Mutation,
            summary: "Execute one versioned tagged-JSON mneme.agent-command envelope.",
        },
        "mneme_image" => ToolMeta {
            category: ToolCategory::Media,
            mode: ToolMode::ReadOnly,
            summary: "Read an exact authorized retained PNG/JPEG image without OCR or captions.",
        },
        "mneme_recall" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::ReadOnly,
            summary: "Bounded read-only lexical, vector, or semantic recall over an authorized scope.",
        },
        "mneme_explain" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::ReadOnly,
            summary: "Bounded read-only evidence and minimal-support explanation for an assertion.",
        },
        "mneme_resume" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::ReadOnly,
            summary: "Read-only checkpoint inspection without executing or promoting stored plans.",
        },
        "mneme_proposal_inspect" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::ReadOnly,
            summary: "Read-only lifecycle inspection of a proposed or recorded assertion.",
        },
        "mneme_record" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::Proposal,
            summary: "Record validated Preserves records and source blobs as explicit proposals.",
        },
        "mneme_accept" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::Mutation,
            summary: "Explicitly accept a proposed assertion with decision, policy, and rationale.",
        },
        "mneme_revise" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::Mutation,
            summary: "Explicitly supersede, correct, dispute, or retract an assertion.",
        },
        "mneme_forget" => ToolMeta {
            category: ToolCategory::Memory,
            mode: ToolMode::Mutation,
            summary: "Explicit retention-backed forgetting by record or digest selector.",
        },
        "mneme_compile_context" => ToolMeta {
            category: ToolCategory::Context,
            mode: ToolMode::ReadOnly,
            summary: "Compile a bounded, deterministic context bundle over an authorized scope.",
        },
        "mneme_blast_radius" => ToolMeta {
            category: ToolCategory::Reasoning,
            mode: ToolMode::ReadOnly,
            summary: "Counterfactual retraction blast-radius analysis over a pinned single-scope view.",
        },
        "mneme_query_datalog" => ToolMeta {
            category: ToolCategory::Reasoning,
            mode: ToolMode::ReadOnly,
            summary: "Bounded single-shot Datalog evaluation over a pinned authorized scope.",
        },
        "mneme_reason_prolog" => ToolMeta {
            category: ToolCategory::Reasoning,
            mode: ToolMode::ReadOnly,
            summary: "Bounded sandboxed Prolog query over a single-scope input image.",
        },
        "mneme_direction_context" => ToolMeta {
            category: ToolCategory::Direction,
            mode: ToolMode::ReadOnly,
            summary: "Bounded read-only project direction context manifest.",
        },
        "mneme_datalog_repl" => ToolMeta {
            category: ToolCategory::Reasoning,
            mode: ToolMode::ReadOnly,
            summary: "Session-scoped exploratory Dynamic Datalog & Egglog REPL without committed writes.",
        },
        "mneme_workspace_query" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::ReadOnly,
            summary: "Bounded Global-Workspace epistemic query over active beliefs.",
        },
        "mneme_propose_consolidation" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::Proposal,
            summary: "Submit a fast-loop discovery strictly as a provisional consolidation proposal.",
        },
        "mneme_review_consolidation" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::Mutation,
            summary: "Validate (read-only), explicitly promote, or reject a consolidation proposal.",
        },
        "mneme_entity_find" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::ReadOnly,
            summary: "Query indexed SQLite entity metadata with keyset pagination.",
        },
        "mneme_document_list" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::ReadOnly,
            summary: "List indexed SQLite document metadata with keyset pagination.",
        },
        "mneme_check_dsl" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::ReadOnly,
            summary: "Zero-write consistency check for .mneme or AsciiDoc [mneme] DSL blocks.",
        },
        "mneme_bitemporal_diff" => ToolMeta {
            category: ToolCategory::Workspace,
            mode: ToolMode::ReadOnly,
            summary: "Read-only bitemporal diff and Active/Dead/Absent slot classification.",
        },
        "mneme_branch_create" => ToolMeta {
            category: ToolCategory::Branches,
            mode: ToolMode::Mutation,
            summary: "Create a copy-on-write hypothetical memory branch from a base revision.",
        },
        "mneme_branch_list" => ToolMeta {
            category: ToolCategory::Branches,
            mode: ToolMode::ReadOnly,
            summary: "List copy-on-write memory branches in an authorized scope.",
        },
        "mneme_branch_diff" => ToolMeta {
            category: ToolCategory::Branches,
            mode: ToolMode::ReadOnly,
            summary: "Diff a copy-on-write memory branch against its base or target revision.",
        },
        "mneme_branch_merge" => ToolMeta {
            category: ToolCategory::Branches,
            mode: ToolMode::Mutation,
            summary: "Merge a copy-on-write memory branch with explicit conflict resolution.",
        },
        "mneme_branch_abort" => ToolMeta {
            category: ToolCategory::Branches,
            mode: ToolMode::Mutation,
            summary: "Abort and close a copy-on-write memory branch.",
        },
        "mneme_playbook_create" => ToolMeta {
            category: ToolCategory::Playbooks,
            mode: ToolMode::Proposal,
            summary: "Create a versioned procedural playbook record with verification provenance.",
        },
        "mneme_playbook_list" => ToolMeta {
            category: ToolCategory::Playbooks,
            mode: ToolMode::ReadOnly,
            summary: "List procedural playbooks in an authorized scope.",
        },
        "mneme_playbook_inspect" => ToolMeta {
            category: ToolCategory::Playbooks,
            mode: ToolMode::ReadOnly,
            summary: "Inspect a procedural playbook's steps, status, and verification history.",
        },
        "mneme_playbook_reverify" => ToolMeta {
            category: ToolCategory::Playbooks,
            mode: ToolMode::Mutation,
            summary: "Record a reverification outcome for an existing procedural playbook.",
        },
        "mneme_watch_poll" => ToolMeta {
            category: ToolCategory::Watches,
            mode: ToolMode::ReadOnly,
            summary: "Poll incremental Datalog watch updates for an authorized scope.",
        },
        "mneme_scope_tier" => ToolMeta {
            category: ToolCategory::ScopePolicy,
            mode: ToolMode::ReadOnly,
            summary: "Inspect scope tier classification and promotion policy rules.",
        },
        "mneme_promote_claim" => ToolMeta {
            category: ToolCategory::ScopePolicy,
            mode: ToolMode::Mutation,
            summary: "Explicitly promote a verified assertion across scope tiers with rationale.",
        },
        "mneme_lineage" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Collapse Read-Set lineage DAGs and compute exact effective sample size (N_eff).",
        },
        "mneme_calibration" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Compute producer proper-scoring calibration (Brier/log-loss) and Subjective Logic trust discounting.",
        },
        "mneme_regime_status" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Evaluate typed validity envelopes and incremental O(Delta) regime-drift transitions.",
        },
        "mneme_check_bounds" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Synthesize quantitative MetricBound contradiction and stale-regime attacks.",
        },
        "mneme_plan_experiments" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Score Epistemic Debt (HardCore/ProtectiveBelt/Leaf) and rank crucial experiments by exact rational VOI.",
        },
        "mneme_causal_audit" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Run Pearl Rung 2-3 backdoor/d-separation causal identifiability audit.",
        },
        "mneme_decompose_disagreement" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Decompose disagreement across views into informational, axiomatic, or regime-divergent causes.",
        },
        "mneme_audit_warrant" => ToolMeta {
            category: ToolCategory::Epistemic,
            mode: ToolMode::ReadOnly,
            summary: "Audit Conservation of Epistemic Warrant against grounding premises and live regime drift.",
        },
        _ => return None,
    };
    Some(meta)
}

fn example_arguments_for(name: &str, input_schema: &serde_json::Value) -> serde_json::Value {
    if name == "mneme_command" {
        return serde_json::json!({
            "document": {
                "format": "mneme.preserves-tagged-json",
                "version": 1,
                "value": {
                    "t": "dictionary",
                    "entries": [
                        { "t": "entry", "key": { "t": "symbol", "v": "format" }, "value": { "t": "string", "v": "mneme.agent-command" } },
                        { "t": "entry", "key": { "t": "symbol", "v": "version" }, "value": { "t": "int", "v": "1" } },
                        { "t": "entry", "key": { "t": "symbol", "v": "request-id" }, "value": { "t": "string", "v": "req-1" } },
                        { "t": "entry", "key": { "t": "symbol", "v": "operation" }, "value": { "t": "symbol", "v": "capabilities" } },
                        { "t": "entry", "key": { "t": "symbol", "v": "payload" }, "value": { "t": "dictionary", "entries": [] } }
                    ]
                }
            }
        });
    }
    let Some(schema_obj) = input_schema.as_object() else {
        return serde_json::json!({});
    };
    let properties = schema_obj
        .get("properties")
        .and_then(serde_json::Value::as_object);
    let required = schema_obj
        .get("required")
        .and_then(serde_json::Value::as_array);
    let mut example = serde_json::Map::new();
    if let Some(required_fields) = required {
        for field in required_fields {
            let Some(field_name) = field.as_str() else {
                continue;
            };
            let prop_schema = properties.and_then(|props| props.get(field_name));
            example.insert(
                field_name.to_owned(),
                synthesize_example_value(field_name, prop_schema),
            );
        }
    }
    serde_json::Value::Object(example)
}

fn synthesize_example_value(
    field_name: &str,
    prop_schema: Option<&serde_json::Value>,
) -> serde_json::Value {
    if let Some(schema) = prop_schema.and_then(serde_json::Value::as_object) {
        if let Some(constant) = schema.get("const") {
            return constant.clone();
        }
        if let Some(first) = schema
            .get("enum")
            .and_then(serde_json::Value::as_array)
            .and_then(|items| items.first())
        {
            return first.clone();
        }
        if let Some(default_val) = schema.get("default") {
            return default_val.clone();
        }
        let kind = schema
            .get("type")
            .and_then(|value| match value {
                serde_json::Value::String(text) => Some(text.as_str()),
                serde_json::Value::Array(items) => {
                    items.first().and_then(serde_json::Value::as_str)
                }
                _ => None,
            })
            .unwrap_or("string");
        return match kind {
            "integer" => {
                let min_val = schema
                    .get("minimum")
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or(1);
                serde_json::json!(min_val)
            }
            "number" => serde_json::json!(1.0),
            "boolean" => serde_json::json!(false),
            "array" => serde_json::json!([]),
            "object" => serde_json::json!({}),
            "string" => synthesize_example_string(field_name, schema),
            _ => serde_json::json!("example"),
        };
    }
    serde_json::json!("example")
}

fn synthesize_example_string(
    field_name: &str,
    schema: &serde_json::Map<String, serde_json::Value>,
) -> serde_json::Value {
    if schema.get("format").and_then(serde_json::Value::as_str) == Some("date-time") {
        return serde_json::json!("2026-01-01T00:00:00Z");
    }
    if schema.get("pattern").and_then(serde_json::Value::as_str) == Some("^[0-9a-f]{32}$") {
        return serde_json::json!("00000000000000000000000000000000");
    }
    match field_name {
        "scope" | "scope_b" | "source_scope" | "target_scope" => {
            serde_json::json!("project:example")
        }
        "request_id" => serde_json::json!("req-1"),
        "idempotency_key" => serde_json::json!("idem-1"),
        "target" => serde_json::json!(
            "mneme-image:00000000000000000000000000000000/00000000000000000000000000000000"
        ),
        "at" => serde_json::json!("2026-01-01T00:00:00Z"),
        _ => serde_json::json!(format!("example-{field_name}")),
    }
}

/// Measured JSON schema footprint comparing full catalog vs Code Mode `tools/list`.
#[cfg(test)]
#[derive(Debug)]
struct FootprintReport {
    full_tool_count: usize,
    codemode_tool_count: usize,
    full_compact_bytes: usize,
    codemode_compact_bytes: usize,
    full_pretty_bytes: usize,
    codemode_pretty_bytes: usize,
    full_estimated_tokens: usize,
    codemode_estimated_tokens: usize,
    bytes_saved: usize,
    reduction_percent_tenths: u64,
    per_category: std::collections::BTreeMap<&'static str, (usize, usize)>,
}

#[cfg(test)]
fn measure_footprint() -> FootprintReport {
    let full_tools = super::tools();
    let codemode_tools = tools();
    let full_result = serde_json::json!({ "tools": full_tools });
    let codemode_result = serde_json::json!({ "tools": codemode_tools });
    let full_compact = serde_json::to_string(&full_result).unwrap_or_default();
    let codemode_compact = serde_json::to_string(&codemode_result).unwrap_or_default();
    let full_pretty = serde_json::to_string_pretty(&full_result).unwrap_or_default();
    let codemode_pretty = serde_json::to_string_pretty(&codemode_result).unwrap_or_default();
    let full_compact_bytes = full_compact.len();
    let codemode_compact_bytes = codemode_compact.len();
    let bytes_saved = full_compact_bytes.saturating_sub(codemode_compact_bytes);
    let reduction_percent_tenths = match (
        u64::try_from(bytes_saved),
        u64::try_from(full_compact_bytes),
    ) {
        (Ok(saved_u64), Ok(full_u64)) if full_u64 > 0 => saved_u64
            .saturating_mul(PERCENT_TENTHS_SCALE)
            .checked_div(full_u64)
            .unwrap_or(0),
        _ => 0,
    };
    let mut per_category: std::collections::BTreeMap<&'static str, (usize, usize)> =
        std::collections::BTreeMap::new();
    for tool in &full_tools {
        let name = tool
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let description = tool
            .get("description")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let category = classify_tool(name, description).category.as_str();
        let bytes = serde_json::to_string(tool).map_or(0, |text| text.len());
        let entry = per_category.entry(category).or_insert((0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.saturating_add(bytes);
    }
    FootprintReport {
        full_tool_count: full_tools.len(),
        codemode_tool_count: codemode_tools.len(),
        full_compact_bytes,
        codemode_compact_bytes,
        full_pretty_bytes: full_pretty.len(),
        codemode_pretty_bytes: codemode_pretty.len(),
        full_estimated_tokens: full_compact_bytes.div_ceil(TOKEN_BYTES_DIVISOR),
        codemode_estimated_tokens: codemode_compact_bytes.div_ceil(TOKEN_BYTES_DIVISOR),
        bytes_saved,
        reduction_percent_tenths,
        per_category,
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn footprint_reduction_exceeds_ninety_percent() {
        let report = measure_footprint();
        eprintln!(
            "FOOTPRINT full_tools={} codemode_tools={} full_compact={}B (~{} tok) codemode_compact={}B (~{} tok) full_pretty={}B codemode_pretty={}B saved={}B ({}.{}%)",
            report.full_tool_count,
            report.codemode_tool_count,
            report.full_compact_bytes,
            report.full_estimated_tokens,
            report.codemode_compact_bytes,
            report.codemode_estimated_tokens,
            report.full_pretty_bytes,
            report.codemode_pretty_bytes,
            report.bytes_saved,
            report.reduction_percent_tenths / PERCENT_TENTHS_DIVISOR,
            report.reduction_percent_tenths % PERCENT_TENTHS_DIVISOR,
        );
        for (category, (count, bytes)) in &report.per_category {
            eprintln!("  category={category} count={count} compact_bytes={bytes}");
        }
        assert!(report.full_tool_count >= 24);
        assert_eq!(report.codemode_tool_count, 2);
        assert!(report.codemode_compact_bytes <= 4_096);
        assert!(report.codemode_compact_bytes < report.full_compact_bytes);
        assert!(report.reduction_percent_tenths >= 900);
    }

    #[test]
    fn every_registered_tool_has_curated_metadata_and_valid_example() {
        let catalog = super::super::tools();
        for tool in &catalog {
            let name = tool["name"].as_str().expect("tool name");
            assert!(
                known_tool_meta(name).is_some(),
                "tool {name} missing curated metadata in codemode::known_tool_meta"
            );
            let example = example_arguments_for(name, &tool["inputSchema"]);
            let example_map = example.as_object().expect("example object");
            assert!(
                validate_arguments_against_schema(&tool["inputSchema"], example_map).is_ok(),
                "generated example for {name} failed schema validation: {example}"
            );
        }
    }

    #[test]
    fn resolve_mode_defaults_on_and_rejects_invalid_env() {
        assert_eq!(
            resolve_mode(None, None).expect("default"),
            DiscoveryMode::CodeMode
        );
        assert_eq!(
            resolve_mode(None, Some("".into())).expect("empty env"),
            DiscoveryMode::CodeMode
        );
        assert_eq!(
            resolve_mode(None, Some("0".into())).expect("zero"),
            DiscoveryMode::FullCatalog
        );
        assert_eq!(
            resolve_mode(None, Some("false".into())).expect("false"),
            DiscoveryMode::FullCatalog
        );
        assert_eq!(
            resolve_mode(None, Some("no".into())).expect("no"),
            DiscoveryMode::FullCatalog
        );
        assert_eq!(
            resolve_mode(None, Some("OFF".into())).expect("off"),
            DiscoveryMode::FullCatalog
        );
        assert_eq!(
            resolve_mode(None, Some("1".into())).expect("one"),
            DiscoveryMode::CodeMode
        );
        assert_eq!(
            resolve_mode(None, Some("TRUE".into())).expect("true"),
            DiscoveryMode::CodeMode
        );
        assert_eq!(
            resolve_mode(Some(DiscoveryMode::FullCatalog), None).expect("cli full catalog"),
            DiscoveryMode::FullCatalog
        );
        assert_eq!(
            resolve_mode(Some(DiscoveryMode::FullCatalog), Some("1".into()))
                .expect("cli full catalog overrides env"),
            DiscoveryMode::FullCatalog
        );
        assert_eq!(
            resolve_mode(Some(DiscoveryMode::CodeMode), Some("0".into()))
                .expect("cli code mode overrides env"),
            DiscoveryMode::CodeMode
        );
        assert!(resolve_mode(None, Some("maybe".into())).is_err());
        assert!(resolve_mode(Some(DiscoveryMode::FullCatalog), Some("maybe".into())).is_err());
    }

    #[test]
    fn search_ranks_matches_and_respects_filters_and_limit() {
        let catalog = super::super::tools();
        let query = parse_search_query(&serde_json::json!({
            "query": "branch merge",
            "category": "branches",
            "mode": "mutation",
            "limit": 4
        }))
        .expect("parse query");
        let response = build_search_response(&catalog, &query);
        assert_eq!(response["format"], "mneme.mcp-tool-search");
        assert_eq!(response["returned"], 1);
        assert_eq!(response["tools"][0]["name"], "mneme_branch_merge");
        assert!(response["tools"][0]["inputSchema"].is_object());
        assert!(response["tools"][0]["example_arguments"].is_object());
    }

    #[test]
    fn search_rejects_unknown_fields_and_out_of_range_limit() {
        assert!(parse_search_query(&serde_json::json!({ "shell": "ls" })).is_err());
        assert!(parse_search_query(&serde_json::json!({ "limit": 0 })).is_err());
        assert!(parse_search_query(&serde_json::json!({ "limit": 99 })).is_err());
        assert!(parse_search_query(&serde_json::json!({ "category": "shell" })).is_err());
        assert!(parse_search_query(&serde_json::json!({ "mode": "exec" })).is_err());
    }

    #[test]
    fn parse_execute_outer_rejects_extra_and_duplicate_keys() {
        let ok = parse_execute_outer(r#"{"tool":"mneme_capabilities"}"#).expect("valid");
        assert_eq!(ok.tool_name, "mneme_capabilities");
        assert_eq!(ok.inner_raw, "{}");

        assert!(parse_execute_outer(r#"{"tool":"mneme_capabilities","code":"rm -rf"}"#).is_err());
        assert!(parse_execute_outer(r#"{"tool":"a","tool":"b"}"#).is_err());
        assert!(parse_execute_outer(r#"{"tool":"a","arguments":{},"arguments":{}}"#).is_err());
        assert!(parse_execute_outer(r#"{"arguments":{}}"#).is_err());
    }
}
