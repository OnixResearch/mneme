//! Versioned operation-specific MCP tools for the shared agent API.
//!
//! These tools only lower an ergonomic JSON object to one validated `ApiCommand`;
//! the normal `ApiService` remains the sole authorization and execution boundary.

use serde::Deserializer;
use serde::de::{MapAccess, SeqAccess, Visitor};

#[path = "exploremcp.rs"]
pub(super) mod exploremcp;

const CONTRACT_VERSION: u64 = 1;

/// Whether `name` is one of this module's operation-specific tools.
pub(super) fn is_tool(name: &str) -> bool {
    name == super::context::TOOL_NAME
        || super::reasoning::is_tool(name)
        || exploremcp::is_tool(name)
        || matches!(
            name,
            "mneme_recall"
                | "mneme_explain"
                | "mneme_resume"
                | "mneme_proposal_inspect"
                | "mneme_record"
                | "mneme_accept"
                | "mneme_revise"
                | "mneme_forget"
        )
}

/// Lower one MCP call and execute it through the regular service, or hand the
/// context compiler and bounded reasoning tools to their own modules.
pub(super) fn call(
    server: &super::Server<'_>,
    input: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    if input.name == super::context::TOOL_NAME {
        return super::context::call(server, input);
    }
    if super::reasoning::is_tool(input.name) {
        return super::reasoning::call(server, input);
    }
    if exploremcp::is_tool(input.name) {
        return exploremcp::call(server, input);
    }
    // Only the regular typed tools reach the service from here.
    debug_assert_ne!(input.name, super::context::TOOL_NAME);
    debug_assert!(!super::reasoning::is_tool(input.name));
    let (command, write_warrant) = match decode_call(input) {
        Ok(decoded) => decoded,
        Err(error) => return super::structured_tool_error(error, server.diagnostics),
    };
    let warrant_audit_payload = if let Some(warrant_req) = write_warrant
        && let mneme_api::ApiCommand::Record { scope, records, .. } = &command
    {
        let candidate_ids: Vec<mneme_core::RecordId> =
            records.iter().map(|record| record.record_id).collect();
        let audit = match super::epistemicmcp::audit_record_write(
            server,
            scope,
            &candidate_ids,
            &warrant_req,
        ) {
            Ok(audit) => audit,
            Err(error) => return super::structured_tool_error(error, server.diagnostics),
        };
        if !matches!(audit.decision, mneme_memory::WarrantDecision::Admitted) {
            return warrant_blocked_response(&audit, server.diagnostics);
        }
        Some(audit.payload)
    } else {
        None
    };
    let response = server.execute(&command)?;
    if !response.ok {
        super::report_error_document(&response.value, server.diagnostics);
    }
    let mut document = mneme_core::encode_document(&response.value);
    if let (Some(audit_payload), Some(object)) = (warrant_audit_payload, document.as_object_mut()) {
        object.insert("warrant_audit".to_owned(), audit_payload);
    }
    let text = serde_json::to_string(&document)
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode result"))?;
    if input.name == "mneme_recall" {
        let max_bytes = mneme_cli::recallopts::MAX_MCP_RESPONSE_BYTES;
        let over = u64::try_from(text.len())
            .ok()
            .is_none_or(|bytes| bytes > max_bytes);
        if over {
            return super::structured_tool_error(
                mneme_api::ApiError::new(
                    mneme_api::ApiErrorCode::Limit,
                    format!("recall response exceeds maximum bounded size of {max_bytes} bytes"),
                ),
                server.diagnostics,
            );
        }
    }
    Ok(super::tool_result(&text, !response.ok))
}

fn warrant_blocked_response(
    audit: &super::epistemicmcp::WriteWarrantAudit,
    diagnostics: &super::DiagnosticOutput,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let message = match &audit.decision {
        mneme_memory::WarrantDecision::Refused { .. } => {
            "epistemic warrant audit refused write; no records were committed"
        }
        mneme_memory::WarrantDecision::DowngradedToProposed { .. } => {
            "epistemic warrant audit blocked posture or belief escalation; re-submit hedged as unverified_proposal or lower"
        }
        mneme_memory::WarrantDecision::Admitted => "epistemic warrant audit failed",
    };
    let error = mneme_api::ApiError::new(mneme_api::ApiErrorCode::Denied, message);
    let value = mneme_api::error_document_for(&error);
    super::report_error_document(&value, diagnostics);
    let mut document = mneme_core::encode_document(&value);
    if let Some(object) = document.as_object_mut() {
        object.insert("warrant_audit".to_owned(), audit.payload.clone());
    }
    let text = serde_json::to_string(&document)
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode warrant error result"))?;
    Ok(super::tool_result(&text, true))
}

fn decode_call(
    input: super::ToolCall<'_>,
) -> Result<
    (
        mneme_api::ApiCommand,
        Option<super::epistemicmcp::WriteWarrantRequest>,
    ),
    mneme_api::ApiError,
> {
    let text = raw_arguments(input.raw).ok_or_else(|| {
        malformed_arguments("typed tool arguments must be one unambiguous JSON object")
    })?;
    let UniqueJson(arguments) = serde_json::from_str(text).map_err(|_| {
        malformed_arguments("typed tool arguments must be valid JSON without duplicate members")
    })?;
    let command = lower(input.name, &arguments)?;
    let write_warrant = if input.name == "mneme_record"
        && let Some(map) = arguments.as_object()
    {
        super::epistemicmcp::parse_write_warrant_request(map)?
    } else {
        None
    };
    Ok((command, write_warrant))
}

/// Preserve the original argument text so duplicate JSON members are refused.
pub(super) fn raw_arguments(raw: &str) -> Option<&str> {
    let bytes = raw.as_bytes();
    let params = super::member_value_range(bytes, 0, "params")?;
    let arguments = super::member_value_range(bytes, params.start, "arguments")?;
    raw.get(arguments)
}

fn malformed_arguments(message: &str) -> mneme_api::ApiError {
    diagnostic(
        mneme_core::ErrorCode::InvalidTaggedJson,
        mneme_core::Path::root().named("arguments"),
        message,
    )
}

fn lower(
    name: &str,
    value: &serde_json::Value,
) -> Result<mneme_api::ApiCommand, mneme_api::ApiError> {
    let allowed = allowed_arguments(name)?;
    if let Some(version) = value
        .get("contract_version")
        .and_then(serde_json::Value::as_u64)
        && version != CONTRACT_VERSION
    {
        return Err(diagnostic(
            mneme_core::ErrorCode::UnsupportedSchemaVersion,
            mneme_core::Path::root().named("contract_version"),
            format!(
                "unsupported typed MCP contract version {version}; supported version is {CONTRACT_VERSION}"
            ),
        ));
    }
    let arguments = Object::checked(value, mneme_core::Path::root(), allowed)?;
    let version = arguments.required("contract_version")?;
    if version.as_u64().is_none() {
        return Err(arguments.error(
            "contract_version",
            mneme_core::ErrorCode::TypeMismatch,
            "contract_version must be a non-negative JSON integer",
        ));
    }
    let request_id = arguments.text("request_id")?.to_owned();
    let mut payload = Vec::with_capacity(18);
    push(
        &mut payload,
        "scope",
        mneme_core::Value::string(arguments.text("scope")?),
    );
    payload.extend(lower_payload(name, &arguments)?);

    let command = mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("format"),
            mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::integer(mneme_api::COMMAND_VERSION as i64),
        ),
        (
            mneme_core::Symbol::from("request-id"),
            mneme_core::Value::string(request_id),
        ),
        (
            mneme_core::Symbol::from("operation"),
            mneme_core::Value::symbol(operation(name)),
        ),
        (
            mneme_core::Symbol::from("payload"),
            mneme_core::Value::symbol_dictionary(payload),
        ),
    ]);
    mneme_api::ApiCommand::from_value(&command)
}

fn lower_payload(
    name: &str,
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    match name {
        "mneme_recall" => lower_recall(arguments),
        "mneme_explain" => lower_explain(arguments),
        "mneme_resume" => lower_resume(arguments),
        "mneme_proposal_inspect" => lower_proposal_inspect(arguments),
        "mneme_record" => lower_record(arguments),
        "mneme_accept" => lower_accept(arguments),
        "mneme_revise" => lower_revise(arguments),
        "mneme_forget" => lower_forget(arguments),
        _ => Err(diagnostic(
            mneme_core::ErrorCode::TypeMismatch,
            mneme_core::Path::root().named("name"),
            "unknown typed MCP tool",
        )),
    }
}

fn lower_recall(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    let mut payload = Vec::with_capacity(15);
    if let Some(revision) = arguments.optional("revision") {
        push(
            &mut payload,
            "revision",
            workspace_revision(arguments, "revision", revision)?,
        );
    }
    push(
        &mut payload,
        "query",
        mneme_core::Value::string(arguments.text("query")?),
    );
    push(
        &mut payload,
        "at",
        mneme_core::Value::string(arguments.text("at")?),
    );
    push_optional_symbol(&mut payload, arguments, "temporal", "temporal")?;
    push_optional_symbols(&mut payload, arguments, "modes", "modes")?;
    for (input, output) in [
        ("allow_stale", "allow-stale"),
        ("allow_fallback", "allow-fallback"),
        ("allow_partial", "allow-partial"),
        ("include_disputed", "include-disputed"),
        ("include_hypothetical", "include-hypothetical"),
    ] {
        push_optional_boolean(&mut payload, arguments, input, output)?;
    }
    for (input, output) in [
        ("max_items", "max-items"),
        ("max_context_bytes", "max-context-bytes"),
        ("max_quote_bytes", "max-quote-bytes"),
        ("max_time_ms", "max-time-ms"),
    ] {
        push_optional_recall_budget(&mut payload, arguments, input, output)?;
    }
    mneme_cli::recallopts::lower_wave6_7_fields(
        arguments.value,
        mneme_cli::recallopts::BudgetEncoding::DecimalString,
        &mut payload,
    )?;
    Ok(payload)
}

fn lower_explain(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    let mut payload = Vec::with_capacity(3);
    push(
        &mut payload,
        "assertion",
        record_id(arguments, "assertion")?,
    );
    push_optional_budget(&mut payload, arguments, "max_nodes", "max-nodes")?;
    push_optional_budget(
        &mut payload,
        arguments,
        "max_excerpt_bytes",
        "max-excerpt-bytes",
    )?;
    Ok(payload)
}

fn lower_resume(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    Ok(vec![(
        mneme_core::Symbol::from("checkpoint"),
        record_id(arguments, "checkpoint")?,
    )])
}

fn lower_proposal_inspect(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    Ok(vec![(
        mneme_core::Symbol::from("assertion"),
        record_id(arguments, "assertion")?,
    )])
}

fn lower_record(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    let mut payload = Vec::with_capacity(4);
    let base = arguments.required("base_revision")?;
    push(
        &mut payload,
        "base-revision",
        workspace_revision(arguments, "base_revision", base)?,
    );
    push(
        &mut payload,
        "idempotency-key",
        mneme_core::Value::string(arguments.text("idempotency_key")?),
    );
    push(&mut payload, "records", records(arguments)?);
    if arguments.optional("sources").is_some() {
        push(&mut payload, "sources", sources(arguments)?);
    }
    Ok(payload)
}

fn lower_accept(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    let mut payload = Vec::with_capacity(9);
    mutation_identity(&mut payload, arguments)?;
    push(
        &mut payload,
        "assertion",
        record_id(arguments, "assertion")?,
    );
    push(&mut payload, "decision", record_id(arguments, "decision")?);
    push(
        &mut payload,
        "decision-revision",
        revision_id(arguments, "decision_revision")?,
    );
    push(
        &mut payload,
        "accepted-revision",
        revision_id(arguments, "accepted_revision")?,
    );
    push(
        &mut payload,
        "policy",
        mneme_core::Value::string(arguments.text("policy")?),
    );
    push(
        &mut payload,
        "rationale",
        mneme_core::Value::string(arguments.text("rationale")?),
    );
    Ok(payload)
}

fn lower_revise(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    let mut payload = Vec::with_capacity(10);
    mutation_identity(&mut payload, arguments)?;
    push(
        &mut payload,
        "assertion",
        record_id(arguments, "assertion")?,
    );
    push(
        &mut payload,
        "action",
        mneme_core::Value::symbol(arguments.text("action")?),
    );
    push(
        &mut payload,
        "rationale",
        mneme_core::Value::string(arguments.text("rationale")?),
    );
    push(&mut payload, "decision", record_id(arguments, "decision")?);
    push(
        &mut payload,
        "decision-revision",
        revision_id(arguments, "decision_revision")?,
    );
    push(
        &mut payload,
        "revised-revision",
        revision_id(arguments, "revised_revision")?,
    );
    if arguments.optional("superseded_by").is_some() {
        push(
            &mut payload,
            "superseded-by",
            record_id(arguments, "superseded_by")?,
        );
    }
    Ok(payload)
}

fn lower_forget(
    arguments: &Object<'_>,
) -> Result<Vec<(mneme_core::Symbol, mneme_core::Value)>, mneme_api::ApiError> {
    let mut payload = Vec::with_capacity(4);
    mutation_identity(&mut payload, arguments)?;
    push(&mut payload, "selector", selector(arguments)?);
    if arguments.optional("effective").is_some() {
        push(
            &mut payload,
            "effective",
            mneme_core::Value::string(arguments.text("effective")?),
        );
    }
    Ok(payload)
}

fn allowed_arguments(name: &str) -> Result<&'static [&'static str], mneme_api::ApiError> {
    match name {
        "mneme_recall" => Ok(mneme_cli::recallopts::AGENT_RECALL_ARGUMENTS),
        "mneme_explain" => Ok(EXPLAIN_ARGUMENTS),
        "mneme_resume" => Ok(RESUME_ARGUMENTS),
        "mneme_proposal_inspect" => Ok(PROPOSAL_INSPECT_ARGUMENTS),
        "mneme_record" => Ok(RECORD_ARGUMENTS),
        "mneme_accept" => Ok(ACCEPT_ARGUMENTS),
        "mneme_revise" => Ok(REVISE_ARGUMENTS),
        "mneme_forget" => Ok(FORGET_ARGUMENTS),
        _ => Err(diagnostic(
            mneme_core::ErrorCode::TypeMismatch,
            mneme_core::Path::root().named("name"),
            "unknown typed MCP tool",
        )),
    }
}

const EXPLAIN_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "assertion",
    "max_nodes",
    "max_excerpt_bytes",
];
const RESUME_ARGUMENTS: &[&str] = &["contract_version", "request_id", "scope", "checkpoint"];
const PROPOSAL_INSPECT_ARGUMENTS: &[&str] =
    &["contract_version", "request_id", "scope", "assertion"];
const RECORD_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "base_revision",
    "idempotency_key",
    "records",
    "sources",
    "read_set",
    "claimed_posture",
    "claimed_belief_num",
    "claimed_belief_denom",
];
const ACCEPT_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "base_revision",
    "idempotency_key",
    "assertion",
    "decision",
    "decision_revision",
    "accepted_revision",
    "policy",
    "rationale",
];
const REVISE_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "base_revision",
    "idempotency_key",
    "assertion",
    "action",
    "rationale",
    "decision",
    "decision_revision",
    "revised_revision",
    "superseded_by",
];
const FORGET_ARGUMENTS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "base_revision",
    "idempotency_key",
    "selector",
    "effective",
];

fn operation(name: &str) -> &'static str {
    match name {
        "mneme_recall" => "recall",
        "mneme_explain" => "explain",
        "mneme_resume" => "resume",
        "mneme_proposal_inspect" => "proposal.inspect",
        "mneme_record" => "record",
        "mneme_accept" => "accept",
        "mneme_revise" => "revise",
        "mneme_forget" => "forget",
        _ => "unknown",
    }
}

fn mutation_identity(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    arguments: &Object<'_>,
) -> Result<(), mneme_api::ApiError> {
    push(
        payload,
        "base-revision",
        workspace_revision(
            arguments,
            "base_revision",
            arguments.required("base_revision")?,
        )?,
    );
    push(
        payload,
        "idempotency-key",
        mneme_core::Value::string(arguments.text("idempotency_key")?),
    );
    Ok(())
}

fn push(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    name: &str,
    value: mneme_core::Value,
) {
    payload.push((mneme_core::Symbol::from(name), value));
}

fn record_id(arguments: &Object<'_>, name: &str) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let text = arguments.text(name)?;
    mneme_core::RecordId::from_hex(text)
        .map(mneme_core::RecordId::to_value)
        .map_err(|message| arguments.error(name, mneme_core::ErrorCode::InvalidIdentifier, message))
}

fn revision_id(
    arguments: &Object<'_>,
    name: &str,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let text = arguments.text(name)?;
    mneme_core::RevisionId::from_hex(text)
        .map(mneme_core::RevisionId::to_value)
        .map_err(|message| arguments.error(name, mneme_core::ErrorCode::InvalidIdentifier, message))
}

fn workspace_revision(
    arguments: &Object<'_>,
    name: &str,
    value: &serde_json::Value,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let text = value.as_str().ok_or_else(|| {
        arguments.error(
            name,
            mneme_core::ErrorCode::TypeMismatch,
            "workspace revision must be a lowercase hexadecimal string",
        )
    })?;
    mneme_core::WorkspaceRevisionId::from_hex(text)
        .map(mneme_core::WorkspaceRevisionId::to_value)
        .map_err(|message| arguments.error(name, mneme_core::ErrorCode::InvalidIdentifier, message))
}

fn push_optional_symbol(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    arguments: &Object<'_>,
    input: &str,
    output: &str,
) -> Result<(), mneme_api::ApiError> {
    if arguments.optional(input).is_some() {
        push(
            payload,
            output,
            mneme_core::Value::symbol(arguments.text(input)?),
        );
    }
    Ok(())
}

fn push_optional_symbols(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    arguments: &Object<'_>,
    input: &str,
    output: &str,
) -> Result<(), mneme_api::ApiError> {
    let Some(values) = arguments.optional(input) else {
        return Ok(());
    };
    let values = values.as_array().ok_or_else(|| {
        arguments.error(
            input,
            mneme_core::ErrorCode::TypeMismatch,
            "recall modes must be an array of declared mode names",
        )
    })?;
    let mut modes = Vec::with_capacity(values.len());
    for (index, value) in values.iter().enumerate() {
        let mode = value.as_str().ok_or_else(|| {
            diagnostic(
                mneme_core::ErrorCode::TypeMismatch,
                arguments.path.named(input).index(index),
                "recall mode must be a string enum value",
            )
        })?;
        if !matches!(mode, "lexical" | "vector" | "semantic") {
            return Err(diagnostic(
                mneme_core::ErrorCode::TypeMismatch,
                arguments.path.named(input).index(index),
                "typed recall supports only lexical, vector, and semantic modes",
            ));
        }
        modes.push(mneme_core::Value::symbol(mode));
    }
    push(payload, output, mneme_core::Value::sequence(modes));
    Ok(())
}

fn push_optional_boolean(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    arguments: &Object<'_>,
    input: &str,
    output: &str,
) -> Result<(), mneme_api::ApiError> {
    if let Some(value) = arguments.optional(input) {
        let is_boolean = value.as_bool().ok_or_else(|| {
            arguments.error(
                input,
                mneme_core::ErrorCode::TypeMismatch,
                "flag must be a JSON boolean",
            )
        })?;
        push(payload, output, mneme_core::Value::Boolean(is_boolean));
    }
    Ok(())
}

fn push_optional_recall_budget(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    arguments: &Object<'_>,
    input: &str,
    output: &str,
) -> Result<(), mneme_api::ApiError> {
    let Some(value) = arguments.optional(input) else {
        return Ok(());
    };
    let text = value.as_str().ok_or_else(|| {
        arguments.error(
            input,
            mneme_core::ErrorCode::TypeMismatch,
            "byte/count/time budgets must be canonical non-negative decimal strings",
        )
    })?;
    if !is_canonical_decimal(text) {
        return Err(arguments.error(
            input,
            mneme_core::ErrorCode::InvalidIntegerText,
            "budget must be canonical non-negative decimal text without a sign or leading zero",
        ));
    }
    let count = text.parse::<u64>().map_err(|_| {
        arguments.error(
            input,
            mneme_core::ErrorCode::AdapterIntegerOutOfRange,
            "budget exceeds the shared API's supported integer range",
        )
    })?;
    mneme_cli::recallopts::validate_recall_budget(input, count)?;
    let integer = i64::try_from(count).map_err(|_| {
        arguments.error(
            input,
            mneme_core::ErrorCode::AdapterIntegerOutOfRange,
            "budget exceeds the shared API's supported signed-integer range",
        )
    })?;
    push(payload, output, mneme_core::Value::integer(integer));
    Ok(())
}

fn push_optional_budget(
    payload: &mut Vec<(mneme_core::Symbol, mneme_core::Value)>,
    arguments: &Object<'_>,
    input: &str,
    output: &str,
) -> Result<(), mneme_api::ApiError> {
    let Some(value) = arguments.optional(input) else {
        return Ok(());
    };
    let text = value.as_str().ok_or_else(|| {
        arguments.error(
            input,
            mneme_core::ErrorCode::TypeMismatch,
            "byte/count/time budgets must be canonical non-negative decimal strings",
        )
    })?;
    if !is_canonical_decimal(text) {
        return Err(arguments.error(
            input,
            mneme_core::ErrorCode::InvalidIntegerText,
            "budget must be canonical non-negative decimal text without a sign or leading zero",
        ));
    }
    let integer = text.parse::<i64>().map_err(|_| {
        arguments.error(
            input,
            mneme_core::ErrorCode::AdapterIntegerOutOfRange,
            "budget exceeds the shared API's supported signed-integer range",
        )
    })?;
    push(payload, output, mneme_core::Value::integer(integer));
    Ok(())
}

use mneme_cli::recallopts::is_canonical_decimal;

fn records(arguments: &Object<'_>) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let values = arguments.required("records")?;
    let records = values.as_array().ok_or_else(|| {
        arguments.error(
            "records",
            mneme_core::ErrorCode::TypeMismatch,
            "records must be an array of tagged Preserves record values",
        )
    })?;
    let mut output = Vec::with_capacity(records.len());
    for (index, record) in records.iter().enumerate() {
        let path = arguments.path.named("records").index(index);
        // The full command already contains its dictionary, payload dictionary
        // and records sequence. Match the generic transport's nesting budget.
        let value = mneme_core::decode_nested_value(record, &path, 3)
            .map_err(mneme_api::ApiError::from_diagnostic)?;
        output.push(value);
    }
    Ok(mneme_core::Value::sequence(output))
}

fn sources(arguments: &Object<'_>) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let sources = arguments.required("sources")?.as_array().ok_or_else(|| {
        arguments.error(
            "sources",
            mneme_core::ErrorCode::TypeMismatch,
            "sources must be an array",
        )
    })?;
    let mut output = Vec::with_capacity(sources.len());
    for (index, source) in sources.iter().enumerate() {
        let path = arguments.path.named("sources").index(index);
        let source = Object::checked(source, path, &["bytes", "media_type"])?;
        let bytes_json = source.required("bytes")?;
        let bytes = mneme_core::decode_value(bytes_json, &source.path.named("bytes"))
            .map_err(mneme_api::ApiError::from_diagnostic)?;
        if bytes.as_bytes().is_none() {
            return Err(source.error(
                "bytes",
                mneme_core::ErrorCode::TypeMismatch,
                "source bytes must use the tagged bytes value, not text or an integer array",
            ));
        }
        output.push(mneme_core::Value::symbol_dictionary([
            (mneme_core::Symbol::from("bytes"), bytes),
            (
                mneme_core::Symbol::from("media-type"),
                mneme_core::Value::string(source.text("media_type")?),
            ),
        ]));
    }
    Ok(mneme_core::Value::sequence(output))
}

fn selector(arguments: &Object<'_>) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let selector = Object::checked(
        arguments.required("selector")?,
        arguments.path.named("selector"),
        &["kind", "target", "revision"],
    )?;
    let kind = selector.text("kind")?;
    let mut fields = vec![(
        mneme_core::Symbol::from("kind"),
        mneme_core::Value::symbol(kind),
    )];
    let target = if kind == "digest" {
        mneme_core::decode_value(selector.required("target")?, &selector.path.named("target"))
            .map_err(mneme_api::ApiError::from_diagnostic)?
    } else {
        record_id(&selector, "target")?
    };
    fields.push((mneme_core::Symbol::from("target"), target));
    match (kind, selector.optional("revision")) {
        ("source-revision", Some(_)) => fields.push((
            mneme_core::Symbol::from("revision"),
            revision_id(&selector, "revision")?,
        )),
        ("source-revision", None) => {
            return Err(selector.error(
                "revision",
                mneme_core::ErrorCode::MissingField,
                "source-revision selectors require a revision id",
            ));
        }
        (_, Some(_)) => {
            return Err(selector.error(
                "revision",
                mneme_core::ErrorCode::TypeMismatch,
                "revision is supported only for source-revision selectors",
            ));
        }
        (_, None) => {}
    }
    Ok(mneme_core::Value::symbol_dictionary(fields))
}

fn diagnostic(
    code: mneme_core::ErrorCode,
    path: mneme_core::Path,
    message: impl Into<String>,
) -> mneme_api::ApiError {
    mneme_api::ApiError::from_diagnostic(mneme_core::Diagnostic::new(
        mneme_core::Stage::Envelope,
        code,
        path,
        message,
    ))
}

struct Object<'a> {
    value: &'a serde_json::Map<String, serde_json::Value>,
    path: mneme_core::Path,
}

impl<'a> Object<'a> {
    fn checked(
        value: &'a serde_json::Value,
        path: mneme_core::Path,
        allowed: &[&str],
    ) -> Result<Self, mneme_api::ApiError> {
        let Some(value) = value.as_object() else {
            return Err(diagnostic(
                mneme_core::ErrorCode::TypeMismatch,
                path,
                "typed tool arguments must be a JSON object",
            ));
        };
        for name in value.keys() {
            if !allowed.contains(&name.as_str()) {
                return Err(diagnostic(
                    mneme_core::ErrorCode::TypeMismatch,
                    path.named(name.clone()),
                    "unsupported typed MCP argument field",
                ));
            }
        }
        Ok(Object { value, path })
    }

    fn optional(&self, name: &str) -> Option<&'a serde_json::Value> {
        self.value.get(name)
    }

    fn required(&self, name: &str) -> Result<&'a serde_json::Value, mneme_api::ApiError> {
        self.optional(name).ok_or_else(|| {
            self.error(
                name,
                mneme_core::ErrorCode::MissingField,
                "required typed MCP argument is missing",
            )
        })
    }

    fn text(&self, name: &str) -> Result<&'a str, mneme_api::ApiError> {
        self.required(name)?.as_str().ok_or_else(|| {
            self.error(
                name,
                mneme_core::ErrorCode::TypeMismatch,
                "argument must be a JSON string",
            )
        })
    }

    fn error(
        &self,
        name: &str,
        code: mneme_core::ErrorCode,
        message: impl Into<String>,
    ) -> mneme_api::ApiError {
        diagnostic(code, self.path.named(name), message)
    }
}

/// One JSON value parser which refuses duplicate object members at every depth.
pub(super) struct UniqueJson(pub(super) serde_json::Value);

impl<'de> serde::Deserialize<'de> for UniqueJson {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(UniqueVisitor)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = UniqueJson;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a JSON value with unique object member names")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
        Ok(UniqueJson(serde_json::Value::Bool(value)))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
        Ok(UniqueJson(serde_json::Value::Number(value.into())))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
        Ok(UniqueJson(serde_json::Value::Number(value.into())))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Self::Value, E>
    where
        E: serde::de::Error,
    {
        serde_json::Number::from_f64(value)
            .map(serde_json::Value::Number)
            .map(UniqueJson)
            .ok_or_else(|| E::custom("JSON number is not finite"))
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(UniqueJson(serde_json::Value::String(value.to_owned())))
    }

    fn visit_string<E>(self, value: String) -> Result<Self::Value, E> {
        Ok(UniqueJson(serde_json::Value::String(value)))
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(UniqueJson(serde_json::Value::Null))
    }

    fn visit_seq<A>(self, mut sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        let mut values = Vec::with_capacity(sequence.size_hint().unwrap_or(0));
        while let Some(UniqueJson(value)) = sequence.next_element()? {
            values.push(value);
        }
        Ok(UniqueJson(serde_json::Value::Array(values)))
    }

    fn visit_map<A>(self, mut object: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut values = serde_json::Map::new();
        while let Some(name) = object.next_key::<String>()? {
            if values.contains_key(&name) {
                return Err(serde::de::Error::custom(format!(
                    "duplicate JSON member {name:?}"
                )));
            }
            let UniqueJson(value) = object.next_value()?;
            values.insert(name, value);
        }
        Ok(UniqueJson(serde_json::Value::Object(values)))
    }
}

/// The schemas exposed by `tools/list` identify each typed contract version.
pub(super) fn tools() -> Vec<serde_json::Value> {
    let mut tools = vec![
        recall_tool(),
        explain_tool(),
        resume_tool(),
        proposal_inspect_tool(),
        record_tool(),
        accept_tool(),
        revise_tool(),
        forget_tool(),
        super::context::tool(),
    ];
    tools.extend(super::reasoning::tools());
    tools.extend(exploremcp::tools());
    tools
}

fn recall_tool() -> serde_json::Value {
    let mut properties = vec![
        ("scope", json_schema_scope()),
        (
            "revision",
            json_schema_id("Canonical lowercase 32-hex workspace revision id."),
        ),
        ("query", json_schema_string("Recall query text.")),
        (
            "at",
            serde_json::json!({ "type": "string", "format": "date-time", "description": "RFC 3339 request time." }),
        ),
        (
            "temporal",
            serde_json::json!({ "type": "string", "enum": ["current", "historical", "inspection"], "default": "current" }),
        ),
        (
            "modes",
            serde_json::json!({ "type": "array", "items": { "type": "string", "enum": ["lexical", "vector", "semantic"] }, "default": ["lexical"], "description": "Semantic mode runs only when the host has an explicitly configured embedding backend; otherwise it is reported unavailable or refused according to fallback policy. No model configuration is accepted in the MCP request." }),
        ),
        (
            "allow_stale",
            serde_json::json!({ "type": "boolean", "default": false }),
        ),
        (
            "allow_fallback",
            serde_json::json!({ "type": "boolean", "default": true }),
        ),
        (
            "allow_partial",
            serde_json::json!({ "type": "boolean", "default": true }),
        ),
        (
            "include_disputed",
            serde_json::json!({ "type": "boolean", "default": false }),
        ),
        (
            "include_hypothetical",
            serde_json::json!({ "type": "boolean", "default": false }),
        ),
        (
            "max_items",
            json_schema_decimal("Exact non-negative decimal count budget, not a token count."),
        ),
        (
            "max_context_bytes",
            json_schema_decimal("Exact non-negative decimal byte budget, not a token count."),
        ),
        (
            "max_quote_bytes",
            json_schema_decimal("Exact non-negative decimal byte budget, not a token count."),
        ),
        (
            "max_time_ms",
            json_schema_decimal("Exact non-negative decimal time budget in milliseconds."),
        ),
    ];
    properties.extend(mneme_cli::recallopts::recall_option_schema_properties(
        mneme_cli::recallopts::BudgetEncoding::DecimalString,
    ));
    tool_schema(
        "mneme_recall",
        "Contract version 1: bounded read-only recall. Omitting revision reads the current head once; temporal defaults to current, modes to lexical, and API limits to their documented byte/count defaults. Optional Wave 6/7 lexical_version, language_hint, temporal_constraint, relative_temporal_policy, query_budget_bytes, chunk_overlap_bytes, and shard_search options are supported.",
        properties,
        &["scope", "query", "at"],
        None,
    )
}

fn explain_tool() -> serde_json::Value {
    tool_schema(
        "mneme_explain",
        "Contract version 1: read-only bounded evidence explanation. No revision, status filter, token budget, or unlisted field is accepted; API result citations and omission metadata are returned unchanged.",
        vec![
            ("scope", json_schema_scope()),
            (
                "assertion",
                json_schema_id("Canonical lowercase 32-hex assertion record id."),
            ),
            (
                "max_nodes",
                json_schema_decimal("Exact non-negative node-count budget."),
            ),
            (
                "max_excerpt_bytes",
                json_schema_decimal("Exact non-negative excerpt byte budget."),
            ),
        ],
        &["scope", "assertion"],
        None,
    )
}

fn resume_tool() -> serde_json::Value {
    tool_schema(
        "mneme_resume",
        "Contract version 1: read-only checkpoint inspection. It never executes a stored plan or promotes an attempt; the API's revision and uncertainty metadata are returned unchanged.",
        vec![
            ("scope", json_schema_scope()),
            (
                "checkpoint",
                json_schema_id("Canonical lowercase 32-hex checkpoint record id."),
            ),
        ],
        &["scope", "checkpoint"],
        None,
    )
}

fn proposal_inspect_tool() -> serde_json::Value {
    tool_schema(
        "mneme_proposal_inspect",
        "Contract version 1: read-only proposal/assertion lifecycle inspection. It never accepts or rejects a proposal.",
        vec![
            ("scope", json_schema_scope()),
            (
                "assertion",
                json_schema_id("Canonical lowercase 32-hex assertion record id."),
            ),
        ],
        &["scope", "assertion"],
        None,
    )
}

fn record_tool() -> serde_json::Value {
    tool_schema(
        "mneme_record",
        "Contract version 1: explicitly record validated Preserves records and optional source blobs. Recording preserves proposal lifecycle and never implicitly accepts an assertion. Mutation replay/conflict behavior is owned by the shared API.",
        vec![
            ("scope", json_schema_scope()),
            (
                "base_revision",
                json_schema_id("Canonical lowercase 32-hex base workspace revision id."),
            ),
            (
                "idempotency_key",
                json_schema_string("Scoped coordinator idempotency key."),
            ),
            (
                "records",
                serde_json::json!({ "type": "array", "items": { "$ref": "#/$defs/value" } }),
            ),
            (
                "sources",
                serde_json::json!({
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "bytes": { "$ref": "#/$defs/bytes" },
                            "media_type": json_schema_string("Media type string."),
                        },
                        "required": ["bytes", "media_type"],
                        "additionalProperties": false
                    }
                }),
            ),
            (
                "read_set",
                serde_json::json!({
                    "type": "array",
                    "items": json_schema_id("Canonical lowercase 32-hex grounding premise record id."),
                    "description": "Optional grounding read-set record ids. When supplied (with or without claimed_posture), Mneme automatically runs Conservation of Epistemic Warrant against the pinned view and live validity envelopes before committing."
                }),
            ),
            (
                "claimed_posture",
                serde_json::json!({
                    "type": "string",
                    "enum": ["unknown", "unverified_proposal", "regime_drifted", "disputed", "accepted"],
                    "description": "Optional claimed epistemic posture audited against read_set; escalating above grounding premises fails closed."
                }),
            ),
            (
                "claimed_belief_num",
                serde_json::json!({
                    "type": ["integer", "string"],
                    "description": "Optional exact rational claimed belief numerator for warrant conservation audit (default 0)."
                }),
            ),
            (
                "claimed_belief_denom",
                serde_json::json!({
                    "type": ["integer", "string"],
                    "description": "Optional exact rational claimed belief denominator for warrant conservation audit (default 1)."
                }),
            ),
        ],
        &["scope", "base_revision", "idempotency_key", "records"],
        Some(tagged_value_definitions()),
    )
}

fn accept_tool() -> serde_json::Value {
    let id = || json_schema_id("Canonical lowercase 32-hex record or revision id.");
    tool_schema(
        "mneme_accept",
        "Contract version 1: explicit validated acceptance. This operation, not recording or inspection, is the only typed MCP promotion path.",
        vec![
            ("scope", json_schema_scope()),
            ("base_revision", id()),
            (
                "idempotency_key",
                json_schema_string("Scoped coordinator idempotency key."),
            ),
            ("assertion", id()),
            ("decision", id()),
            ("decision_revision", id()),
            ("accepted_revision", id()),
            ("policy", json_schema_string("Acceptance policy identity.")),
            (
                "rationale",
                json_schema_string("Explicit acceptance rationale."),
            ),
        ],
        &[
            "scope",
            "base_revision",
            "idempotency_key",
            "assertion",
            "decision",
            "decision_revision",
            "accepted_revision",
            "policy",
            "rationale",
        ],
        None,
    )
}

fn revise_tool() -> serde_json::Value {
    let id = || json_schema_id("Canonical lowercase 32-hex record or revision id.");
    tool_schema(
        "mneme_revise",
        "Contract version 1: explicit supersede/correct, dispute, or retract transition through the shared API; this does not perform erasure.",
        vec![
            ("scope", json_schema_scope()),
            ("base_revision", id()),
            (
                "idempotency_key",
                json_schema_string("Scoped coordinator idempotency key."),
            ),
            ("assertion", id()),
            (
                "action",
                serde_json::json!({ "type": "string", "enum": ["supersede", "correct", "dispute", "retract"] }),
            ),
            (
                "rationale",
                json_schema_string("Explicit transition rationale."),
            ),
            ("decision", id()),
            ("decision_revision", id()),
            ("revised_revision", id()),
            ("superseded_by", id()),
        ],
        &[
            "scope",
            "base_revision",
            "idempotency_key",
            "assertion",
            "action",
            "rationale",
            "decision",
            "decision_revision",
            "revised_revision",
        ],
        None,
    )
}

fn forget_tool() -> serde_json::Value {
    let id = json_schema_id("Canonical lowercase 32-hex record or revision id.");
    tool_schema(
        "mneme_forget",
        "Contract version 1: explicit retention-backed forgetting. Returns the shared API's logical/physical progress and limitations; it does not claim physical cleanup from a tombstone.",
        vec![
            ("scope", json_schema_scope()),
            ("base_revision", id.clone()),
            (
                "idempotency_key",
                json_schema_string("Scoped coordinator idempotency key."),
            ),
            (
                "selector",
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["source", "source-revision", "assertion", "source-support", "digest"] },
                        "target": { "oneOf": [id, { "$ref": "#/$defs/value" }] },
                        "revision": json_schema_id("Canonical lowercase 32-hex source revision id.")
                    },
                    "required": ["kind", "target"],
                    "additionalProperties": false,
                    "allOf": [
                        { "if": { "properties": { "kind": { "const": "source-revision" } }, "required": ["kind"] }, "then": { "required": ["revision"] } },
                        { "if": { "properties": { "kind": { "enum": ["source", "assertion", "source-support", "digest"] } }, "required": ["kind"] }, "then": { "not": { "required": ["revision"] } } }
                    ],
                    "description": "For digest, target is the exact tagged digest value; for all other selectors it is a canonical record-id string. source-revision additionally requires revision."
                }),
            ),
            (
                "effective",
                serde_json::json!({ "type": "string", "format": "date-time", "description": "Optional RFC 3339 effective time." }),
            ),
        ],
        &["scope", "base_revision", "idempotency_key", "selector"],
        Some(tagged_value_definitions()),
    )
}

fn tool_schema(
    name: &str,
    description: &str,
    extra: Vec<(&str, serde_json::Value)>,
    required_extra: &[&str],
    definitions: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut properties = serde_json::Map::from_iter(
        extra
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value)),
    );
    properties.insert(
        "contract_version".to_owned(),
        serde_json::json!({
            "type": "integer",
            "description": "Required typed-tool contract version. Version 1 is supported; other versions receive a structured unsupported-version result."
        }),
    );
    properties.insert(
        "request_id".to_owned(),
        json_schema_string(
            "Stable caller request identity; reuse it with the same mutation to replay its result.",
        ),
    );
    let mut required = Vec::with_capacity(2 + required_extra.len());
    required.extend(["contract_version", "request_id"]);
    required.extend_from_slice(required_extra);
    let mut schema = serde_json::Map::from_iter([
        ("type".to_owned(), serde_json::json!("object")),
        (
            "properties".to_owned(),
            serde_json::Value::Object(properties),
        ),
        ("required".to_owned(), serde_json::json!(required)),
        (
            "additionalProperties".to_owned(),
            serde_json::Value::Bool(false),
        ),
    ]);
    if let Some(definitions) = definitions {
        schema.insert("$defs".to_owned(), definitions);
    }
    serde_json::json!({
        "name": name,
        "description": description,
        "inputSchema": serde_json::Value::Object(schema)
    })
}

fn json_schema_scope() -> serde_json::Value {
    serde_json::json!({
        "type": "string",
        "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$",
        "description": "Authorized class:local scope label; this does not grant authority."
    })
}

fn tagged_value_definitions() -> serde_json::Value {
    serde_json::json!({
        "value": { "oneOf": [
            { "$ref": "#/$defs/bool" }, { "$ref": "#/$defs/double" },
            { "$ref": "#/$defs/int" }, { "$ref": "#/$defs/string" },
            { "$ref": "#/$defs/bytes" }, { "$ref": "#/$defs/symbol" },
            { "$ref": "#/$defs/record" }, { "$ref": "#/$defs/sequence" },
            { "$ref": "#/$defs/set" }, { "$ref": "#/$defs/dictionary" },
            { "$ref": "#/$defs/embedded" }
        ] },
        "bool": { "type": "object", "properties": { "t": { "const": "bool" }, "v": { "type": "boolean" } }, "required": ["t", "v"], "additionalProperties": false },
        "double": { "type": "object", "properties": { "t": { "const": "double" }, "bits": { "type": "string", "pattern": "^[0-9a-f]{16}$" } }, "required": ["t", "bits"], "additionalProperties": false },
        "int": { "type": "object", "properties": { "t": { "const": "int" }, "v": { "type": "string", "pattern": "^(0|-?[1-9][0-9]*)$", "description": "Exact arbitrary-precision decimal integer; never a JSON number." } }, "required": ["t", "v"], "additionalProperties": false },
        "string": { "type": "object", "properties": { "t": { "const": "string" }, "v": { "type": "string" } }, "required": ["t", "v"], "additionalProperties": false },
        "bytes": { "type": "object", "properties": { "t": { "const": "bytes" }, "v": { "type": "string", "contentEncoding": "base64" } }, "required": ["t", "v"], "additionalProperties": false },
        "symbol": { "type": "object", "properties": { "t": { "const": "symbol" }, "v": { "type": "string" } }, "required": ["t", "v"], "additionalProperties": false },
        "record": { "type": "object", "properties": { "t": { "const": "record" }, "label": { "$ref": "#/$defs/value" }, "fields": { "type": "array", "items": { "$ref": "#/$defs/value" } } }, "required": ["t", "label", "fields"], "additionalProperties": false },
        "sequence": { "type": "object", "properties": { "t": { "const": "sequence" }, "items": { "type": "array", "items": { "$ref": "#/$defs/value" } } }, "required": ["t", "items"], "additionalProperties": false },
        "set": { "type": "object", "properties": { "t": { "const": "set" }, "items": { "type": "array", "items": { "$ref": "#/$defs/value" } } }, "required": ["t", "items"], "additionalProperties": false },
        "dictionary": { "type": "object", "properties": { "t": { "const": "dictionary" }, "entries": { "type": "array", "items": { "$ref": "#/$defs/entry" } } }, "required": ["t", "entries"], "additionalProperties": false },
        "entry": { "type": "object", "properties": { "t": { "const": "entry" }, "key": { "$ref": "#/$defs/value" }, "value": { "$ref": "#/$defs/value" } }, "required": ["t", "key", "value"], "additionalProperties": false },
        "embedded": { "type": "object", "properties": { "t": { "const": "embedded" }, "value": { "$ref": "#/$defs/value" } }, "required": ["t", "value"], "additionalProperties": false }
    })
}

fn json_schema_string(description: &str) -> serde_json::Value {
    serde_json::json!({ "type": "string", "description": description })
}

fn json_schema_id(description: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "string",
        "pattern": "^[0-9a-f]{32}$",
        "description": description
    })
}

fn json_schema_decimal(description: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "string",
        "pattern": "^(0|[1-9][0-9]*)$",
        "description": description
    })
}
