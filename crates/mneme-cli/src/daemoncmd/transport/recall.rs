//! The typed `mneme_recall` MCP tool, lowered to one API command document.
//!
//! The lowering only renames ergonomic JSON members to the command schema;
//! `mneme_api::ApiCommand::from_value` still validates every member, and the
//! daemon still authorizes the resulting command's scope against the
//! connection's binding.

/// The typed contract version this tool implements.
const CONTRACT_VERSION: u64 = 1;

const BOOLEANS: [(&str, &str); 5] = [
    ("allow_stale", "allow-stale"),
    ("allow_fallback", "allow-fallback"),
    ("allow_partial", "allow-partial"),
    ("include_disputed", "include-disputed"),
    ("include_hypothetical", "include-hypothetical"),
];

const BUDGETS: [(&str, &str); 4] = [
    ("max_items", "max-items"),
    ("max_context_bytes", "max-context-bytes"),
    ("max_quote_bytes", "max-quote-bytes"),
    ("max_time_ms", "max-time-ms"),
];

type Payload = Vec<(mneme_core::Symbol, mneme_core::Value)>;
type Arguments = serde_json::Map<String, serde_json::Value>;

/// Lower `mneme_recall` arguments; an absent scope means the one bound scope.
pub(super) fn lower(
    arguments: Option<&serde_json::Value>,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let object = arguments
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| mneme_api::ApiError::invalid("mneme_recall arguments must be an object"))?;
    if let Some(name) = object
        .keys()
        .find(|name| !mneme_cli::recallopts::DAEMON_RECALL_ARGUMENTS.contains(&name.as_str()))
    {
        return Err(mneme_api::ApiError::invalid(format!(
            "mneme_recall does not accept the argument {name:?}"
        )));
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
    debug_assert_eq!(
        version,
        Some(CONTRACT_VERSION),
        "the contract version is the one spoken"
    );
    let request_id = text(object, "request_id")?;
    let mut payload = vec![
        member("scope", mneme_core::Value::string(scope(object, scopes)?)),
        member("query", mneme_core::Value::string(text(object, "query")?)),
        member("at", mneme_core::Value::string(text(object, "at")?)),
    ];
    debug_assert!(
        payload.len() >= 3,
        "every recall carries scope, query and at"
    );
    optional_members(object, &mut payload)?;
    mneme_cli::recallopts::lower_wave6_7_fields(
        object,
        mneme_cli::recallopts::BudgetEncoding::JsonInteger,
        &mut payload,
    )?;
    Ok(document(request_id, payload))
}

fn optional_members(object: &Arguments, payload: &mut Payload) -> Result<(), mneme_api::ApiError> {
    if object.contains_key("revision") {
        let revision = mneme_core::WorkspaceRevisionId::from_hex(text(object, "revision")?)
            .map_err(mneme_api::ApiError::invalid)?;
        payload.push(member("revision", revision.to_value()));
    }
    if object.contains_key("temporal") {
        let temporal = mneme_core::Value::symbol(text(object, "temporal")?);
        payload.push(member("temporal", temporal));
    }
    if let Some(modes) = object.get("modes") {
        payload.push(member("modes", symbols(modes)?));
    }
    for (input, output) in BOOLEANS {
        if let Some(value) = object.get(input) {
            let flag = value.as_bool().ok_or_else(|| {
                mneme_api::ApiError::invalid(format!("{input} must be a boolean"))
            })?;
            payload.push(member(output, mneme_core::Value::Boolean(flag)));
        }
    }
    for (input, output) in BUDGETS {
        debug_assert!(
            mneme_cli::recallopts::DAEMON_RECALL_ARGUMENTS.contains(&input),
            "a budget argument is in the contract"
        );
        if let Some(value) = object.get(input) {
            debug_assert!(object.contains_key(input), "a present budget was supplied");
            payload.push(member(output, budget(input, value)?));
        }
    }
    Ok(())
}

fn scope(
    object: &Arguments,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<String, mneme_api::ApiError> {
    if object.contains_key("scope") {
        return text(object, "scope").map(str::to_owned);
    }
    let mut bound = scopes.iter();
    match (bound.next(), bound.next()) {
        (Some(only), None) => Ok(only.to_string()),
        _ => Err(mneme_api::ApiError::invalid(
            "mneme_recall needs a scope when the session binds several",
        )),
    }
}

fn text<'a>(object: &'a Arguments, name: &str) -> Result<&'a str, mneme_api::ApiError> {
    object
        .get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid(format!("{name} must be a string")))
}

fn symbols(value: &serde_json::Value) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let items = value
        .as_array()
        .ok_or_else(|| mneme_api::ApiError::invalid("modes must be an array of mode names"))?;
    let mut modes = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("a recall mode must be a string"))?;
        modes.push(mneme_core::Value::symbol(name));
    }
    Ok(mneme_core::Value::sequence(modes))
}

fn budget(name: &str, value: &serde_json::Value) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let count = value.as_u64().ok_or_else(|| {
        mneme_api::ApiError::invalid(format!("{name} must be a non-negative integer"))
    })?;
    mneme_cli::recallopts::validate_recall_budget(name, count)?;
    i64::try_from(count)
        .map(mneme_core::Value::integer)
        .ok()
        .ok_or_else(|| {
            mneme_api::ApiError::invalid(format!("{name} must be a non-negative integer"))
        })
}

fn member(name: &str, value: mneme_core::Value) -> (mneme_core::Symbol, mneme_core::Value) {
    (mneme_core::Symbol::from(name), value)
}

fn document(request_id: &str, payload: Payload) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary([
        member(
            "format",
            mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
        ),
        member(
            "version",
            mneme_core::Value::integer(mneme_api::COMMAND_VERSION),
        ),
        member("request-id", mneme_core::Value::string(request_id)),
        member("operation", mneme_core::Value::symbol("recall")),
        member("payload", mneme_core::Value::symbol_dictionary(payload)),
    ])
}
