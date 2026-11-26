//! CLI adapter for the shared agent API and local stdio MCP.
//!
//! The MCP loop is a transport, not a second API: every request is framed as
//! JSON-RPC 2.0, every tool call goes through `mneme_api`, and the session file
//! is re-read before each call so authorization changes take effect without a
//! restart. Protocol errors are answered; they never end the session.

use std::io::{BufRead, Read, Write};

mod datalog_repl;
mod domain;
mod typed;

/// Largest request line the server will buffer, in bytes.
///
/// A peer that sends more is answered with an error and resynchronised at the
/// next newline; the excess is discarded instead of being held in memory.
pub(crate) const MAX_REQUEST_LINE_BYTES: usize = 1_048_576;

/// Execute an agent CLI command.
pub(crate) fn run(command: crate::AgentCmd) -> Result<std::process::ExitCode, crate::CliError> {
    let path = match &command {
        crate::AgentCmd::Execute {
            semantic_config, ..
        }
        | crate::AgentCmd::Capabilities {
            semantic_config, ..
        }
        | crate::AgentCmd::Mcp {
            semantic_config, ..
        } => semantic_config.as_deref(),
    };
    let semantic = path.map(crate::modelconfig::load).transpose()?;
    match command {
        crate::AgentCmd::Execute { session, input, .. } => {
            execute(&session, input.as_deref(), semantic.as_ref())
        }
        crate::AgentCmd::Capabilities { session, .. } => capabilities(&session, semantic.as_ref()),
        crate::AgentCmd::Mcp { session, .. } => mcp(&session, semantic.as_ref()),
    }
}

fn execute(
    session: &std::path::Path,
    input: Option<&str>,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let session = mneme_api::LocalSession::load(session).map_err(api_error)?;
    let service = configured_service(session, semantic).map_err(api_error)?;
    let text = crate::read_input(input)?;
    let command = match mneme_api::decode(&text) {
        Ok(command) => command,
        Err(error) => {
            report(&format!("error: {}", crate::api_error_text(&error)));
            print_value(&mneme_api::error_document(error.code, &error.message))?;
            return Ok(std::process::ExitCode::from(2));
        }
    };
    let response = service.execute(&command);
    print_value(&response.value)?;
    Ok(if response.ok {
        std::process::ExitCode::SUCCESS
    } else {
        report_error_document(&response.value);
        std::process::ExitCode::from(2)
    })
}

fn capabilities(
    session: &std::path::Path,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let session = mneme_api::LocalSession::load(session).map_err(api_error)?;
    let service = configured_service(session, semantic).map_err(api_error)?;
    let response = service.execute(&mneme_api::ApiCommand::Capabilities {
        request_id: "capabilities".to_owned(),
    });
    print_value(&response.value)?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn print_value(value: &mneme_core::Value) -> Result<(), crate::CliError> {
    let document = mneme_core::encode_document(value);
    crate::print_json(&document)
}

fn api_error(error: mneme_api::ApiError) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn configured_service(
    session: mneme_api::LocalSession,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
) -> Result<mneme_api::ApiService, mneme_api::ApiError> {
    let service = mneme_api::ApiService::new(session);
    match semantic {
        Some(semantic) => service.with_semantic_backend(semantic.clone()),
        None => Ok(service),
    }
}

/// Run one long-lived server until stdin closes.
fn mcp(
    session: &std::path::Path,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
) -> Result<std::process::ExitCode, crate::CliError> {
    // The session must load once before serving, so a broken configuration is
    // an error at startup rather than a stream of failed calls.
    let loaded = mneme_api::LocalSession::load(session).map_err(api_error)?;
    // One cache for the lifetime of the server: a verified-record fact stays
    // verified across calls, so a long conversation does not re-verify the
    // same records in every per-call service.
    let cache = mneme_store::SharedRecordCache::new();
    recover_at_startup(&loaded.workspace_root, &cache);
    // Every call re-reads the session document at this same path.
    serve_loop(session, &cache, semantic)
}

/// D5: a long-lived process recovers at startup and reports a failure without
/// aborting read-only use.
fn recover_at_startup(root: &std::path::Path, cache: &mneme_store::SharedRecordCache) {
    let mut workspace = match recovery_workspace(root, cache) {
        Ok(workspace) => workspace,
        Err(error) => {
            report(&format!("MCP: recovery unavailable: {error}"));
            return;
        }
    };
    match workspace.recover() {
        Ok(recovery) => {
            if recovery.staged_files_removed
                + recovery.orphan_blobs_removed
                + recovery.working_temporaries_removed
                > 0
            {
                report(&format!(
                    "MCP: recovery removed {} staged file(s), {} orphan blob(s) and {} working temporary file(s)",
                    recovery.staged_files_removed,
                    recovery.orphan_blobs_removed,
                    recovery.working_temporaries_removed
                ));
            }
            // An interrupted publication intent is completed by recovery; the
            // operator sees which path was settled and how.
            for publication in &recovery.publications {
                report(&format!(
                    "MCP: recovery settled publication {} as {}",
                    publication.path,
                    publication.state.as_str()
                ));
            }
        }
        Err(error) => report(&format!("MCP: recovery failed: {error}")),
    }
}

/// Open the workspace for startup recovery on the server's record cache.
fn recovery_workspace(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_with_cache(root, crate::workspace_config(), cache.clone()).map_err(
        |error| match error {
            mneme_store::Failure::Validation(diagnostics) => {
                crate::CliError::Diagnostics(diagnostics)
            }
            other => crate::CliError::Message(other.to_string()),
        },
    )
}

/// Report one diagnostic on stderr without letting a closed stderr panic.
#[allow(unknown_lints, ignored_result)] // the served request is already decided; a closed stderr must not abort serving
fn report(text: &str) {
    let _ = crate::write_stderr(&format!("{text}\n"));
}

/// Read request lines and answer them until stdin closes.
fn serve_loop(
    session: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let stdin = std::io::stdin();
    let mut input = std::io::BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut repl_registry = datalog_repl::ReplRegistry::default();
    loop {
        let mut buffer = Vec::new();
        let read = (&mut input)
            .take(MAX_REQUEST_LINE_BYTES as u64 + 1)
            .read_until(b'\n', &mut buffer)
            .map_err(|error| crate::CliError::Message(format!("MCP stdin: {error}")))?;
        if read == 0 {
            return Ok(std::process::ExitCode::SUCCESS);
        }
        if buffer.len() > MAX_REQUEST_LINE_BYTES {
            // The over-long line is not parsed and not buffered whole: the
            // remainder is discarded up to the next newline.
            if buffer.last() != Some(&b'\n') {
                discard_line(&mut input)?;
            }
            write_frame(
                &mut output,
                &error_frame(
                    serde_json::Value::Null,
                    INVALID_REQUEST,
                    "request line exceeds the maximum length",
                ),
            )?;
            continue;
        }
        match line_text(&buffer) {
            Ok(None) => continue,
            Ok(Some(text)) => {
                if let Some(frame) = respond(session, cache, semantic, &mut repl_registry, text) {
                    write_frame(&mut output, &frame)?;
                }
            }
            Err(()) => write_frame(
                &mut output,
                &error_frame(serde_json::Value::Null, PARSE_ERROR, "parse error"),
            )?,
        }
    }
}

/// The UTF-8 text of one line, `None` for a blank line, or an error for
/// invalid UTF-8.
fn line_text(buffer: &[u8]) -> Result<Option<&str>, ()> {
    let mut end = buffer.len();
    while end > 0 && matches!(buffer[end - 1], b'\n' | b'\r') {
        end -= 1;
    }
    if end == 0 {
        return Ok(None);
    }
    std::str::from_utf8(&buffer[..end])
        .map(Some)
        .map_err(|_| ())
}

/// Discard input up to and including the next newline.
fn discard_line<B: BufRead>(input: &mut B) -> Result<(), crate::CliError> {
    loop {
        let buffer = input
            .fill_buf()
            .map_err(|error| crate::CliError::Message(format!("MCP stdin: {error}")))?;
        if buffer.is_empty() {
            return Ok(());
        }
        match buffer.iter().position(|byte| *byte == b'\n') {
            Some(index) => {
                input.consume(index + 1);
                return Ok(());
            }
            None => {
                let length = buffer.len();
                input.consume(length);
            }
        }
    }
}

/// Answer one request line, or return `None` for a notification.
fn respond(
    session: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
    repl_registry: &mut datalog_repl::ReplRegistry,
    text: &str,
) -> Option<serde_json::Value> {
    let message: serde_json::Value = match serde_json::from_str(text) {
        Ok(message) => message,
        Err(_) => {
            return Some(error_frame(
                serde_json::Value::Null,
                PARSE_ERROR,
                "parse error",
            ));
        }
    };
    handle_message(session, cache, semantic, repl_registry, text, &message)
}

/// JSON-RPC 2.0 parse error.
const PARSE_ERROR: i64 = -32700;
/// JSON-RPC 2.0 invalid request.
const INVALID_REQUEST: i64 = -32600;
/// JSON-RPC 2.0 method not found.
const METHOD_NOT_FOUND: i64 = -32601;
/// JSON-RPC 2.0 invalid params.
const INVALID_PARAMS: i64 = -32602;
/// JSON-RPC 2.0 internal error.
const INTERNAL_ERROR: i64 = -32603;

/// Validate one message and answer it.
fn handle_message(
    session: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
    repl_registry: &mut datalog_repl::ReplRegistry,
    raw: &str,
    message: &serde_json::Value,
) -> Option<serde_json::Value> {
    let Some(object) = message.as_object() else {
        let detail = if message.is_array() {
            "batch requests are not supported"
        } else {
            "request must be a JSON object"
        };
        return Some(error_frame(
            serde_json::Value::Null,
            INVALID_REQUEST,
            detail,
        ));
    };
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
        return Some(error_frame(
            serde_json::Value::Null,
            INVALID_REQUEST,
            "jsonrpc must be \"2.0\"",
        ));
    }
    let Some(id) = object.get("id").cloned() else {
        // A request without an id is a notification and is never executed here.
        return None;
    };
    if !matches!(
        &id,
        serde_json::Value::String(_) | serde_json::Value::Number(_) | serde_json::Value::Null
    ) {
        return Some(error_frame(
            serde_json::Value::Null,
            INVALID_REQUEST,
            "id must be a string, number or null",
        ));
    }
    let Some(method) = object.get("method").and_then(serde_json::Value::as_str) else {
        return Some(error_frame(id, INVALID_REQUEST, "method must be a string"));
    };
    if method.starts_with("notifications/") {
        // Notification methods carry no id; a client that supplies one is still
        // answered rather than left waiting.
        return Some(result_frame(id, serde_json::json!({})));
    }
    let answered = match method {
        "initialize" => Ok(serde_json::json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "mneme", "version": env!("CARGO_PKG_VERSION") }
        })),
        "ping" => Ok(serde_json::json!({})),
        "tools/list" => Ok(serde_json::json!({ "tools": tools() })),
        "tools/call" => call_tool(
            session,
            cache,
            semantic,
            repl_registry,
            raw,
            object.get("params"),
        ),
        "shutdown" => Ok(serde_json::Value::Null),
        _ => Err((METHOD_NOT_FOUND, "method not found")),
    };
    Some(match answered {
        Ok(result) => result_frame(id, result),
        Err((code, message)) => error_frame(id, code, message),
    })
}

/// Load the session again for one call.
///
/// A scope removed from the session file stops being served at the next call,
/// without restarting the server, and the failure names no path. The per-call
/// service shares the server's record cache, so facts verified by one call are
/// still trusted by the next.
fn service(
    session: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
) -> Result<mneme_api::ApiService, (i64, &'static str)> {
    match mneme_api::LocalSession::load(session) {
        Ok(session) => {
            let bound = configured_service(session, semantic).map_err(|_| {
                (
                    INTERNAL_ERROR,
                    "semantic backend configuration is unavailable",
                )
            })?;
            Ok(bound.with_record_cache(cache.clone()))
        }
        Err(_) => Err((INTERNAL_ERROR, "session is unavailable")),
    }
}

/// Answer one `tools/call`.
fn call_tool(
    session: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
    repl_registry: &mut datalog_repl::ReplRegistry,
    raw: &str,
    params: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let Some(params) = params.and_then(serde_json::Value::as_object) else {
        return Err((INVALID_PARAMS, "params must be an object"));
    };
    let Some(name) = params.get("name").and_then(serde_json::Value::as_str) else {
        return Err((INVALID_PARAMS, "missing tool name"));
    };
    if name == datalog_repl::TOOL_NAME {
        return datalog_repl::call(session, cache, repl_registry, raw);
    }
    if domain::is_tool(name) {
        return domain::call(session, cache, raw, name);
    }
    if name == "mneme_direction_context" {
        return crate::directioncmd::mcp(session, cache, raw);
    }
    if name == "mneme_image" {
        return image_tool(session, cache, semantic, params.get("arguments"));
    }
    if typed::is_tool(name) {
        return typed::call(session, cache, semantic, raw, name);
    }
    let response = match name {
        "mneme_capabilities" => {
            let request_id = "mcp-capabilities".to_owned();
            let command = mneme_api::ApiCommand::Capabilities { request_id };
            service(session, cache, semantic)?.execute(&command)
        }
        "mneme_command" => {
            let document = document_text(raw, params.get("arguments"))?;
            match mneme_api::decode(&document) {
                Ok(command) => service(session, cache, semantic)?.execute(&command),
                Err(error) => {
                    report(&format!("error: {}", crate::api_error_text(&error)));
                    let value = mneme_core::encode_document(&mneme_api::error_document(
                        error.code,
                        &error.message,
                    ));
                    let text = serde_json::to_string(&value)
                        .map_err(|_| (INTERNAL_ERROR, "cannot encode result"))?;
                    return Ok(tool_result(&text, true));
                }
            }
        }
        _ => return Err((INVALID_PARAMS, "unknown tool")),
    };
    let document = mneme_core::encode_document(&response.value);
    let text =
        serde_json::to_string(&document).map_err(|_| (INTERNAL_ERROR, "cannot encode result"))?;
    if !response.ok {
        report_error_document(&response.value);
    }
    Ok(tool_result(&text, !response.ok))
}

/// Report the error members of one result document on stderr.
///
/// Protocol stdout stays machine-readable; an operator reading stderr still
/// gets the error class and every field diagnostic the request produced.
fn report_error_document(value: &mneme_core::Value) {
    let Some(entries) = value.as_dictionary() else {
        return;
    };
    let Some(error) = entries.get(&mneme_core::Value::symbol("error")) else {
        return;
    };
    let Some(fields) = error.as_dictionary() else {
        return;
    };
    let code = fields
        .get(&mneme_core::Value::symbol("code"))
        .and_then(mneme_core::Value::as_symbol)
        .map_or("error", mneme_core::Symbol::as_str);
    let message = fields
        .get(&mneme_core::Value::symbol("message"))
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("request failed");
    report(&format!("error: {code}: {message}"));
    if let Some(diagnostics) = fields
        .get(&mneme_core::Value::symbol("diagnostics"))
        .and_then(mneme_core::Value::as_sequence)
    {
        for diagnostic in diagnostics {
            if let Some(text) = diagnostic.as_string() {
                report(&format!("  {text}"));
            }
        }
    }
}

/// The exact document text one `mneme_command` call supplies.
///
/// An object argument is taken from the request line verbatim, so a repeated
/// member inside it is refused by the decoder instead of being collapsed by a
/// re-serialisation; a text argument is its own document text.
fn document_text(
    raw: &str,
    arguments: Option<&serde_json::Value>,
) -> Result<String, (i64, &'static str)> {
    let Some(arguments) = arguments.and_then(serde_json::Value::as_object) else {
        return Err((INVALID_PARAMS, "missing document argument"));
    };
    match arguments.get("document") {
        Some(serde_json::Value::String(text)) => Ok(text.clone()),
        Some(serde_json::Value::Object(_)) => match raw_document_text(raw) {
            Some(text) => Ok(text.to_owned()),
            None => Err((
                INVALID_PARAMS,
                "document must be exactly one JSON object member",
            )),
        },
        Some(_) => Err((INVALID_PARAMS, "document must be an object or text")),
        None => Err((INVALID_PARAMS, "missing document argument")),
    }
}

/// The raw text of the `params.arguments.document` value.
fn raw_document_text(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let params = member_value_range(bytes, 0, "params")?;
    let arguments = member_value_range(bytes, params.start, "arguments")?;
    let document = member_value_range(bytes, arguments.start, "document")?;
    text.get(document.start..document.end)
}

/// The byte range of one member's value inside the object at `object_start`.
///
/// A repeated member of the same name is ambiguous and is refused by returning
/// no range.
pub(crate) fn member_value_range(
    bytes: &[u8],
    object_start: usize,
    name: &str,
) -> Option<std::ops::Range<usize>> {
    let mut index = skip_whitespace(bytes, object_start);
    if bytes.get(index) != Some(&b'{') {
        return None;
    }
    index += 1;
    let mut found = None;
    loop {
        index = skip_whitespace(bytes, index);
        match bytes.get(index)? {
            b'}' => return found,
            b'"' => {}
            _ => return None,
        }
        let key_end = skip_string(bytes, index)?;
        let key = bytes.get(index + 1..key_end - 1)?;
        let is_name_match = if key.contains(&b'\\') {
            serde_json::from_slice::<String>(bytes.get(index..key_end)?).ok()? == name
        } else {
            key == name.as_bytes()
        };
        index = skip_whitespace(bytes, key_end);
        if bytes.get(index) != Some(&b':') {
            return None;
        }
        index = skip_whitespace(bytes, index + 1);
        let value_end = skip_value(bytes, index)?;
        if is_name_match {
            if found.is_some() {
                return None;
            }
            found = Some(index..value_end);
        }
        index = skip_whitespace(bytes, value_end);
        match bytes.get(index)? {
            b',' => index += 1,
            b'}' => return found,
            _ => return None,
        }
    }
}

/// The index just past the whitespace starting at `start`.
fn skip_whitespace(bytes: &[u8], start: usize) -> usize {
    let mut index = start;
    while bytes
        .get(index)
        .is_some_and(|byte| byte.is_ascii_whitespace())
    {
        index += 1;
    }
    index
}

/// The index just past the JSON string starting at `start`.
fn skip_string(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'"') {
        return None;
    }
    let mut index = start + 1;
    while let Some(byte) = bytes.get(index) {
        match byte {
            b'\\' => index += 2,
            b'"' => return Some(index + 1),
            _ => index += 1,
        }
    }
    None
}

/// The index just past the JSON value starting at `start`.
fn skip_value(bytes: &[u8], start: usize) -> Option<usize> {
    match bytes.get(start)? {
        b'"' => skip_string(bytes, start),
        b'{' => skip_container(bytes, start, b'{', b'}'),
        b'[' => skip_container(bytes, start, b'[', b']'),
        _ => {
            let mut index = start;
            while bytes.get(index).is_some_and(|byte| {
                !matches!(byte, b',' | b'}' | b']') && !byte.is_ascii_whitespace()
            }) {
                index += 1;
            }
            Some(index)
        }
    }
}

/// The index just past one object or array starting at `start`.
fn skip_container(bytes: &[u8], start: usize, open: u8, close: u8) -> Option<usize> {
    if bytes.get(start) != Some(&open) {
        return None;
    }
    let mut index = skip_whitespace(bytes, start + 1);
    if bytes.get(index) == Some(&close) {
        return Some(index + 1);
    }
    let is_object = open == b'{';
    loop {
        if is_object {
            index = skip_string(bytes, index)?;
            index = skip_whitespace(bytes, index);
            if bytes.get(index) != Some(&b':') {
                return None;
            }
            index = skip_whitespace(bytes, index + 1);
        }
        index = skip_whitespace(bytes, skip_value(bytes, index)?);
        match bytes.get(index)? {
            byte if *byte == close => return Some(index + 1),
            b',' => index = skip_whitespace(bytes, index + 1),
            _ => return None,
        }
    }
}

fn result_frame(id: serde_json::Value, result: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_frame(id: serde_json::Value, code: i64, message: &str) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

/// Write one frame and flush it.
fn write_frame<W: Write>(output: &mut W, frame: &serde_json::Value) -> Result<(), crate::CliError> {
    let mut rendered =
        serde_json::to_vec(frame).map_err(|error| crate::CliError::Message(error.to_string()))?;
    rendered.push(b'\n');
    match output.write_all(&rendered).and_then(|()| output.flush()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
            Err(crate::CliError::ClosedPipe)
        }
        Err(error) => Err(crate::CliError::Message(format!("MCP stdout: {error}"))),
    }
}

fn image_tool(
    session: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    semantic: Option<&mneme_recall::semantic::SemanticRequest>,
    arguments: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = arguments
        .and_then(serde_json::Value::as_object)
        .ok_or((INVALID_PARAMS, "image arguments must be an object"))?;
    if arguments
        .keys()
        .any(|key| !["scope", "target", "revision"].contains(&key.as_str()))
    {
        return Err((INVALID_PARAMS, "unknown image argument"));
    }
    let scope = arguments
        .get("scope")
        .and_then(serde_json::Value::as_str)
        .ok_or((INVALID_PARAMS, "image scope is required"))?;
    let target = arguments
        .get("target")
        .and_then(serde_json::Value::as_str)
        .ok_or((INVALID_PARAMS, "image target is required"))?;
    let pin = mneme_doc::images::parse_target(target)
        .map_err(|_| (INVALID_PARAMS, "invalid pinned image target"))?;
    let revision = match arguments.get("revision") {
        None => None,
        Some(value) => Some(
            mneme_core::WorkspaceRevisionId::from_hex(
                value
                    .as_str()
                    .ok_or((INVALID_PARAMS, "revision must be text"))?,
            )
            .map_err(|_| (INVALID_PARAMS, "invalid workspace revision"))?,
        ),
    };
    let command = mneme_api::ApiCommand::ImageRead {
        request_id: "mcp-image".to_owned(),
        scope: crate::parse_scope_id(scope).map_err(|_| (INVALID_PARAMS, "invalid image scope"))?,
        source: pin.source,
        source_revision: pin.revision,
        revision,
    };
    image_content(service(session, cache, semantic)?.execute(&command))
}

fn image_content(
    response: mneme_api::CallResponse,
) -> Result<serde_json::Value, (i64, &'static str)> {
    if !response.ok {
        report_error_document(&response.value);
        let text = serde_json::to_string(&mneme_core::encode_document(&response.value))
            .map_err(|_| (INTERNAL_ERROR, "cannot encode image refusal"))?;
        return Ok(tool_result(&text, true));
    }
    let fields = response
        .value
        .as_dictionary()
        .ok_or((INTERNAL_ERROR, "invalid image result"))?;
    let data = fields
        .get(&mneme_core::Value::symbol("data"))
        .and_then(mneme_core::Value::as_dictionary)
        .ok_or((INTERNAL_ERROR, "missing image result"))?;
    let bytes = data
        .get(&mneme_core::Value::symbol("bytes"))
        .and_then(mneme_core::Value::as_bytes)
        .ok_or((INTERNAL_ERROR, "missing image bytes"))?;
    let media_type = data
        .get(&mneme_core::Value::symbol("media-type"))
        .and_then(mneme_core::Value::as_string)
        .ok_or((INTERNAL_ERROR, "missing image media type"))?;
    // The generic command carries bytes in tagged JSON. This convenience tool
    // carries them once as MCP image content, with the same metadata beside it.
    let metadata = mneme_core::Value::dictionary(fields.iter().map(|(key, value)| {
        let value = if key
            .as_symbol()
            .is_some_and(|symbol| symbol.as_str() == "data")
        {
            mneme_core::Value::dictionary(
                data.iter()
                    .filter(|(key, _)| {
                        !key.as_symbol()
                            .is_some_and(|symbol| symbol.as_str() == "bytes")
                    })
                    .map(|(key, value)| (key.clone(), value.clone())),
            )
        } else {
            value.clone()
        };
        (key.clone(), value)
    }));
    let text = serde_json::to_string(&mneme_core::encode_document(&metadata))
        .map_err(|_| (INTERNAL_ERROR, "cannot encode image metadata"))?;
    Ok(serde_json::json!({
        "content": [
            { "type": "text", "text": text },
            { "type": "image", "mimeType": media_type, "data": mneme_core::base64::encode(bytes) }
        ],
        "isError": false
    }))
}

fn tool_result(text: &str, is_error: bool) -> serde_json::Value {
    serde_json::json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn tools() -> Vec<serde_json::Value> {
    let mut tools = vec![
        serde_json::json!({
            "name": "mneme_command",
            "description": "Execute one versioned tagged-JSON Mneme agent command.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "document": {
                        "type": ["object", "string"],
                        "description": "A mneme.agent-command tagged JSON document, as an object or as its JSON text."
                    }
                },
                "required": ["document"]
            }
        }),
        serde_json::json!({
            "name": "mneme_image",
            "description": "Read an exact authorized retained PNG/JPEG as image content; no OCR or caption generation.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "description": "Authorized class:local scope" },
                    "target": { "type": "string", "description": "mneme-image:SOURCE/REVISION" },
                    "revision": { "type": "string", "description": "Optional pinned workspace revision" }
                },
                "required": ["scope", "target"],
                "additionalProperties": false
            }
        }),
        serde_json::json!({
            "name": "mneme_capabilities",
            "description": "List the local Mneme API versions, operations, and modes. The typed MCP tool contracts and their versions are listed by tools/list.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ];
    tools.extend(typed::tools());
    tools.push(crate::directioncmd::tool());
    tools.push(datalog_repl::tool());
    tools.extend(domain::tools());
    tools
}
