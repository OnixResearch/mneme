//! CLI adapter for the shared agent API and local stdio MCP.
//!
//! The MCP loop is a transport, not a second API: every request is framed as
//! JSON-RPC 2.0, every tool call goes through `mneme_api`, and the session file
//! is re-read before each call so authorization changes take effect without a
//! restart. Protocol errors are answered; they never end the session.

use std::io::{BufRead, Read, Write};

mod codemode;
mod context;
mod domain;
mod epistemicmcp;
mod pinned;
mod reasoning;
mod repl;
mod typed;

/// Shared state for one long-lived MCP server.
struct Server<'a> {
    session: &'a std::path::Path,
    cache: &'a mneme_store::SharedRecordCache,
    semantic: Option<&'a mneme_recall::semantic::SemanticRequest>,
    diagnostics: &'a DiagnosticOutput,
    discovery_mode: codemode::DiscoveryMode,
    tracer: Option<&'a mneme_cli::mcptrace::TraceLogger>,
    /// The publication fence of the result being answered, held by the
    /// transport until its frame is written; a fence whose frame was
    /// abandoned is put back and held until the serve loop has ended.
    fence: std::cell::RefCell<Option<pinned::Fence>>,
}

/// One validated request envelope removed from its raw line.
struct Envelope<'a> {
    id: serde_json::Value,
    method: &'a str,
    params: Option<&'a serde_json::Value>,
}

/// Selected tool and the original bytes used to decode its arguments.
#[derive(Clone, Copy)]
struct ToolCall<'a> {
    raw: &'a str,
    name: &'a str,
    /// The JSON-RPC request id the result is answered under.
    id: &'a serde_json::Value,
}

/// One line read from MCP stdin.
// Each line admission result decides how framing continues or terminates.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum RequestLine<'a> {
    Blank,
    Text(&'a str),
    TooLong,
    InvalidUtf8,
}

/// Largest request line the server will buffer, in bytes.
///
/// A peer that sends more is answered with an error and resynchronised at the
/// next newline; the excess is discarded instead of being held in memory.
pub(crate) const MAX_REQUEST_LINE_BYTES: usize = 1_048_576;

/// Milliseconds on the monotonic clock a fenced response frame may take to
/// reach a reader before it is abandoned and the session ends.
const FENCED_WRITE_MS: u32 = 2_000;
/// Readiness wakeups a fenced frame may take without sending a byte, on top
/// of one pass per byte, before it is abandoned even within its deadline.
const MAX_FENCED_WAKEUPS: usize = 65_536;
const NANOS_PER_MILLISECOND: i128 = 1_000_000;
const NANOS_PER_SECOND: i128 = 1_000_000_000;

/// Transport policy: the longest serialized JSON-RPC request id answered
/// under its own id. A longer id is refused with an invalid-request error
/// under the null id, so every response line, including the minimal error
/// line of a bounded tool, fits the smallest `max_output_bytes` any bounded
/// tool accepts.
const MAX_RESPONSE_ID_BYTES: u64 = 256;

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
        crate::AgentCmd::AuditWarrant(_) => None,
    };
    let semantic = path.map(crate::modelconfig::load).transpose()?;
    match command {
        crate::AgentCmd::Execute { session, input, .. } => {
            execute(&session, input.as_deref(), semantic.as_ref())
        }
        crate::AgentCmd::Capabilities { session, .. } => capabilities(&session, semantic.as_ref()),
        crate::AgentCmd::AuditWarrant(args) => {
            crate::memorycmd::epistemiccal::run_audit_warrant(args)
        }
        crate::AgentCmd::Mcp {
            session,
            code_mode,
            full_catalog,
            trace_log,
            trace_harness,
            trace_redact_scopes,
            ..
        } => {
            let cli_override = if full_catalog {
                Some(codemode::DiscoveryMode::FullCatalog)
            } else if code_mode {
                Some(codemode::DiscoveryMode::CodeMode)
            } else {
                None
            };
            let discovery_mode =
                codemode::resolve_mode(cli_override, std::env::var_os(codemode::ENV_VAR))?;
            mcp(
                &session,
                semantic.as_ref(),
                discovery_mode,
                trace_log.as_deref(),
                trace_harness.as_deref(),
                if trace_redact_scopes {
                    Some(mneme_cli::mcptrace::ScopeLabelPolicy::AlwaysHash)
                } else {
                    None
                },
            )
        }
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
    let diagnostics = DiagnosticOutput::new();
    let Some(command) = decode_command(&text, &diagnostics)? else {
        return diagnostics.finish(Ok(std::process::ExitCode::from(2)));
    };
    let response = service.execute(&command);
    print_value(&response.value)?;
    let code = if response.ok {
        std::process::ExitCode::SUCCESS
    } else {
        report_error_document(&response.value, &diagnostics);
        std::process::ExitCode::from(2)
    };
    diagnostics.finish(Ok(code))
}

/// Decode one agent command, reporting a decode failure on stderr and stdout.
///
/// A refused document is not a command: the caller exits with status 2 after
/// the error document has been written, without executing anything.
fn decode_command(
    text: &str,
    diagnostics: &DiagnosticOutput,
) -> Result<Option<mneme_api::ApiCommand>, crate::CliError> {
    match mneme_api::decode(text) {
        Ok(command) => Ok(Some(command)),
        Err(error) => {
            diagnostics.line(format_args!("error: {}", crate::api_error_text(&error)));
            print_value(&mneme_api::error_document(error.code, &error.message))?;
            Ok(None)
        }
    }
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
    discovery_mode: codemode::DiscoveryMode,
    trace_log: Option<&std::path::Path>,
    trace_harness: Option<&str>,
    trace_scope_policy: Option<mneme_cli::mcptrace::ScopeLabelPolicy>,
) -> Result<std::process::ExitCode, crate::CliError> {
    // The session must load once before serving, so a broken configuration is
    // an error at startup rather than a stream of failed calls.
    let loaded = mneme_api::LocalSession::load(session).map_err(api_error)?;
    // One cache for the lifetime of the server: a verified-record fact stays
    // verified across calls, so a long conversation does not re-verify the
    // same records in every per-call service.
    let cache = mneme_store::SharedRecordCache::new();
    let diagnostics = DiagnosticOutput::new();
    let tracer = open_tracer(
        session,
        trace_log,
        trace_harness,
        trace_scope_policy,
        &diagnostics,
    );
    recover_at_startup(&loaded.workspace_root, &cache, &diagnostics);
    // Every call re-reads the session document at this same path.
    let outcome = serve_loop(&Server {
        session,
        cache: &cache,
        semantic,
        diagnostics: &diagnostics,
        discovery_mode,
        tracer: tracer.as_ref(),
        fence: std::cell::RefCell::new(None),
    });
    diagnostics.finish(outcome)
}

fn open_tracer(
    session: &std::path::Path,
    trace_log: Option<&std::path::Path>,
    trace_harness: Option<&str>,
    trace_scope_policy: Option<mneme_cli::mcptrace::ScopeLabelPolicy>,
    diagnostics: &DiagnosticOutput,
) -> Option<mneme_cli::mcptrace::TraceLogger> {
    let seed = session.display().to_string();
    let config = mneme_cli::mcptrace::config_from_cli_and_env(
        trace_log,
        trace_harness,
        trace_scope_policy,
        mneme_eval::fleettrace::TraceTransport::Stdio,
        &seed,
        std::env::var_os,
    )?;
    match mneme_cli::mcptrace::TraceLogger::open(config) {
        Ok(logger) => Some(logger),
        Err(error) => {
            diagnostics.line(format_args!("MCP: trace logger disabled: {error}"));
            None
        }
    }
}

/// D5: a long-lived process recovers at startup and reports a failure without
/// aborting read-only use.
fn recover_at_startup(
    root: &std::path::Path,
    cache: &mneme_store::SharedRecordCache,
    diagnostics: &DiagnosticOutput,
) {
    let mut workspace = match recovery_workspace(root, cache) {
        Ok(workspace) => workspace,
        Err(error) => {
            diagnostics.line(format_args!("MCP: recovery unavailable: {error}"));
            return;
        }
    };
    match workspace.recover() {
        Ok(recovery) => report_recovery(&recovery, diagnostics),
        Err(error) => diagnostics.line(format_args!("MCP: recovery failed: {error}")),
    }
}

fn report_recovery(recovery: &mneme_store::RecoveryReport, diagnostics: &DiagnosticOutput) {
    if has_recovery_removals(recovery) {
        diagnostics.line(format_args!(
            "MCP: recovery removed {} staged file(s), {} orphan blob(s) and {} working temporary file(s)",
            recovery.staged_files_removed,
            recovery.orphan_blobs_removed,
            recovery.working_temporaries_removed
        ));
    }
    report_recovery_publications(recovery, diagnostics);
}

fn has_recovery_removals(recovery: &mneme_store::RecoveryReport) -> bool {
    recovery.staged_files_removed != 0
        || recovery.orphan_blobs_removed != 0
        || recovery.working_temporaries_removed != 0
}

fn report_recovery_publications(
    recovery: &mneme_store::RecoveryReport,
    diagnostics: &DiagnosticOutput,
) {
    // An interrupted publication intent is completed by recovery; the
    // operator sees which path was settled and how.
    for publication in &recovery.publications {
        diagnostics.line(format_args!(
            "MCP: recovery settled publication {} as {}",
            publication.path,
            publication.state.as_str()
        ));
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

/// Stderr failure does not interrupt protocol output. Report it at session exit.
struct DiagnosticOutput {
    failure: std::cell::OnceCell<std::io::Error>,
}

impl DiagnosticOutput {
    const fn new() -> Self {
        Self {
            failure: std::cell::OnceCell::new(),
        }
    }

    fn line(&self, text: std::fmt::Arguments<'_>) {
        self.line_to(&mut std::io::stderr().lock(), text);
    }

    fn line_to(&self, output: &mut impl Write, text: std::fmt::Arguments<'_>) {
        if self.failure.get().is_none()
            && let Err(error) = writeln!(output, "{text}")
        {
            self.failure.get_or_init(|| error);
        }
    }

    fn finish(
        self,
        outcome: Result<std::process::ExitCode, crate::CliError>,
    ) -> Result<std::process::ExitCode, crate::CliError> {
        let Some(error) = self.failure.into_inner() else {
            return outcome;
        };
        outcome.and_then(|_| {
            Err(crate::CliError::Message(format!(
                "cannot write agent diagnostics: {error}"
            )))
        })
    }
}

#[cfg(test)]
#[test]
fn diagnostic_delivery_failure_is_reported_at_exit() -> std::io::Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    let mut unavailable = std::fs::File::open(file.path())?;
    let output = DiagnosticOutput::new();
    output.line_to(&mut unavailable, format_args!("first diagnostic"));
    let mut later = Vec::new();
    output.line_to(&mut later, format_args!("second diagnostic"));
    assert!(later.is_empty());
    assert!(matches!(
        output.finish(Ok(std::process::ExitCode::SUCCESS)),
        Err(crate::CliError::Message(message)) if message.starts_with("cannot write agent diagnostics:")
    ));
    Ok(())
}

/// Read request lines and answer them until stdin closes.
fn serve_loop(server: &Server<'_>) -> Result<std::process::ExitCode, crate::CliError> {
    let stdin = std::io::stdin();
    let mut input = std::io::BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    let mut repl_registry = repl::Registry::default();
    let mut buffer = Vec::new();
    loop {
        let Some(line) = read_request_line(&mut input, &mut buffer)? else {
            return Ok(std::process::ExitCode::SUCCESS);
        };
        answer_line(server, &mut repl_registry, &mut output, line)?;
    }
}

fn read_request_line<'a, B: BufRead>(
    input: &mut B,
    buffer: &'a mut Vec<u8>,
) -> Result<Option<RequestLine<'a>>, crate::CliError> {
    let read = read_bounded_line(input, buffer)?;
    if read == 0 {
        return Ok(None);
    }
    classify_request_line(input, buffer)
}

/// Read one line while holding at most `MAX_REQUEST_LINE_BYTES` plus one byte.
fn read_bounded_line<B: BufRead>(
    input: &mut B,
    buffer: &mut Vec<u8>,
) -> Result<usize, crate::CliError> {
    buffer.clear();
    input
        .by_ref()
        .take(MAX_REQUEST_LINE_BYTES as u64 + 1)
        .read_until(b'\n', buffer)
        .map_err(|error| crate::CliError::Message(format!("MCP stdin: {error}")))
}

/// Classify one non-empty buffered line, discarding the rest of an over-long one.
fn classify_request_line<'a, B: BufRead>(
    input: &mut B,
    buffer: &'a [u8],
) -> Result<Option<RequestLine<'a>>, crate::CliError> {
    if buffer.len() > MAX_REQUEST_LINE_BYTES {
        discard_over_long_remainder(input, buffer)?;
        return Ok(Some(RequestLine::TooLong));
    }
    Ok(Some(match line_text(buffer) {
        Ok(None) => RequestLine::Blank,
        Ok(Some(text)) => RequestLine::Text(text),
        Err(()) => RequestLine::InvalidUtf8,
    }))
}

/// The over-long line is not parsed and not buffered whole: the remainder is
/// discarded up to the next newline.
fn discard_over_long_remainder<B: BufRead>(
    input: &mut B,
    buffer: &[u8],
) -> Result<(), crate::CliError> {
    if buffer.last() != Some(&b'\n') {
        discard_line(input)?;
    }
    Ok(())
}

fn answer_line<W: Write + std::os::fd::AsFd>(
    server: &Server<'_>,
    repl_registry: &mut repl::Registry,
    output: &mut W,
    line: RequestLine<'_>,
) -> Result<(), crate::CliError> {
    match line {
        RequestLine::Blank => Ok(()),
        RequestLine::Text(text) => {
            // Nothing buffered is ever flushed under a fence: the buffered
            // writer is drained before the call that may take one runs.
            flush_output(output)?;
            let trace_start = server
                .tracer
                .map(|_| mneme_cli::mcptrace::monotonic_nanos());
            let answer = respond(server, repl_registry, text);
            // A fenced result keeps the shared commit lock until its bytes are
            // written, so no erasure barrier can commit before a result
            // computed under the old custody reaches the peer; its write is
            // deadline-bounded, so a stalled reader cannot hold the lock. An
            // abandoned frame ends the session, and its fence is released only
            // once the serve loop has returned, so no partial frame resumes.
            let fence = server.fence.take();
            let delivery = match (answer.as_ref(), fence) {
                (Some(frame), Some(fence)) => deliver_fenced(server, output, frame, fence),
                (Some(frame), None) => write_frame(output, frame),
                (None, _) => Ok(()),
            };
            // Trace strictly after the response is delivered and any fence is dropped.
            if let (Some(tracer), Some(start)) = (server.tracer, trace_start) {
                let elapsed = mneme_cli::mcptrace::elapsed_us(start);
                let parsed_req = serde_json::from_str::<serde_json::Value>(text).ok();
                tracer.record_exchange(parsed_req.as_ref(), answer.as_ref(), None, elapsed);
            }
            delivery
        }
        RequestLine::TooLong => write_frame(
            output,
            &error_frame(
                serde_json::Value::Null,
                INVALID_REQUEST,
                "request line exceeds the maximum length",
            ),
        ),
        RequestLine::InvalidUtf8 => write_frame(
            output,
            &error_frame(serde_json::Value::Null, PARSE_ERROR, "parse error"),
        ),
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
    server: &Server<'_>,
    repl_registry: &mut repl::Registry,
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
    server.handle_message(repl_registry, text, &message)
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

fn request_object(
    message: &serde_json::Value,
) -> Result<&serde_json::Map<String, serde_json::Value>, (serde_json::Value, i64, &'static str)> {
    message.as_object().ok_or_else(|| {
        let detail = if message.is_array() {
            "batch requests are not supported"
        } else {
            "request must be a JSON object"
        };
        (serde_json::Value::Null, INVALID_REQUEST, detail)
    })
}

fn request_id(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<Option<serde_json::Value>, (serde_json::Value, i64, &'static str)> {
    let Some(id) = object.get("id").cloned() else {
        // A request without an id is a notification and is never executed here.
        return Ok(None);
    };
    if !matches!(
        &id,
        serde_json::Value::String(_) | serde_json::Value::Number(_) | serde_json::Value::Null
    ) {
        return Err((
            serde_json::Value::Null,
            INVALID_REQUEST,
            "id must be a string, number or null",
        ));
    }
    let id_bytes = serde_json::to_string(&id)
        .ok()
        .and_then(|text| u64::try_from(text.len()).ok());
    if id_bytes.is_none_or(|bytes| bytes > MAX_RESPONSE_ID_BYTES) {
        return Err((
            serde_json::Value::Null,
            INVALID_REQUEST,
            "id must serialize to at most 256 bytes",
        ));
    }
    debug_assert!(id_bytes.is_some_and(|bytes| bytes <= MAX_RESPONSE_ID_BYTES));
    debug_assert!(!id.is_object());
    debug_assert!(!id.is_array());
    Ok(Some(id))
}

fn request_envelope(
    message: &serde_json::Value,
) -> Result<Option<Envelope<'_>>, (serde_json::Value, i64, &'static str)> {
    let object = request_object(message)?;
    check_jsonrpc_version(object)?;
    let Some(id) = request_id(object)? else {
        return Ok(None);
    };
    let method = request_method(object, &id)?;
    Ok(Some(Envelope {
        id,
        method,
        params: object.get("params"),
    }))
}

fn check_jsonrpc_version(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), (serde_json::Value, i64, &'static str)> {
    if object.get("jsonrpc").and_then(serde_json::Value::as_str) != Some("2.0") {
        return Err((
            serde_json::Value::Null,
            INVALID_REQUEST,
            "jsonrpc must be \"2.0\"",
        ));
    }
    Ok(())
}

fn request_method<'a>(
    object: &'a serde_json::Map<String, serde_json::Value>,
    id: &serde_json::Value,
) -> Result<&'a str, (serde_json::Value, i64, &'static str)> {
    object
        .get("method")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| (id.clone(), INVALID_REQUEST, "method must be a string"))
}

impl Server<'_> {
    /// Validate one message and answer it.
    fn handle_message(
        &self,
        repl_registry: &mut repl::Registry,
        raw: &str,
        message: &serde_json::Value,
    ) -> Option<serde_json::Value> {
        let envelope = match request_envelope(message) {
            Ok(Some(envelope)) => envelope,
            Ok(None) => return None,
            Err((id, code, detail)) => return Some(error_frame(id, code, detail)),
        };
        Some(self.answer(&envelope, repl_registry, raw))
    }

    fn answer(
        &self,
        envelope: &Envelope<'_>,
        repl_registry: &mut repl::Registry,
        raw: &str,
    ) -> serde_json::Value {
        if envelope.method.starts_with("notifications/") {
            // Notification methods carry no id; a client that supplies one is
            // still answered rather than left waiting.
            return result_frame(envelope.id.clone(), serde_json::json!({}));
        }
        match self.dispatch(repl_registry, raw, envelope) {
            Ok(result) => result_frame(envelope.id.clone(), result),
            Err((code, message)) => error_frame(envelope.id.clone(), code, message),
        }
    }

    fn dispatch(
        &self,
        repl_registry: &mut repl::Registry,
        raw: &str,
        envelope: &Envelope<'_>,
    ) -> Result<serde_json::Value, (i64, &'static str)> {
        match envelope.method {
            "initialize" => Ok(serde_json::json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "mneme", "version": env!("CARGO_PKG_VERSION") }
            })),
            "ping" => Ok(serde_json::json!({})),
            "tools/list" => {
                let advertised = match self.discovery_mode {
                    codemode::DiscoveryMode::FullCatalog => tools(),
                    codemode::DiscoveryMode::CodeMode => codemode::tools(),
                };
                Ok(serde_json::json!({ "tools": advertised }))
            }
            "tools/call" => self.call_tool(repl_registry, raw, envelope),
            "shutdown" => Ok(serde_json::Value::Null),
            _ => Err((METHOD_NOT_FOUND, "method not found")),
        }
    }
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

impl Server<'_> {
    /// Answer one `tools/call`.
    fn call_tool(
        &self,
        repl_registry: &mut repl::Registry,
        raw: &str,
        envelope: &Envelope<'_>,
    ) -> Result<serde_json::Value, (i64, &'static str)> {
        let Some(params) = envelope.params.and_then(serde_json::Value::as_object) else {
            return Err((INVALID_PARAMS, "params must be an object"));
        };
        let Some(name) = params.get("name").and_then(serde_json::Value::as_str) else {
            return Err((INVALID_PARAMS, "missing tool name"));
        };
        let tool = ToolCall {
            raw,
            name,
            id: &envelope.id,
        };
        match self.discovery_mode {
            codemode::DiscoveryMode::CodeMode => codemode::call(self, repl_registry, tool, params),
            codemode::DiscoveryMode::FullCatalog => {
                self.call_registered_tool(repl_registry, tool, params)
            }
        }
    }

    fn call_registered_tool(
        &self,
        repl_registry: &mut repl::Registry,
        tool: ToolCall<'_>,
        params: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Value, (i64, &'static str)> {
        match self.special_tool(repl_registry, tool, params) {
            Some(result) => result,
            None => self.builtin_tool(tool, params.get("arguments")),
        }
    }

    fn special_tool(
        &self,
        repl_registry: &mut repl::Registry,
        tool: ToolCall<'_>,
        params: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<Result<serde_json::Value, (i64, &'static str)>> {
        let ToolCall { raw, name, .. } = tool;
        if name == repl::TOOL_NAME {
            return Some(repl::call(self, repl_registry, raw));
        }
        if domain::is_tool(name) {
            return Some(domain::call(self, tool));
        }
        if epistemicmcp::is_tool(name) {
            return Some(epistemicmcp::call(self, tool));
        }
        if name == "mneme_direction_context" {
            return Some(crate::directioncmd::mcp(self.session, self.cache, raw));
        }
        if name == "mneme_image" {
            return Some(image_tool(self, params.get("arguments")));
        }
        if typed::is_tool(name) {
            return Some(typed::call(self, tool));
        }
        None
    }

    fn builtin_tool(
        &self,
        tool: ToolCall<'_>,
        arguments: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, (i64, &'static str)> {
        match tool.name {
            "mneme_capabilities" => {
                let request_id = "mcp-capabilities".to_owned();
                let command = mneme_api::ApiCommand::Capabilities { request_id };
                encode_tool_response(self.execute(&command)?, self.diagnostics)
            }
            "mneme_command" => self.command_tool(tool.raw, arguments),
            _ => Err((INVALID_PARAMS, "unknown tool")),
        }
    }

    fn command_tool(
        &self,
        raw: &str,
        arguments: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, (i64, &'static str)> {
        let document = document_text(raw, arguments)?;
        match mneme_api::decode(&document) {
            Ok(command) => encode_tool_response(self.execute(&command)?, self.diagnostics),
            Err(error) => tool_error_document(error, self.diagnostics),
        }
    }

    fn execute(
        &self,
        command: &mneme_api::ApiCommand,
    ) -> Result<mneme_api::CallResponse, (i64, &'static str)> {
        Ok(service(self.session, self.cache, self.semantic)?.execute(command))
    }
}

fn encode_tool_response(
    response: mneme_api::CallResponse,
    diagnostics: &DiagnosticOutput,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let document = mneme_core::encode_document(&response.value);
    let text =
        serde_json::to_string(&document).map_err(|_| (INTERNAL_ERROR, "cannot encode result"))?;
    if !response.ok {
        report_error_document(&response.value, diagnostics);
    }
    Ok(tool_result(&text, !response.ok))
}

fn tool_error_document(
    error: mneme_api::ApiError,
    diagnostics: &DiagnosticOutput,
) -> Result<serde_json::Value, (i64, &'static str)> {
    diagnostics.line(format_args!("error: {}", crate::api_error_text(&error)));
    let value = mneme_core::encode_document(&mneme_api::error_document(error.code, &error.message));
    let text =
        serde_json::to_string(&value).map_err(|_| (INTERNAL_ERROR, "cannot encode result"))?;
    Ok(tool_result(&text, true))
}

fn structured_tool_error(
    error: mneme_api::ApiError,
    diagnostics: &DiagnosticOutput,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let value = mneme_api::error_document_for(&error);
    report_error_document(&value, diagnostics);
    let text = serde_json::to_string(&mneme_core::encode_document(&value))
        .map_err(|_| (INTERNAL_ERROR, "cannot encode error result"))?;
    Ok(tool_result(&text, true))
}

/// Report the error members of one result document on stderr.
///
/// Protocol stdout stays machine-readable; an operator reading stderr still
/// gets the error class and every field diagnostic the request produced.
fn report_error_document(value: &mneme_core::Value, output: &DiagnosticOutput) {
    let Some(fields) = error_fields(value) else {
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
    output.line(format_args!("error: {code}: {message}"));
    report_field_diagnostics(fields, output);
}

fn error_fields(
    value: &mneme_core::Value,
) -> Option<&std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>> {
    let entries = value.as_dictionary()?;
    entries
        .get(&mneme_core::Value::symbol("error"))?
        .as_dictionary()
}

fn report_field_diagnostics(
    fields: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    output: &DiagnosticOutput,
) {
    let Some(diagnostics) = fields
        .get(&mneme_core::Value::symbol("diagnostics"))
        .and_then(mneme_core::Value::as_sequence)
    else {
        return;
    };
    for diagnostic in diagnostics {
        if let Some(text) = diagnostic.as_string() {
            output.line(format_args!("  {text}"));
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
    let rendered = render_frame(frame)?;
    match output.write_all(&rendered).and_then(|()| output.flush()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
            Err(crate::CliError::ClosedPipe)
        }
        Err(error) => Err(crate::CliError::Message(format!("MCP stdout: {error}"))),
    }
}

fn render_frame(frame: &serde_json::Value) -> Result<Vec<u8>, crate::CliError> {
    let mut rendered =
        serde_json::to_vec(frame).map_err(|error| crate::CliError::Message(error.to_string()))?;
    rendered.push(b'\n');
    Ok(rendered)
}

/// Drain the buffered writer, outside any fence.
fn flush_output<W: Write>(output: &mut W) -> Result<(), crate::CliError> {
    match output.flush() {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {
            Err(crate::CliError::ClosedPipe)
        }
        Err(error) => Err(crate::CliError::Message(format!("MCP stdout: {error}"))),
    }
}

/// Deliver one fenced frame while its fence is held.
///
/// An endpoint that cannot take a bounded write is refused before any byte
/// is written, so its fence is dropped before the refusal is reported. A
/// frame abandoned part-way keeps its fence until the session has ended.
fn deliver_fenced<W: std::os::fd::AsFd>(
    server: &Server<'_>,
    output: &mut W,
    frame: &serde_json::Value,
    fence: pinned::Fence,
) -> Result<(), crate::CliError> {
    let endpoint = match Endpoint::open(output.as_fd()) {
        Ok(endpoint) => endpoint,
        Err(error) => {
            drop(fence);
            return Err(fenced_error(&error, "refused"));
        }
    };
    match write_fenced(&endpoint, frame) {
        Ok(()) => {
            drop(fence);
            Ok(())
        }
        Err(error) => {
            server.fence.replace(Some(fence));
            Err(error)
        }
    }
}

/// Write one fenced frame with bounded progress.
///
/// The buffered writer was drained before the fence was taken, so no
/// buffered work runs here: the frame goes straight to the transport-owned
/// nonblocking endpoint under one monotonic deadline of `FENCED_WRITE_MS`.
/// If the reader does not take it in time, the unsent bytes are discarded
/// and the error ends the session, so no partial frame is ever resumed.
fn write_fenced(endpoint: &Endpoint<'_>, frame: &serde_json::Value) -> Result<(), crate::CliError> {
    let rendered = render_frame(frame)?;
    write_bounded(endpoint, &rendered, FENCED_WRITE_MS)
        .map_err(|error| fenced_error(&error, "abandoned"))
}

fn fenced_error(error: &std::io::Error, outcome: &str) -> crate::CliError {
    if error.kind() == std::io::ErrorKind::BrokenPipe {
        return crate::CliError::ClosedPipe;
    }
    crate::CliError::Message(format!("MCP stdout: fenced response {outcome}: {error}"))
}

/// A transport-owned nonblocking route to the inherited stdout descriptor.
/// Neither route changes the file status flags of the open file description
/// stdout shares with its parent and every duplicate of it.
// Each route decides how a byte reaches the peer, so every match on it is
// meant to be exhaustive.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Endpoint<'fd> {
    /// A socket: every send carries `MSG_DONTWAIT`.
    Socket(std::os::fd::BorrowedFd<'fd>),
    /// A pipe or FIFO, reopened through `/proc/self/fd` as a private open
    /// file description with `O_NONBLOCK` set; it is closed on drop.
    Pipe(std::os::fd::OwnedFd),
}

impl<'fd> Endpoint<'fd> {
    /// The nonblocking route to `fd`, or `Unsupported` for any endpoint (a
    /// regular file, a terminal or another device) for which a private
    /// nonblocking write cannot be guaranteed.
    fn open(fd: std::os::fd::BorrowedFd<'fd>) -> std::io::Result<Self> {
        let stat = rustix::fs::fstat(fd)?;
        match rustix::fs::FileType::from_raw_mode(stat.st_mode) {
            rustix::fs::FileType::Socket => Ok(Endpoint::Socket(fd)),
            rustix::fs::FileType::Fifo => {
                let path = format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&fd));
                let flags = rustix::fs::OFlags::WRONLY
                    | rustix::fs::OFlags::NONBLOCK
                    | rustix::fs::OFlags::CLOEXEC
                    | rustix::fs::OFlags::NOCTTY;
                // A FIFO without a reader refuses a nonblocking writer.
                let private =
                    rustix::fs::open(path, flags, rustix::fs::Mode::empty()).map_err(|errno| {
                        match errno {
                            rustix::io::Errno::NXIO => std::io::ErrorKind::BrokenPipe.into(),
                            other => std::io::Error::from(other),
                        }
                    })?;
                let reopened = rustix::fs::fstat(&private)?;
                if (reopened.st_dev, reopened.st_ino) != (stat.st_dev, stat.st_ino) {
                    return Err(std::io::Error::other(
                        "stdout changed while it was reopened",
                    ));
                }
                debug_assert_eq!(
                    (reopened.st_dev, reopened.st_ino),
                    (stat.st_dev, stat.st_ino)
                );
                // The same inode as the FIFO stdout names, opened above with
                // `O_NONBLOCK` on this private description alone.
                debug_assert_eq!(
                    rustix::fs::FileType::from_raw_mode(reopened.st_mode),
                    rustix::fs::FileType::Fifo
                );
                Ok(Endpoint::Pipe(private))
            }
            rustix::fs::FileType::RegularFile
            | rustix::fs::FileType::Directory
            | rustix::fs::FileType::Symlink
            | rustix::fs::FileType::CharacterDevice
            | rustix::fs::FileType::BlockDevice
            | rustix::fs::FileType::Unknown => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "stdout is neither a pipe nor a socket, so a bounded write cannot be guaranteed",
            )),
        }
    }

    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        match self {
            Endpoint::Socket(fd) => *fd,
            Endpoint::Pipe(fd) => std::os::fd::AsFd::as_fd(fd),
        }
    }

    /// One nonblocking write attempt.
    fn write(&self, bytes: &[u8]) -> rustix::io::Result<usize> {
        match self {
            Endpoint::Socket(fd) => rustix::net::send(
                fd,
                bytes,
                rustix::net::SendFlags::DONTWAIT | rustix::net::SendFlags::NOSIGNAL,
            ),
            Endpoint::Pipe(fd) => rustix::io::write(fd, bytes),
        }
    }
}

/// Write all of `bytes` to `endpoint` without blocking, waiting for
/// writability with `poll` whenever it is full, and fail with `TimedOut`
/// once `milliseconds` have passed on the monotonic clock.
fn write_bounded(endpoint: &Endpoint<'_>, bytes: &[u8], milliseconds: u32) -> std::io::Result<()> {
    let deadline = monotonic_nanos()
        .saturating_add(i128::from(milliseconds).saturating_mul(NANOS_PER_MILLISECOND));
    write_until(endpoint, bytes, deadline)
}

/// Write `bytes` to `endpoint` before `deadline` (monotonic nanoseconds).
/// The deadline is checked before every write and the time left recomputed
/// immediately before every wait, so slow progress, interrupted calls and
/// late wakeups all spend the one deadline.
fn write_until(endpoint: &Endpoint<'_>, bytes: &[u8], deadline: i128) -> std::io::Result<()> {
    let mut sent = 0usize;
    // Every pass sends at least one byte or spends one readiness wakeup.
    for _ in 0..bytes.len().saturating_add(MAX_FENCED_WAKEUPS) {
        let Some(rest) = bytes.get(sent..).filter(|rest| !rest.is_empty()) else {
            return Ok(());
        };
        if time_left(deadline).is_none() {
            break;
        }
        match endpoint.write(rest) {
            Ok(count) => {
                debug_assert!(count <= rest.len());
                sent = sent.saturating_add(count);
            }
            Err(rustix::io::Errno::AGAIN) => wait_writable(endpoint.as_fd(), deadline)?,
            Err(rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
    debug_assert!(sent <= bytes.len());
    if sent == bytes.len() {
        return Ok(());
    }
    Err(stalled())
}

fn stalled() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::TimedOut,
        "the reader stopped draining the response",
    )
}

/// Wait until `fd` is writable or `deadline` (monotonic nanoseconds) has
/// passed. The time left is computed immediately before `poll`, and an
/// expired deadline fails without waiting; an interrupted wait returns so
/// the caller checks the deadline again.
fn wait_writable(fd: std::os::fd::BorrowedFd<'_>, deadline: i128) -> std::io::Result<()> {
    let Some(remaining) = time_left(deadline) else {
        return Err(stalled());
    };
    let mut ready = [rustix::event::PollFd::new(
        &fd,
        rustix::event::PollFlags::OUT,
    )];
    match rustix::event::poll(&mut ready, Some(&remaining)) {
        Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

/// The monotonic clock in nanoseconds.
fn monotonic_nanos() -> i128 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    i128::from(now.tv_sec)
        .saturating_mul(NANOS_PER_SECOND)
        .saturating_add(i128::from(now.tv_nsec))
}

/// The time left before `deadline`, or `None` once it has passed.
fn time_left(deadline: i128) -> Option<rustix::time::Timespec> {
    let left = deadline.saturating_sub(monotonic_nanos());
    if left <= 0 {
        return None;
    }
    Some(rustix::time::Timespec {
        tv_sec: left.checked_div(NANOS_PER_SECOND)?.try_into().ok()?,
        tv_nsec: left.checked_rem(NANOS_PER_SECOND)?.try_into().ok()?,
    })
}

#[cfg(test)]
#[test]
fn fenced_write_gives_up_on_a_reader_that_never_drains() -> std::io::Result<()> {
    let (reader, writer) = std::io::pipe()?;
    // Far more than any pipe buffer holds, with nobody reading.
    let frame = vec![b'x'; 4 * 1_048_576];
    let started = std::time::Instant::now();
    let endpoint = Endpoint::open(std::os::fd::AsFd::as_fd(&writer))?;
    let stalled = write_bounded(&endpoint, &frame, 20);
    let elapsed = started.elapsed();
    assert_eq!(
        stalled.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::TimedOut)
    );
    // One monotonic deadline, not a count of nominal sleeps, bounds the wait.
    assert!(elapsed < std::time::Duration::from_secs(1), "{elapsed:?}");
    drop(reader);
    Ok(())
}

/// M2: a fenced write to a pipe goes through a private open file
/// description, so the inherited write end never has `O_NONBLOCK` set, not
/// even while the write is stalled. The observer starts only once the
/// private endpoint is open, samples the inherited descriptor throughout
/// the stalled write, and finishes its last sample before the endpoint is
/// closed, so at least one sample always overlaps the live endpoint.
#[cfg(test)]
#[test]
fn fenced_pipe_write_never_sets_nonblocking_on_stdout() -> std::io::Result<()> {
    let (reader, writer) = std::io::pipe()?;
    let frame = vec![b'x'; 4 * 1_048_576];
    let written = std::sync::atomic::AtomicBool::new(false);
    let barrier = std::sync::Barrier::new(2);
    let is_nonblocking = || {
        rustix::fs::fcntl_getfl(&writer)
            .map(|flags| flags.contains(rustix::fs::OFlags::NONBLOCK))
            .unwrap_or(true)
    };
    let (stalled, (samples, is_seen)) = std::thread::scope(|scope| {
        let observer = scope.spawn(|| {
            // Rendezvous one: the private endpoint is open.
            barrier.wait();
            let mut samples = 0_u64;
            let mut is_seen = false;
            loop {
                is_seen |= is_nonblocking();
                samples = samples.saturating_add(1);
                if written.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
            }
            // Rendezvous two: every sample was taken before the endpoint
            // closes.
            barrier.wait();
            (samples, is_seen)
        });
        let endpoint = Endpoint::open(std::os::fd::AsFd::as_fd(&writer));
        barrier.wait();
        let stalled = match &endpoint {
            Ok(endpoint) => write_bounded(endpoint, &frame, 50).err(),
            Err(error) => Some(std::io::Error::from(error.kind())),
        };
        written.store(true, std::sync::atomic::Ordering::Release);
        barrier.wait();
        drop(endpoint);
        (stalled, observer.join().unwrap_or((0, true)))
    });
    assert_eq!(
        stalled.map(|error| error.kind()),
        Some(std::io::ErrorKind::TimedOut)
    );
    assert!(samples >= 1, "the observer never sampled the live endpoint");
    assert!(!is_seen, "stdout was made nonblocking during the write");
    assert!(!is_nonblocking());
    drop(reader);
    Ok(())
}

/// M2: a socket is written with per-call `MSG_DONTWAIT`, leaving its flags
/// alone; an endpoint with no private nonblocking route is refused before
/// anything is written.
#[cfg(test)]
#[test]
fn fenced_writes_use_sockets_as_they_are_and_refuse_regular_files() -> std::io::Result<()> {
    let (writer, reader) = std::os::unix::net::UnixStream::pair()?;
    let frame = vec![b'x'; 4 * 1_048_576];
    let endpoint = Endpoint::open(std::os::fd::AsFd::as_fd(&writer))?;
    let stalled = write_bounded(&endpoint, &frame, 20);
    assert_eq!(
        stalled.err().map(|error| error.kind()),
        Some(std::io::ErrorKind::TimedOut)
    );
    let flags = rustix::fs::fcntl_getfl(&writer)?;
    assert!(!flags.contains(rustix::fs::OFlags::NONBLOCK));
    drop(reader);
    let file = tempfile::tempfile()?;
    let refused = Endpoint::open(std::os::fd::AsFd::as_fd(&file)).err();
    assert_eq!(
        refused.map(|error| error.kind()),
        Some(std::io::ErrorKind::Unsupported)
    );
    Ok(())
}

type JsonDictionary = std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>;

struct ImageArguments<'a> {
    scope: &'a str,
    target: &'a str,
    revision: Option<&'a serde_json::Value>,
}

struct ImageResult<'a> {
    fields: &'a JsonDictionary,
    data: &'a JsonDictionary,
    bytes: &'a [u8],
    media_type: &'a str,
}

fn image_tool(
    server: &Server<'_>,
    arguments: Option<&serde_json::Value>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let arguments = parse_image_arguments(arguments)?;
    let pin = mneme_doc::images::parse_target(arguments.target)
        .map_err(|_| (INVALID_PARAMS, "invalid pinned image target"))?;
    let revision = parse_image_revision(arguments.revision)?;
    let command = mneme_api::ApiCommand::ImageRead {
        request_id: "mcp-image".to_owned(),
        scope: crate::parse_scope_id(arguments.scope)
            .map_err(|_| (INVALID_PARAMS, "invalid image scope"))?,
        source: pin.source,
        source_revision: pin.revision,
        revision,
    };
    image_content(server.execute(&command)?, server.diagnostics)
}

fn parse_image_arguments(
    arguments: Option<&serde_json::Value>,
) -> Result<ImageArguments<'_>, (i64, &'static str)> {
    let arguments = image_argument_map(arguments)?;
    check_image_argument_names(arguments)?;
    let scope = arguments
        .get("scope")
        .and_then(serde_json::Value::as_str)
        .ok_or((INVALID_PARAMS, "image scope is required"))?;
    let target = arguments
        .get("target")
        .and_then(serde_json::Value::as_str)
        .ok_or((INVALID_PARAMS, "image target is required"))?;
    Ok(ImageArguments {
        scope,
        target,
        revision: arguments.get("revision"),
    })
}

fn image_argument_map(
    arguments: Option<&serde_json::Value>,
) -> Result<&serde_json::Map<String, serde_json::Value>, (i64, &'static str)> {
    arguments
        .and_then(serde_json::Value::as_object)
        .ok_or((INVALID_PARAMS, "image arguments must be an object"))
}

fn check_image_argument_names(
    arguments: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), (i64, &'static str)> {
    if arguments
        .keys()
        .any(|key| !["scope", "target", "revision"].contains(&key.as_str()))
    {
        return Err((INVALID_PARAMS, "unknown image argument"));
    }
    Ok(())
}

fn parse_image_revision(
    value: Option<&serde_json::Value>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, (i64, &'static str)> {
    let Some(value) = value else {
        return Ok(None);
    };
    let text = value
        .as_str()
        .ok_or((INVALID_PARAMS, "revision must be text"))?;
    mneme_core::WorkspaceRevisionId::from_hex(text)
        .map(Some)
        .map_err(|_| (INVALID_PARAMS, "invalid workspace revision"))
}

fn image_content(
    response: mneme_api::CallResponse,
    diagnostics: &DiagnosticOutput,
) -> Result<serde_json::Value, (i64, &'static str)> {
    if !response.ok {
        return image_refusal(&response.value, diagnostics);
    }
    let image = image_result(&response.value)?;
    let metadata = image_metadata(image.fields, image.data);
    let text = serde_json::to_string(&mneme_core::encode_document(&metadata))
        .map_err(|_| (INTERNAL_ERROR, "cannot encode image metadata"))?;
    Ok(serde_json::json!({
        "content": [
            { "type": "text", "text": text },
            { "type": "image", "mimeType": image.media_type, "data": mneme_core::base64::encode(image.bytes) }
        ],
        "isError": false
    }))
}

fn image_refusal(
    value: &mneme_core::Value,
    diagnostics: &DiagnosticOutput,
) -> Result<serde_json::Value, (i64, &'static str)> {
    report_error_document(value, diagnostics);
    let text = serde_json::to_string(&mneme_core::encode_document(value))
        .map_err(|_| (INTERNAL_ERROR, "cannot encode image refusal"))?;
    Ok(tool_result(&text, true))
}

fn image_result(value: &mneme_core::Value) -> Result<ImageResult<'_>, (i64, &'static str)> {
    let fields = value
        .as_dictionary()
        .ok_or((INTERNAL_ERROR, "invalid image result"))?;
    let data = image_data(fields)?;
    Ok(ImageResult {
        fields,
        data,
        bytes: image_bytes(data)?,
        media_type: image_media_type(data)?,
    })
}

fn image_data(fields: &JsonDictionary) -> Result<&JsonDictionary, (i64, &'static str)> {
    fields
        .get(&mneme_core::Value::symbol("data"))
        .and_then(mneme_core::Value::as_dictionary)
        .ok_or((INTERNAL_ERROR, "missing image result"))
}

fn image_bytes(data: &JsonDictionary) -> Result<&[u8], (i64, &'static str)> {
    data.get(&mneme_core::Value::symbol("bytes"))
        .and_then(mneme_core::Value::as_bytes)
        .ok_or((INTERNAL_ERROR, "missing image bytes"))
}

fn image_media_type(data: &JsonDictionary) -> Result<&str, (i64, &'static str)> {
    data.get(&mneme_core::Value::symbol("media-type"))
        .and_then(mneme_core::Value::as_string)
        .ok_or((INTERNAL_ERROR, "missing image media type"))
}

fn image_metadata(fields: &JsonDictionary, data: &JsonDictionary) -> mneme_core::Value {
    // The generic command carries bytes in tagged JSON. This convenience tool
    // carries them once as MCP image content, with the same metadata beside it.
    let without_bytes = mneme_core::Value::dictionary(
        data.iter()
            .filter(|(key, _)| !is_symbol_named(key, "bytes"))
            .map(|(key, value)| (key.clone(), value.clone())),
    );
    mneme_core::Value::dictionary(fields.iter().map(|(key, value)| {
        let value = if is_symbol_named(key, "data") {
            without_bytes.clone()
        } else {
            value.clone()
        };
        (key.clone(), value)
    }))
}

fn is_symbol_named(value: &mneme_core::Value, name: &str) -> bool {
    value
        .as_symbol()
        .is_some_and(|symbol| symbol.as_str() == name)
}

fn tool_result(text: &str, is_error: bool) -> serde_json::Value {
    serde_json::json!({
        "content": [{ "type": "text", "text": text }],
        "isError": is_error
    })
}

fn tools() -> Vec<serde_json::Value> {
    let mut tools = vec![
        command_tool_schema(),
        image_tool_schema(),
        capabilities_tool_schema(),
    ];
    tools.extend(typed::tools());
    tools.push(crate::directioncmd::tool());
    tools.push(repl::tool());
    tools.extend(domain::tools());
    tools.extend(epistemicmcp::tools());
    tools
}

fn command_tool_schema() -> serde_json::Value {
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
    })
}

fn image_tool_schema() -> serde_json::Value {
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
    })
}

fn capabilities_tool_schema() -> serde_json::Value {
    serde_json::json!({
        "name": "mneme_capabilities",
        "description": "List the local Mneme API versions, operations, and modes. The typed MCP tool contracts and their versions are listed by tools/list.",
        "inputSchema": { "type": "object", "properties": {} }
    })
}
