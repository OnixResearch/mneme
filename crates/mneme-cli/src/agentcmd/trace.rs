//! Opt-in, content-free MCP operation trace logger (`mneme.mcp-trace.v1`).
//!
//! Activated only when `--trace-log <PATH>` or `MNEME_MCP_TRACE_PATH` is set.
//! Every emitted JSONL line is strictly bounded (`<= 4096` bytes, written in a
//! single `O_APPEND` `write` call) and contains zero private/note/query/error
//! text: only RFC 3339 timestamp, opaque session ID, sanitized harness and
//! operation labels, policy-filtered scope label, record/result counts,
//! monotonic latency, canonical status/error symbol, and validated hex record
//! IDs or content digests.

use std::collections::BTreeSet;
use std::os::fd::AsFd as _;
use std::sync::atomic::{AtomicU64, Ordering};

use mneme_eval::fleettrace::{
    MAX_CITED_IDS, MAX_ERROR_KIND_LEN, MAX_HARNESS_LEN, MAX_OPERATION_LEN, MAX_SCOPE_LEN,
    TRACE_SCHEMA, TraceRecord, TraceStatus, TraceTransport, is_valid_id_or_digest,
};

/// Environment variable activating content-free MCP trace logging.
pub const ENV_TRACE_PATH: &str = "MNEME_MCP_TRACE_PATH";
/// Environment variable naming the calling agent harness (e.g. `omp`, `claude-code`, `codex`).
pub const ENV_TRACE_HARNESS: &str = "MNEME_MCP_HARNESS";
/// Environment variable forcing BLAKE3 hashing of every scope label (`1` or `true`).
pub const ENV_TRACE_REDACT_SCOPES: &str = "MNEME_MCP_TRACE_REDACT_SCOPES";

/// Maximum serialized size of one JSONL trace line including its trailing newline.
/// Fits within POSIX `PIPE_BUF` (4096 bytes) so each single `write` with `O_APPEND`
/// is atomic against concurrent writers on the same host.
pub const MAX_TRACE_LINE_BYTES: u32 = 4_096;

/// Default maximum trace file size before fail-open dropping (64 MiB).
pub const DEFAULT_MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

const NANOS_PER_MICRO: i128 = 1_000;
const NANOS_PER_SECOND: i128 = 1_000_000_000;
const MICROS_PER_MILLI: f64 = 1_000.0;
const SHORT_HASH_HEX_LEN: usize = 16;
const RECORD_ID_BYTES: usize = 16;
const DIGEST_BYTES: usize = 32;
const MAX_WALK_DEPTH: u8 = 8;

/// JSON-RPC 2.0 standard error codes mapped to canonical error_kind symbols.
const JSONRPC_PARSE_ERROR: i64 = -32700;
const JSONRPC_INVALID_REQUEST: i64 = -32600;
const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
const JSONRPC_INVALID_PARAMS: i64 = -32602;
const JSONRPC_INTERNAL_ERROR: i64 = -32603;

/// File permissions for newly created trace logs (`0600`, user read/write only).
const TRACE_FILE_MODE: u32 = 0o600;

/// Policy controlling whether non-sensitive scope labels are emitted verbatim
/// or always replaced with deterministic BLAKE3 hashes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ScopeLabelPolicy {
    /// Emit allowlisted non-sensitive classes (`project:*`, `workspace:*`,
    /// `fleet:*`, `team:*`) when they match the strict ASCII charset; hash
    /// sensitive classes (`private:*`, `user:*`, `personal:*`, `secret:*`) and
    /// any unexpected label as `scope:blake3:<16-hex>`.
    PublicClassOnly,
    /// Always hash every scope label as `scope:blake3:<16-hex>`.
    AlwaysHash,
}

/// Configuration for [`TraceLogger`].
#[derive(Clone, Debug)]
pub struct TraceConfig {
    pub path: std::path::PathBuf,
    pub harness: String,
    pub transport: TraceTransport,
    pub scope_policy: ScopeLabelPolicy,
    pub max_file_bytes: u64,
    pub session_seed: String,
}

/// Resolve an optional [`TraceConfig`] from explicit CLI flags and an
/// environment-variable lookup function.
///
/// Returns `None` when neither `--trace-log` nor `MNEME_MCP_TRACE_PATH` is set.
pub fn config_from_cli_and_env(
    cli_path: Option<&std::path::Path>,
    cli_harness: Option<&str>,
    scope_policy_override: Option<ScopeLabelPolicy>,
    transport: TraceTransport,
    session_seed: &str,
    env: impl Fn(&'static str) -> Option<std::ffi::OsString>,
) -> Option<TraceConfig> {
    let path = match cli_path {
        Some(path) if !path.as_os_str().is_empty() => path.to_path_buf(),
        _ => {
            let value = env(ENV_TRACE_PATH)?;
            if value.is_empty() {
                return None;
            }
            std::path::PathBuf::from(value)
        }
    };
    let harness = cli_harness
        .map(str::to_owned)
        .or_else(|| {
            env(ENV_TRACE_HARNESS)
                .and_then(|value| value.into_string().ok())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| transport.as_str().to_owned());
    let scope_policy = scope_policy_override.unwrap_or_else(|| {
        let env_redact = env(ENV_TRACE_REDACT_SCOPES)
            .and_then(|value| value.into_string().ok())
            .is_some_and(|value| matches!(value.trim(), "1" | "true" | "TRUE" | "yes"));
        if env_redact {
            ScopeLabelPolicy::AlwaysHash
        } else {
            ScopeLabelPolicy::PublicClassOnly
        }
    });
    Some(TraceConfig {
        path,
        harness,
        transport,
        scope_policy,
        max_file_bytes: DEFAULT_MAX_FILE_BYTES,
        session_seed: session_seed.to_owned(),
    })
}

/// Thread-safe, fail-open, content-free JSONL MCP operation trace logger.
pub struct TraceLogger {
    file: std::fs::File,
    session_id: String,
    harness: String,
    transport: TraceTransport,
    scope_policy: ScopeLabelPolicy,
    max_file_bytes: u64,
    written: AtomicU64,
    dropped: AtomicU64,
}

impl TraceLogger {
    /// Open (or create with mode `0600`, refusing symlinks) the JSONL trace file.
    pub fn open(config: TraceConfig) -> Result<Self, String> {
        if let Some(parent) = config.path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "cannot create trace directory {}: {error}",
                    parent.display()
                )
            })?;
        }
        let descriptor = rustix::fs::open(
            &config.path,
            rustix::fs::OFlags::WRONLY
                | rustix::fs::OFlags::CREATE
                | rustix::fs::OFlags::APPEND
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::from_raw_mode(TRACE_FILE_MODE),
        )
        .map_err(|error| format!("cannot open trace log {}: {error}", config.path.display()))?;
        let file = std::fs::File::from(descriptor);
        let metadata = file.metadata().map_err(|error| {
            format!(
                "cannot inspect trace log {}: {error}",
                config.path.display()
            )
        })?;
        if !metadata.file_type().is_file() {
            return Err(format!(
                "trace log {} must be a regular file",
                config.path.display()
            ));
        }

        let start_nanos = monotonic_nanos();
        let seed = format!(
            "{}:{}:{}",
            std::process::id(),
            start_nanos,
            config.session_seed
        );
        let session_id = short_blake3_hex(seed.as_bytes());
        let harness = sanitize_harness(&config.harness);

        Ok(Self {
            file,
            session_id,
            harness,
            transport: config.transport,
            scope_policy: config.scope_policy,
            max_file_bytes: config.max_file_bytes,
            written: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        })
    }

    /// Number of JSONL lines successfully appended by this logger instance.
    pub fn written_count(&self) -> u64 {
        self.written.load(Ordering::Relaxed)
    }

    /// Number of trace records dropped due to size bounds or I/O failures.
    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Extract content-free metadata from one completed MCP request/response
    /// exchange and append a single bounded JSONL line.
    ///
    /// Fail-open: never returns an error or blocks the MCP transport. Must be
    /// called strictly after any erasure fence has been released.
    pub fn record_exchange(
        &self,
        request: Option<&serde_json::Value>,
        response: Option<&serde_json::Value>,
        fallback_scope: Option<&str>,
        elapsed_us: u64,
    ) {
        self.record_exchange_on(
            self.transport,
            request,
            response,
            fallback_scope,
            elapsed_us,
        );
    }

    /// Like [`Self::record_exchange`], overriding the recorded transport label
    /// (for multi-transport daemons sharing one trace file handle).
    pub fn record_exchange_on(
        &self,
        transport: TraceTransport,
        request: Option<&serde_json::Value>,
        response: Option<&serde_json::Value>,
        fallback_scope: Option<&str>,
        elapsed_us: u64,
    ) {
        let record = self.build_record_on(transport, request, response, fallback_scope, elapsed_us);
        self.append_record(record);
    }

    /// Build a validated, content-free [`TraceRecord`] without touching disk.
    pub fn build_record(
        &self,
        request: Option<&serde_json::Value>,
        response: Option<&serde_json::Value>,
        fallback_scope: Option<&str>,
        elapsed_us: u64,
    ) -> TraceRecord {
        self.build_record_on(
            self.transport,
            request,
            response,
            fallback_scope,
            elapsed_us,
        )
    }

    fn build_record_on(
        &self,
        transport: TraceTransport,
        request: Option<&serde_json::Value>,
        response: Option<&serde_json::Value>,
        fallback_scope: Option<&str>,
        elapsed_us: u64,
    ) -> TraceRecord {
        let timestamp = mneme_store::Clock::now(&mneme_store::SystemClock).to_rfc3339();
        let req_meta = extract_request_metadata(request, fallback_scope);
        let resp_meta = extract_response_metadata(response);

        let mut cited = BTreeSet::new();
        for id in req_meta.cited_ids.into_iter().chain(resp_meta.cited_ids) {
            if cited.len() >= usize::from(MAX_CITED_IDS) {
                break;
            }
            if is_valid_id_or_digest(&id) {
                cited.insert(id);
            }
        }

        let scope = req_meta
            .scope
            .as_deref()
            .map(|raw| format_scope(raw, self.scope_policy));

        TraceRecord {
            schema: TRACE_SCHEMA.to_owned(),
            timestamp,
            session_id: self.session_id.clone(),
            harness: self.harness.clone(),
            transport,
            operation: sanitize_operation(&req_meta.operation),
            scope,
            record_count: req_meta.record_count,
            result_count: resp_meta.result_count,
            latency_ms: (elapsed_us as f64) / MICROS_PER_MILLI,
            latency_us: elapsed_us,
            status: resp_meta.status,
            error_kind: resp_meta.error_kind.map(|kind| sanitize_error_kind(&kind)),
            cited_record_ids: cited.into_iter().collect(),
        }
    }

    fn append_record(&self, mut record: TraceRecord) {
        if record.validate().is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        let Some(bytes) = encode_bounded_line(&mut record) else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let line_len = match u64::try_from(bytes.len()) {
            Ok(len) => len,
            Err(_) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        let current_len = match self.file.metadata() {
            Ok(meta) => meta.len(),
            Err(_) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        if current_len.saturating_add(line_len) > self.max_file_bytes {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return;
        }
        // Single atomic O_APPEND write (<= 4096 bytes).
        match rustix::io::write(self.file.as_fd(), &bytes) {
            Ok(written) if written == bytes.len() => {
                self.written.fetch_add(1, Ordering::Relaxed);
            }
            _ => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Read the OS monotonic clock in nanoseconds without ambient `Instant::now`.
pub fn monotonic_nanos() -> i128 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    i128::from(now.tv_sec)
        .saturating_mul(NANOS_PER_SECOND)
        .saturating_add(i128::from(now.tv_nsec))
}

/// Compute non-negative elapsed microseconds from a prior [`monotonic_nanos`] reading.
pub fn elapsed_us(start_nanos: i128) -> u64 {
    let diff = monotonic_nanos().saturating_sub(start_nanos);
    if diff <= 0 {
        return 0;
    }
    let Ok(micros) = u64::try_from(diff / NANOS_PER_MICRO) else {
        return u64::MAX;
    };
    micros
}

/// Format a scope label according to [`ScopeLabelPolicy`].
///
/// Under [`ScopeLabelPolicy::PublicClassOnly`], only allowlisted fleet/project
/// scope classes (`project:`, `workspace:`, `fleet:`, `team:`) with strict
/// ASCII characters and bounded length are emitted verbatim; all other scopes
/// (including `private:*`, `user:*`, `personal:*`, `secret:*`, or any arbitrary
/// text) are deterministically hashed as `scope:blake3:<16-hex>`.
pub fn format_scope(raw: &str, policy: ScopeLabelPolicy) -> String {
    let trimmed = raw.trim();
    if policy == ScopeLabelPolicy::PublicClassOnly && is_public_safe_scope(trimmed) {
        return trimmed.to_owned();
    }
    format!("scope:blake3:{}", short_blake3_hex(trimmed.as_bytes()))
}

fn is_public_safe_scope(scope: &str) -> bool {
    let max_len = usize::from(MAX_SCOPE_LEN);
    if scope.is_empty() || scope.len() > max_len {
        return false;
    }
    let Some((class, local)) = scope.split_once(':') else {
        return false;
    };
    if !matches!(class, "project" | "workspace" | "fleet" | "team") {
        return false;
    }
    if local.is_empty() || local.contains(':') {
        return false;
    }
    local
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn short_blake3_hex(bytes: &[u8]) -> String {
    let hex =
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Blake3)
            .to_hex();
    hex.get(..SHORT_HASH_HEX_LEN).unwrap_or(&hex).to_owned()
}

fn sanitize_harness(raw: &str) -> String {
    let filtered: String = raw
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'))
        .take(usize::from(MAX_HARNESS_LEN))
        .map(char::from)
        .collect();
    if filtered.is_empty() {
        "unknown".to_owned()
    } else {
        filtered
    }
}

fn sanitize_operation(raw: &str) -> String {
    let filtered: String = raw
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'/' | b'.' | b'-'))
        .take(usize::from(MAX_OPERATION_LEN))
        .map(char::from)
        .collect();
    if filtered.is_empty() {
        "unknown".to_owned()
    } else {
        filtered
    }
}

fn sanitize_error_kind(raw: &str) -> String {
    let filtered: String = raw
        .bytes()
        .map(|b| b.to_ascii_lowercase())
        .filter(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
        .take(usize::from(MAX_ERROR_KIND_LEN))
        .map(char::from)
        .collect();
    if filtered.is_empty() {
        "error".to_owned()
    } else {
        filtered
    }
}

fn encode_bounded_line(record: &mut TraceRecord) -> Option<Vec<u8>> {
    let max_bytes = usize::try_from(MAX_TRACE_LINE_BYTES).ok()?;
    loop {
        let mut bytes = serde_json::to_vec(record).ok()?;
        bytes.push(b'\n');
        if bytes.len() <= max_bytes {
            return Some(bytes);
        }
        if record.cited_record_ids.is_empty() {
            return None;
        }
        let next_len = record.cited_record_ids.len() / 2;
        record.cited_record_ids.truncate(next_len);
    }
}

struct RequestMeta {
    operation: String,
    scope: Option<String>,
    record_count: u64,
    cited_ids: Vec<String>,
}

fn extract_request_metadata(
    request: Option<&serde_json::Value>,
    fallback_scope: Option<&str>,
) -> RequestMeta {
    let Some(object) = request.and_then(serde_json::Value::as_object) else {
        return RequestMeta {
            operation: "parse_error".to_owned(),
            scope: fallback_scope.map(str::to_owned),
            record_count: 0,
            cited_ids: Vec::new(),
        };
    };
    let method = object
        .get("method")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("invalid_request");
    if method != "tools/call" {
        return RequestMeta {
            operation: method.to_owned(),
            scope: None,
            record_count: 0,
            cited_ids: Vec::new(),
        };
    }
    let params = object.get("params").and_then(serde_json::Value::as_object);
    let mut tool_name = params
        .and_then(|p| p.get("name"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("tools/call");
    let mut arguments = params.and_then(|p| p.get("arguments"));

    // Unwrap Code Mode `mneme_execute_tool` envelopes so traces capture the real
    // target tool name, scope, record count, and cited record IDs without leaking content.
    if tool_name == "mneme_execute_tool"
        && let Some(wrapper) = arguments.and_then(serde_json::Value::as_object)
        && let Some(inner_tool) = wrapper.get("tool").and_then(serde_json::Value::as_str)
        && inner_tool.starts_with("mneme_")
    {
        tool_name = inner_tool;
        arguments = wrapper.get("arguments");
    }

    if tool_name == "mneme_command" {
        return extract_command_tool_request(arguments, fallback_scope);
    }

    let args_obj = arguments.and_then(serde_json::Value::as_object);
    let scope = args_obj
        .and_then(|a| {
            a.get("scope")
                .or_else(|| a.get("target_scope"))
                .and_then(serde_json::Value::as_str)
        })
        .or(fallback_scope)
        .map(str::to_owned);

    let record_count = count_request_records(tool_name, args_obj);
    let mut cited_ids = Vec::new();
    if let Some(args) = args_obj {
        collect_json_id_fields(args, &mut cited_ids, 0);
        if let Some(target) = args.get("target").and_then(serde_json::Value::as_str) {
            extract_pinned_image_ids(target, &mut cited_ids);
        }
    }

    RequestMeta {
        operation: tool_name.to_owned(),
        scope,
        record_count,
        cited_ids,
    }
}

fn extract_command_tool_request(
    arguments: Option<&serde_json::Value>,
    fallback_scope: Option<&str>,
) -> RequestMeta {
    let doc_value = arguments
        .and_then(serde_json::Value::as_object)
        .and_then(|args| args.get("document"))
        .and_then(|doc| match doc {
            serde_json::Value::String(text) => mneme_core::decode_document(text).ok(),
            serde_json::Value::Object(_) => serde_json::to_string(doc)
                .ok()
                .and_then(|text| mneme_core::decode_document(&text).ok()),
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::Array(_) => None,
        });

    let Some(doc) = doc_value else {
        return RequestMeta {
            operation: "mneme_command".to_owned(),
            scope: fallback_scope.map(str::to_owned),
            record_count: 0,
            cited_ids: Vec::new(),
        };
    };

    let dict = doc.as_dictionary();
    let command_sym = dict
        .and_then(|entries| {
            entries
                .get(&mneme_core::Value::symbol("operation"))
                .or_else(|| entries.get(&mneme_core::Value::symbol("command")))
        })
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str);
    let payload_dict = dict
        .and_then(|entries| entries.get(&mneme_core::Value::symbol("payload")))
        .and_then(mneme_core::Value::as_dictionary);
    let operation = match command_sym {
        Some(sym) => format!("mneme_command:{sym}"),
        None => "mneme_command".to_owned(),
    };
    let scope = payload_dict
        .or(dict)
        .and_then(|entries| entries.get(&mneme_core::Value::symbol("scope")))
        .and_then(extract_preserves_scope_string)
        .or_else(|| fallback_scope.map(str::to_owned));
    let record_count = match payload_dict
        .or(dict)
        .and_then(|entries| entries.get(&mneme_core::Value::symbol("records")))
        .and_then(mneme_core::Value::as_sequence)
        .and_then(|items| u64::try_from(items.len()).ok())
    {
        Some(count) => count,
        None if matches!(command_sym, Some("accept" | "revise" | "forget")) => 1,
        None => 0,
    };
    let mut cited_ids = Vec::new();
    collect_preserves_id_fields(&doc, &mut cited_ids, 0);

    RequestMeta {
        operation,
        scope,
        record_count,
        cited_ids,
    }
}

fn extract_preserves_scope_string(value: &mneme_core::Value) -> Option<String> {
    if let Some(text) = value.as_string() {
        return Some(text.to_owned());
    }
    if let Some(record) = value.as_record()
        && let [class_val, local_val] = record.fields()
        && let Some(class) = class_val.as_symbol()
        && let Some(local) = local_val.as_string()
    {
        return Some(format!("{}:{local}", class.as_str()));
    }
    None
}

fn count_request_records(
    tool_name: &str,
    args: Option<&serde_json::Map<String, serde_json::Value>>,
) -> u64 {
    if let Some(records) = args
        .and_then(|a| a.get("records"))
        .and_then(serde_json::Value::as_array)
        && let Ok(count) = u64::try_from(records.len())
    {
        return count;
    }
    if matches!(
        tool_name,
        "mneme_accept"
            | "mneme_revise"
            | "mneme_forget"
            | "mneme_propose_consolidation"
            | "mneme_review_consolidation"
            | "mneme_promote_claim"
    ) {
        1
    } else {
        0
    }
}

fn extract_pinned_image_ids(target: &str, out: &mut Vec<String>) {
    if let Some(rest) = target.strip_prefix("mneme-image:")
        && let Some((source, _rev)) = rest.split_once('/')
    {
        push_if_valid_id(source, out);
    }
}

struct ResponseMeta {
    status: TraceStatus,
    error_kind: Option<String>,
    result_count: u64,
    cited_ids: Vec<String>,
}

fn extract_response_metadata(response: Option<&serde_json::Value>) -> ResponseMeta {
    let Some(frame) = response.and_then(serde_json::Value::as_object) else {
        return ResponseMeta {
            status: TraceStatus::Ok,
            error_kind: None,
            result_count: 0,
            cited_ids: Vec::new(),
        };
    };
    if let Some(error) = frame.get("error").and_then(serde_json::Value::as_object) {
        let code = error
            .get("code")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(JSONRPC_INTERNAL_ERROR);
        return ResponseMeta {
            status: TraceStatus::RpcError,
            error_kind: Some(jsonrpc_error_kind(code).to_owned()),
            result_count: 0,
            cited_ids: Vec::new(),
        };
    }
    let Some(result) = frame.get("result").and_then(serde_json::Value::as_object) else {
        return ResponseMeta {
            status: TraceStatus::Ok,
            error_kind: None,
            result_count: 0,
            cited_ids: Vec::new(),
        };
    };
    // Control RPCs like `tools/list` return `{ "tools": [...] }` rather than tool content.
    if let Some(tools) = result.get("tools").and_then(serde_json::Value::as_array) {
        let mut count = 0u64;
        for _ in tools {
            count = count.saturating_add(1);
        }
        return ResponseMeta {
            status: TraceStatus::Ok,
            error_kind: None,
            result_count: count,
            cited_ids: Vec::new(),
        };
    }

    let is_tool_error = result
        .get("isError")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let text = result
        .get("content")
        .and_then(serde_json::Value::as_array)
        .and_then(|items| items.first())
        .and_then(serde_json::Value::as_object)
        .and_then(|item| item.get("text"))
        .and_then(serde_json::Value::as_str);

    let Some(text) = text else {
        return ResponseMeta {
            status: if is_tool_error {
                TraceStatus::ToolError
            } else {
                TraceStatus::Ok
            },
            error_kind: is_tool_error.then(|| "tool_error".to_owned()),
            result_count: 0,
            cited_ids: Vec::new(),
        };
    };

    // First try Preserves tagged-JSON (used by mneme_recall, mneme_record, mneme_explain, mneme_command).
    if let Ok(value) = mneme_core::decode_document(text) {
        let error_kind = extract_preserves_error_code(&value).or_else(|| {
            if is_tool_error {
                Some("tool_error".to_owned())
            } else {
                None
            }
        });
        let result_count = count_preserves_results(&value);
        let mut cited_ids = Vec::new();
        collect_preserves_id_fields(&value, &mut cited_ids, 0);
        return ResponseMeta {
            status: if is_tool_error {
                TraceStatus::ToolError
            } else {
                TraceStatus::Ok
            },
            error_kind,
            result_count,
            cited_ids,
        };
    }

    // Otherwise parse plain JSON (used by mneme_compile_context, mneme_workspace_query, domain tools).
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
        let error_kind = extract_json_error_code(&json).or_else(|| {
            if is_tool_error {
                Some("tool_error".to_owned())
            } else {
                None
            }
        });
        let result_count = count_json_results(&json);
        let mut cited_ids = Vec::new();
        if let Some(obj) = json.as_object() {
            collect_json_id_fields(obj, &mut cited_ids, 0);
        }
        return ResponseMeta {
            status: if is_tool_error {
                TraceStatus::ToolError
            } else {
                TraceStatus::Ok
            },
            error_kind,
            result_count,
            cited_ids,
        };
    }

    ResponseMeta {
        status: if is_tool_error {
            TraceStatus::ToolError
        } else {
            TraceStatus::Ok
        },
        error_kind: is_tool_error.then(|| "tool_error".to_owned()),
        result_count: 0,
        cited_ids: Vec::new(),
    }
}

fn jsonrpc_error_kind(code: i64) -> &'static str {
    match code {
        JSONRPC_PARSE_ERROR => "parse_error",
        JSONRPC_INVALID_REQUEST => "invalid_request",
        JSONRPC_METHOD_NOT_FOUND => "method_not_found",
        JSONRPC_INVALID_PARAMS => "invalid_params",
        JSONRPC_INTERNAL_ERROR => "internal_error",
        _ => "rpc_error",
    }
}

fn extract_preserves_error_code(value: &mneme_core::Value) -> Option<String> {
    let entries = value.as_dictionary()?;
    let error_dict = entries
        .get(&mneme_core::Value::symbol("error"))?
        .as_dictionary()?;
    let code = error_dict
        .get(&mneme_core::Value::symbol("code"))?
        .as_symbol()?;
    Some(code.as_str().to_owned())
}

fn extract_json_error_code(value: &serde_json::Value) -> Option<String> {
    let code = value
        .get("error")
        .and_then(|err| err.get("code"))
        .and_then(serde_json::Value::as_str)?;
    Some(code.to_owned())
}

fn count_preserves_results(value: &mneme_core::Value) -> u64 {
    let Some(entries) = value.as_dictionary() else {
        return 0;
    };
    let target = entries
        .get(&mneme_core::Value::symbol("data"))
        .and_then(mneme_core::Value::as_dictionary)
        .unwrap_or(entries);
    for key in [
        "candidates",
        "items",
        "records",
        "citations",
        "matches",
        "evidence",
        "results",
        "entities",
        "documents",
    ] {
        if let Some(seq) = target
            .get(&mneme_core::Value::symbol(key))
            .and_then(mneme_core::Value::as_sequence)
            && let Ok(count) = u64::try_from(seq.len())
        {
            return count;
        }
    }
    0
}

fn count_json_results(value: &serde_json::Value) -> u64 {
    let Some(obj) = value.as_object() else {
        return 0;
    };
    // For mneme_compile_context packets, sum claims across evidence groups (or items across sections).
    if let Some(evidence) = obj.get("evidence").and_then(serde_json::Value::as_array) {
        let mut claims_total = 0u64;
        for group in evidence {
            if let Some(claims) = group.get("claims").and_then(serde_json::Value::as_array)
                && let Ok(n) = u64::try_from(claims.len())
            {
                claims_total = claims_total.saturating_add(n);
            }
        }
        if claims_total > 0 {
            return claims_total;
        }
        if let Ok(n) = u64::try_from(evidence.len()) {
            return n;
        }
    }
    let target = obj
        .get("data")
        .and_then(serde_json::Value::as_object)
        .unwrap_or(obj);
    for key in [
        "candidates",
        "items",
        "records",
        "citations",
        "matches",
        "results",
        "entities",
        "documents",
        "decisions",
        "conflicts",
        "direction",
    ] {
        if let Some(arr) = target.get(key).and_then(serde_json::Value::as_array)
            && let Ok(count) = u64::try_from(arr.len())
        {
            return count;
        }
    }
    0
}

fn is_id_field_name(name: &str) -> bool {
    matches!(
        name,
        "record_id"
            | "record-id"
            | "recordId"
            | "claim_id"
            | "claim-id"
            | "claimId"
            | "source_id"
            | "source-id"
            | "sourceId"
            | "source"
            | "assertion"
            | "assertion_id"
            | "assertion-id"
            | "decision"
            | "decision_id"
            | "decision-id"
            | "decisionId"
            | "superseded_by"
            | "superseded-by"
            | "checkpoint"
            | "entity_id"
            | "entity-id"
            | "root_digest"
            | "root-digest"
            | "content_digest"
            | "content-digest"
            | "target"
            | "related"
            | "evidence"
            | "cited_record_ids"
    )
}

fn push_if_valid_id(candidate: &str, out: &mut Vec<String>) {
    if out.len() >= usize::from(MAX_CITED_IDS) {
        return;
    }
    let lowered = candidate.trim().to_ascii_lowercase();
    if is_valid_id_or_digest(&lowered) {
        out.push(lowered);
    }
}

fn bytes_to_hex_if_id(bytes: &[u8]) -> Option<String> {
    if bytes.len() != RECORD_ID_BYTES && bytes.len() != DIGEST_BYTES {
        return None;
    }
    let mut out = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    Some(out)
}

enum PreservesWalkFrame<'a> {
    Fields(&'a mneme_core::Value, u8),
    IdValue(&'a mneme_core::Value, u8),
}

fn collect_preserves_id_fields(root: &mneme_core::Value, out: &mut Vec<String>, root_depth: u8) {
    let mut stack = vec![PreservesWalkFrame::Fields(root, root_depth)];
    while let Some(frame) = stack.pop() {
        if out.len() >= usize::from(MAX_CITED_IDS) {
            return;
        }
        match frame {
            PreservesWalkFrame::Fields(value, depth) if depth < MAX_WALK_DEPTH => {
                push_preserves_field_children(value, depth.saturating_add(1), &mut stack);
            }
            PreservesWalkFrame::IdValue(value, depth) if depth < MAX_WALK_DEPTH => {
                visit_preserves_id_value(value, depth.saturating_add(1), out, &mut stack);
            }
            PreservesWalkFrame::Fields(..) | PreservesWalkFrame::IdValue(..) => {}
        }
    }
}

fn push_preserves_field_children<'a>(
    value: &'a mneme_core::Value,
    next_depth: u8,
    stack: &mut Vec<PreservesWalkFrame<'a>>,
) {
    match value {
        mneme_core::Value::Dictionary(entries) => {
            for (key, val) in entries.iter().rev() {
                let key_name = key
                    .as_symbol()
                    .map(mneme_core::Symbol::as_str)
                    .or_else(|| key.as_string());
                if key_name.is_some_and(is_id_field_name) {
                    stack.push(PreservesWalkFrame::IdValue(val, next_depth));
                } else {
                    stack.push(PreservesWalkFrame::Fields(val, next_depth));
                }
            }
        }
        mneme_core::Value::Sequence(items) => {
            for item in items.iter().rev() {
                stack.push(PreservesWalkFrame::Fields(item, next_depth));
            }
        }
        mneme_core::Value::Set(items) => {
            for item in items.iter().rev() {
                stack.push(PreservesWalkFrame::Fields(item, next_depth));
            }
        }
        mneme_core::Value::Record(record) => {
            for field in record.fields().iter().rev() {
                stack.push(PreservesWalkFrame::Fields(field, next_depth));
            }
        }
        _ => {}
    }
}

fn visit_preserves_id_value<'a>(
    value: &'a mneme_core::Value,
    next_depth: u8,
    out: &mut Vec<String>,
    stack: &mut Vec<PreservesWalkFrame<'a>>,
) {
    match value {
        mneme_core::Value::String(text) => push_if_valid_id(text, out),
        mneme_core::Value::ByteString(bytes) => {
            if let Some(hex) = bytes_to_hex_if_id(bytes.as_slice()) {
                push_if_valid_id(&hex, out);
            }
        }
        mneme_core::Value::Sequence(items) => {
            for item in items.iter().rev() {
                stack.push(PreservesWalkFrame::IdValue(item, next_depth));
            }
        }
        mneme_core::Value::Set(items) => {
            for item in items.iter().rev() {
                stack.push(PreservesWalkFrame::IdValue(item, next_depth));
            }
        }
        mneme_core::Value::Dictionary(_) | mneme_core::Value::Record(_) => {
            stack.push(PreservesWalkFrame::Fields(value, next_depth));
        }
        _ => {}
    }
}

fn collect_json_id_fields(
    root: &serde_json::Map<String, serde_json::Value>,
    out: &mut Vec<String>,
    root_depth: u8,
) {
    enum Frame<'a> {
        Fields(&'a serde_json::Map<String, serde_json::Value>, u8),
        Walk(&'a serde_json::Value, u8),
        IdValue(&'a serde_json::Value, u8),
    }

    let mut stack = vec![Frame::Fields(root, root_depth)];
    while let Some(frame) = stack.pop() {
        if out.len() >= usize::from(MAX_CITED_IDS) {
            return;
        }
        match frame {
            Frame::Fields(object, depth) => {
                if depth >= MAX_WALK_DEPTH {
                    continue;
                }
                let next_depth = depth.saturating_add(1);
                let entries: Vec<(&String, &serde_json::Value)> = object.iter().collect();
                for (key, value) in entries.into_iter().rev() {
                    if is_id_field_name(key) {
                        stack.push(Frame::IdValue(value, next_depth));
                    } else {
                        stack.push(Frame::Walk(value, next_depth));
                    }
                }
            }
            Frame::Walk(value, depth) => {
                if depth >= MAX_WALK_DEPTH {
                    continue;
                }
                let next_depth = depth.saturating_add(1);
                match value {
                    serde_json::Value::Object(map) => {
                        stack.push(Frame::Fields(map, next_depth));
                    }
                    serde_json::Value::Array(items) => {
                        for item in items.iter().rev() {
                            stack.push(Frame::Walk(item, next_depth));
                        }
                    }
                    _ => {}
                }
            }
            Frame::IdValue(value, depth) => {
                if depth >= MAX_WALK_DEPTH {
                    continue;
                }
                let next_depth = depth.saturating_add(1);
                match value {
                    serde_json::Value::String(text) => push_if_valid_id(text, out),
                    serde_json::Value::Array(items) => {
                        for item in items.iter().rev() {
                            stack.push(Frame::IdValue(item, next_depth));
                        }
                    }
                    serde_json::Value::Object(map) => {
                        stack.push(Frame::Fields(map, next_depth));
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config(path: std::path::PathBuf, scope_policy: ScopeLabelPolicy) -> TraceConfig {
        TraceConfig {
            path,
            harness: "omp".to_owned(),
            transport: TraceTransport::Stdio,
            scope_policy,
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            session_seed: "/secret/home/path/should-not-leak.json".to_owned(),
        }
    }

    #[test]
    fn zero_content_leakage_across_queries_notes_errors_and_sensitive_scopes()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let log_path = dir.path().join("trace.jsonl");
        let logger = TraceLogger::open(test_config(
            log_path.clone(),
            ScopeLabelPolicy::PublicClassOnly,
        ))?;

        let secret_query = "CANARY_SECRET_QUERY_TOKEN_99182";
        let secret_note = "CANARY_PRIVATE_NOTE_BODY_44123";
        let secret_error = "CANARY_ERR_MSG_PATH_/home/brittonr/secret";
        let secret_scope_local = "CANARY_PRIVATE_DIARY_SCOPE";
        let valid_id = "0123456789abcdef0123456789abcdef";

        // 1. Recall with private scope, secret query, secret excerpt, and valid + invalid IDs.
        let recall_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "mneme_compile_context",
                "arguments": {
                    "contract_version": 1,
                    "request_id": "req-1",
                    "scope": format!("private:{secret_scope_local}"),
                    "task": secret_query
                }
            }
        });
        let recall_resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "content": [{
                    "type": "text",
                    "text": serde_json::json!({
                        "evidence": [{
                            "root_digest": "blake3:fedcba9876543210",
                            "claims": [{
                                "claim_id": valid_id,
                                "excerpt": secret_note,
                                "citations": [{
                                    "source_id": "not-a-hex-id-should-drop"
                                }]
                            }]
                        }]
                    }).to_string()
                }],
                "isError": false
            }
        });
        logger.record_exchange(Some(&recall_req), Some(&recall_resp), None, 12_500);

        // 2. Tool error whose error message contains sensitive text.
        let err_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "mneme_recall",
                "arguments": {
                    "scope": "project:mneme",
                    "query": secret_query
                }
            }
        });
        let err_resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "result": {
                "content": [{
                    "type": "text",
                    "text": serde_json::json!({
                        "error": {
                            "code": "denied",
                            "message": secret_error
                        }
                    }).to_string()
                }],
                "isError": true
            }
        });
        logger.record_exchange(Some(&err_req), Some(&err_resp), None, 3_200);

        let raw = std::fs::read_to_string(&log_path)?;
        assert!(!raw.contains(secret_query));
        assert!(!raw.contains(secret_note));
        assert!(!raw.contains(secret_error));
        assert!(!raw.contains(secret_scope_local));
        assert!(!raw.contains("should-not-leak"));
        assert!(!raw.contains("not-a-hex-id-should-drop"));

        let parsed = mneme_eval::fleettrace::parse_jsonl(&raw)?;
        assert_eq!(parsed.len(), 2);

        // First entry: private scope must be hashed, valid IDs preserved.
        assert!(
            parsed[0]
                .scope
                .as_deref()
                .is_some_and(|s| s.starts_with("scope:blake3:"))
        );
        assert_eq!(parsed[0].operation, "mneme_compile_context");
        assert_eq!(parsed[0].result_count, 1);
        assert!(parsed[0].cited_record_ids.contains(&valid_id.to_owned()));
        assert!(
            parsed[0]
                .cited_record_ids
                .contains(&"blake3:fedcba9876543210".to_owned())
        );

        // Second entry: public project scope preserved, error_kind is canonical code only.
        assert_eq!(parsed[1].scope.as_deref(), Some("project:mneme"));
        assert_eq!(parsed[1].status, TraceStatus::ToolError);
        assert_eq!(parsed[1].error_kind.as_deref(), Some("denied"));
        assert_eq!(logger.written_count(), 2);
        assert_eq!(logger.dropped_count(), 0);
        Ok(())
    }

    #[test]
    fn scope_redaction_policy_respects_public_and_always_hash_modes() {
        assert_eq!(
            format_scope("workspace:fleet-agents", ScopeLabelPolicy::PublicClassOnly),
            "workspace:fleet-agents"
        );
        assert_eq!(
            format_scope("project:mneme", ScopeLabelPolicy::PublicClassOnly),
            "project:mneme"
        );
        let hashed_private = format_scope("private:journal", ScopeLabelPolicy::PublicClassOnly);
        assert!(hashed_private.starts_with("scope:blake3:"));
        assert_eq!(hashed_private.len(), "scope:blake3:".len() + 16);

        let hashed_user = format_scope("user:brittonr", ScopeLabelPolicy::PublicClassOnly);
        assert!(hashed_user.starts_with("scope:blake3:"));

        let forced = format_scope("project:mneme", ScopeLabelPolicy::AlwaysHash);
        assert!(forced.starts_with("scope:blake3:"));
        assert_eq!(
            forced,
            format_scope("project:mneme", ScopeLabelPolicy::AlwaysHash)
        );
    }

    #[test]
    fn concurrent_append_is_atomic_and_respects_file_size_bound()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let log_path = dir.path().join("concurrent.jsonl");
        let logger = std::sync::Arc::new(TraceLogger::open(test_config(
            log_path.clone(),
            ScopeLabelPolicy::PublicClassOnly,
        ))?);

        let threads = 4usize;
        let per_thread = 50usize;
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let logger = std::sync::Arc::clone(&logger);
                scope.spawn(move || {
                    let req = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "tools/call",
                        "params": {
                            "name": "mneme_recall",
                            "arguments": { "scope": "workspace:fleet-agents" }
                        }
                    });
                    for i in 0..per_thread {
                        logger.record_exchange(Some(&req), None, None, (i as u64) * 10);
                    }
                });
            }
        });

        let raw = std::fs::read_to_string(&log_path)?;
        let parsed = mneme_eval::fleettrace::parse_jsonl(&raw)?;
        assert_eq!(parsed.len(), threads * per_thread);
        assert_eq!(logger.written_count(), (threads * per_thread) as u64);

        // Now verify bounded file-size cap fails open without corrupting existing lines.
        let capped_path = dir.path().join("capped.jsonl");
        let mut cfg = test_config(capped_path.clone(), ScopeLabelPolicy::PublicClassOnly);
        cfg.max_file_bytes = 600;
        let capped = TraceLogger::open(cfg)?;
        let req = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });
        for _ in 0..10 {
            capped.record_exchange(Some(&req), None, None, 100);
        }
        let capped_bytes = std::fs::read(&capped_path)?;
        assert!(capped_bytes.len() <= 600);
        assert!(capped.written_count() >= 1);
        assert!(capped.dropped_count() >= 1);
        let parsed_capped =
            mneme_eval::fleettrace::parse_jsonl(std::str::from_utf8(&capped_bytes)?)?;
        assert_eq!(parsed_capped.len() as u64, capped.written_count());
        Ok(())
    }

    #[test]
    fn refuses_symlink_trace_target() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let real = dir.path().join("real.jsonl");
        std::fs::write(&real, b"")?;
        let link = dir.path().join("link.jsonl");
        std::os::unix::fs::symlink(&real, &link)?;
        let opened = TraceLogger::open(test_config(link, ScopeLabelPolicy::PublicClassOnly));
        assert!(opened.is_err());
        Ok(())
    }

    #[test]
    fn trace_append_latency_overhead_is_negligible() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let log_path = dir.path().join("overhead.jsonl");
        let logger = TraceLogger::open(test_config(log_path, ScopeLabelPolicy::PublicClassOnly))?;
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "mneme_recall",
                "arguments": { "scope": "workspace:fleet-agents" }
            }
        });
        let resp = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": { "content": [{ "type": "text", "text": "{}" }], "isError": false }
        });
        const ITERATIONS: u64 = 500;
        let start = monotonic_nanos();
        for _ in 0..ITERATIONS {
            logger.record_exchange(Some(&req), Some(&resp), None, 1_000);
        }
        let total_us = elapsed_us(start);
        let mean_us = total_us / ITERATIONS;
        assert_eq!(logger.written_count(), ITERATIONS);
        // Mean overhead per traced MCP call must remain well under 2ms even on loaded CI hosts.
        assert!(
            mean_us < 2_000,
            "trace append mean overhead {mean_us}us exceeded 2000us"
        );
        Ok(())
    }
}
