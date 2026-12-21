//! Content-free MCP operation trace schema, analyzer, and `#17` sustained-workload feeder.
//!
//! Traces emitted by `mneme agent mcp` and `mnemed` record only operational
//! metadata (timestamps, opaque session/harness labels, operation names,
//! policy-filtered scope labels, record/result counts, latencies, canonical
//! status/error codes, and validated hex record IDs/digests). They never carry
//! note text, query strings, excerpts, or error messages.
//!
//! This module validates those JSONL traces, summarizes operation mix,
//! `p50`/`p95`/`p99` latencies against stated fleet latency bounds, and
//! citation follow-through rates, and converts a real trace into a replayable
//! `#17` sustained-workload parameter profile.

use std::collections::{BTreeMap, BTreeSet};

/// Schema identifier written on every JSONL trace record.
pub const TRACE_SCHEMA: &str = "mneme.mcp-trace.v1";

/// Report format identifier emitted by [`analyze`].
pub const REPORT_FORMAT: &str = "mneme.fleet-trace-report.v1";

/// Format identifier for the `#17` sustained-workload profile derived from a trace.
pub const PROFILE_FORMAT: &str = "mneme.sustained-workload-profile.v1";

/// Maximum accepted length of a sanitized harness label.
pub const MAX_HARNESS_LEN: u16 = 48;

/// Maximum accepted length of a sanitized operation label.
pub const MAX_OPERATION_LEN: u16 = 64;

/// Maximum accepted length of a sanitized scope label.
pub const MAX_SCOPE_LEN: u16 = 64;

/// Maximum accepted length of a canonical error kind symbol.
pub const MAX_ERROR_KIND_LEN: u16 = 48;

/// Maximum number of cited record IDs/digests stored on a single trace record.
pub const MAX_CITED_IDS: u16 = 64;

/// Default storage medium label written into generated `#17` workload profiles.
pub const DEFAULT_STORAGE_MEDIUM: &str = "local-nvme";

/// Default per-source byte estimate used when synthesizing `#17` parameters
/// from content-free fleet traces (typical compact decision/fact/outcome record).
pub const DEFAULT_SOURCE_BYTES: u64 = 2_048;

/// Maximum `liveRecords` accepted by `crates/mneme-eval/examples/sustained.rs`.
const SUSTAINED_MAX_LIVE_RECORDS: u64 = 100_000;
/// Maximum `historicalRevisions` accepted by `crates/mneme-eval/examples/sustained.rs`.
const SUSTAINED_MAX_HISTORY: u64 = 1_000_000;
/// Maximum `sourceCount` accepted by `crates/mneme-eval/examples/sustained.rs`.
const SUSTAINED_MAX_SOURCES: u64 = 1_000;
/// Maximum `repetitions` accepted by `crates/mneme-eval/examples/sustained.rs`.
const SUSTAINED_MAX_REPETITIONS: u32 = 10_000;
/// Maximum `mixedCycles` accepted by `crates/mneme-eval/examples/sustained.rs`.
const SUSTAINED_MAX_MIXED_CYCLES: u32 = 1_000;

/// Minimum length of an unprefixed hexadecimal record ID (16 bytes = 32 hex chars).
const HEX_ID_SHORT_LEN: usize = 32;
/// Length of a 32-byte hexadecimal digest (64 hex chars).
const HEX_ID_LONG_LEN: usize = 64;
/// Minimum hex length after a digest algorithm prefix (`blake3:` / `sha256:`).
const PREFIXED_DIGEST_MIN_HEX: usize = 16;
/// Maximum hex length after a digest algorithm prefix.
const PREFIXED_DIGEST_MAX_HEX: usize = 64;
/// Milliseconds per microsecond divisor.
const MICROS_PER_MILLI: f64 = 1_000.0;
/// Percentage scale for human-readable output.
const PERCENT_SCALE: f64 = 100.0;

/// Percentile denominator for nearest-rank integer arithmetic.
const PERCENTILE_DENOM: usize = 100;
const P50_NUM: usize = 50;
const P95_NUM: usize = 95;
const P99_NUM: usize = 99;

/// Default fleet latency bounds (milliseconds).
const CONTROL_P95_MS: f64 = 25.0;
const CONTROL_P99_MS: f64 = 50.0;
const LOOKUP_P95_MS: f64 = 75.0;
const LOOKUP_P99_MS: f64 = 150.0;
const RECALL_P95_MS: f64 = 150.0;
const RECALL_P99_MS: f64 = 300.0;
const COMPILE_P95_MS: f64 = 250.0;
const COMPILE_P99_MS: f64 = 500.0;
const WRITE_P95_MS: f64 = 150.0;
const WRITE_P99_MS: f64 = 300.0;
const OTHER_P95_MS: f64 = 250.0;
const OTHER_P99_MS: f64 = 500.0;

/// Outcome status of one traced MCP operation.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum TraceStatus {
    /// Operation succeeded (`isError == false` and no JSON-RPC error).
    Ok,
    /// Tool returned an application-level refusal (`isError == true`).
    ToolError,
    /// JSON-RPC protocol or transport error frame.
    RpcError,
}

/// Transport over which the traced MCP operation arrived.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum TraceTransport {
    Stdio,
    Http,
    Unix,
    Iroh,
}

impl TraceTransport {
    /// Canonical lowercase name of this transport.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "http",
            Self::Unix => "unix",
            Self::Iroh => "iroh",
        }
    }
}

/// One content-free JSONL operation trace record (`mneme.mcp-trace.v1`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TraceRecord {
    pub schema: String,
    pub timestamp: String,
    pub session_id: String,
    pub harness: String,
    pub transport: TraceTransport,
    pub operation: String,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub record_count: u64,
    #[serde(default)]
    pub result_count: u64,
    pub latency_ms: f64,
    #[serde(default)]
    pub latency_us: u64,
    pub status: TraceStatus,
    #[serde(default)]
    pub error_kind: Option<String>,
    #[serde(default)]
    pub cited_record_ids: Vec<String>,
}

impl TraceRecord {
    /// Validate that this record matches `mneme.mcp-trace.v1` and carries only
    /// bounded, content-free metadata.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != TRACE_SCHEMA {
            return Err(format!(
                "unsupported trace schema {:?}; expected {TRACE_SCHEMA:?}",
                self.schema
            ));
        }
        if !crate::summary::is_rfc3339(&self.timestamp) {
            return Err(format!(
                "trace timestamp {:?} is not valid RFC 3339",
                self.timestamp
            ));
        }
        validate_token(&self.session_id, "session_id", MAX_HARNESS_LEN)?;
        validate_token(&self.harness, "harness", MAX_HARNESS_LEN)?;
        validate_operation(&self.operation)?;
        if let Some(scope) = &self.scope {
            validate_scope_token(scope)?;
        }
        if !self.latency_ms.is_finite() || self.latency_ms < 0.0 {
            return Err(format!("invalid latency_ms {}", self.latency_ms));
        }
        if let Some(kind) = &self.error_kind {
            validate_error_kind(kind)?;
        }
        let max_ids = usize::from(MAX_CITED_IDS);
        if self.cited_record_ids.len() > max_ids {
            return Err(format!(
                "cited_record_ids length {} exceeds maximum {MAX_CITED_IDS}",
                self.cited_record_ids.len()
            ));
        }
        for id in &self.cited_record_ids {
            if !is_valid_id_or_digest(id) {
                return Err(format!(
                    "cited_record_ids contains non-digest/non-ID value {id:?}"
                ));
            }
        }
        Ok(())
    }

    /// Effective latency in milliseconds, preferring exact integer microseconds
    /// when present and consistent.
    pub fn effective_latency_ms(&self) -> f64 {
        if self.latency_us > 0 {
            (self.latency_us as f64) / MICROS_PER_MILLI
        } else {
            self.latency_ms
        }
    }
}

/// Whether `text` is strictly a canonical lowercase hex record/revision ID
/// (32 or 64 hex chars) or a prefixed content digest (`blake3:<hex>` / `sha256:<hex>`).
pub fn is_valid_id_or_digest(text: &str) -> bool {
    if let Some(rest) = text
        .strip_prefix("blake3:")
        .or_else(|| text.strip_prefix("sha256:"))
    {
        return (PREFIXED_DIGEST_MIN_HEX..=PREFIXED_DIGEST_MAX_HEX).contains(&rest.len())
            && rest.bytes().all(is_lower_hex);
    }
    (text.len() == HEX_ID_SHORT_LEN || text.len() == HEX_ID_LONG_LEN)
        && text.bytes().all(is_lower_hex)
}

fn is_lower_hex(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

fn validate_token(text: &str, field: &str, max_len: u16) -> Result<(), String> {
    let max_len = usize::from(max_len);
    if text.is_empty() || text.len() > max_len {
        return Err(format!("{field} length must be within 1..={max_len}"));
    }
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b':'))
    {
        return Err(format!("{field} contains disallowed characters: {text:?}"));
    }
    Ok(())
}

fn validate_operation(text: &str) -> Result<(), String> {
    let max_len = usize::from(MAX_OPERATION_LEN);
    if text.is_empty() || text.len() > max_len {
        return Err(format!("operation length must be within 1..={max_len}"));
    }
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b':' | b'/' | b'.' | b'-'))
    {
        return Err(format!(
            "operation contains disallowed characters: {text:?}"
        ));
    }
    Ok(())
}

fn validate_scope_token(text: &str) -> Result<(), String> {
    let max_len = usize::from(MAX_SCOPE_LEN);
    if text.is_empty() || text.len() > max_len {
        return Err(format!("scope length must be within 1..={max_len}"));
    }
    if !text
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'_' | b'-'))
    {
        return Err(format!("scope contains disallowed characters: {text:?}"));
    }
    Ok(())
}

fn validate_error_kind(text: &str) -> Result<(), String> {
    let max_len = usize::from(MAX_ERROR_KIND_LEN);
    if text.is_empty() || text.len() > max_len {
        return Err(format!("error_kind length must be within 1..={max_len}"));
    }
    if !text
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
    {
        return Err(format!(
            "error_kind contains disallowed characters: {text:?}"
        ));
    }
    Ok(())
}

/// Per-operation latency bounds (`p95` and `p99` ceilings in milliseconds).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LatencyBound {
    pub p95_ms: f64,
    pub p99_ms: f64,
}

/// Operation class used for latency bounds and `#17` workload synthesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum OperationClass {
    Control,
    PointLookup,
    Recall,
    ContextCompile,
    Write,
    Other,
}

/// Classify an MCP operation name for latency budgeting and workload replay.
pub fn classify_operation(operation: &str) -> OperationClass {
    match operation {
        "initialize"
        | "ping"
        | "tools/list"
        | "shutdown"
        | "mneme_capabilities"
        | "mneme_command:capabilities" => OperationClass::Control,
        "mneme_explain"
        | "mneme_proposal_inspect"
        | "mneme_resume"
        | "mneme_entity_find"
        | "mneme_document_list"
        | "mneme_direction_context"
        | "mneme_scope_tier"
        | "mneme_image"
        | "mneme_command:explain"
        | "mneme_command:resume"
        | "mneme_command:proposal-inspect" => OperationClass::PointLookup,
        "mneme_recall" | "mneme_workspace_query" | "mneme_command:recall" => OperationClass::Recall,
        "mneme_compile_context" => OperationClass::ContextCompile,
        "mneme_record"
        | "mneme_accept"
        | "mneme_revise"
        | "mneme_forget"
        | "mneme_propose_consolidation"
        | "mneme_review_consolidation"
        | "mneme_promote_claim"
        | "mneme_command:record"
        | "mneme_command:accept"
        | "mneme_command:revise"
        | "mneme_command:forget" => OperationClass::Write,
        _ => OperationClass::Other,
    }
}

/// Stated fleet latency policy (defaults aligned with `docs/fleet-agent-memory.md`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LatencyPolicy {
    pub control: LatencyBound,
    pub point_lookup: LatencyBound,
    pub recall: LatencyBound,
    pub context_compile: LatencyBound,
    pub write: LatencyBound,
    pub other: LatencyBound,
}

impl Default for LatencyPolicy {
    fn default() -> Self {
        Self::default_fleet()
    }
}

impl LatencyPolicy {
    /// Stated per-operation latency bounds for the fleet agent-memory pilot (#171).
    pub const fn default_fleet() -> Self {
        Self {
            control: LatencyBound {
                p95_ms: CONTROL_P95_MS,
                p99_ms: CONTROL_P99_MS,
            },
            point_lookup: LatencyBound {
                p95_ms: LOOKUP_P95_MS,
                p99_ms: LOOKUP_P99_MS,
            },
            recall: LatencyBound {
                p95_ms: RECALL_P95_MS,
                p99_ms: RECALL_P99_MS,
            },
            context_compile: LatencyBound {
                p95_ms: COMPILE_P95_MS,
                p99_ms: COMPILE_P99_MS,
            },
            write: LatencyBound {
                p95_ms: WRITE_P95_MS,
                p99_ms: WRITE_P99_MS,
            },
            other: LatencyBound {
                p95_ms: OTHER_P95_MS,
                p99_ms: OTHER_P99_MS,
            },
        }
    }

    /// Return the stated latency bound for one operation name.
    pub fn bound_for(&self, operation: &str) -> LatencyBound {
        match classify_operation(operation) {
            OperationClass::Control => self.control,
            OperationClass::PointLookup => self.point_lookup,
            OperationClass::Recall => self.recall,
            OperationClass::ContextCompile => self.context_compile,
            OperationClass::Write => self.write,
            OperationClass::Other => self.other,
        }
    }
}

/// Nearest-rank latency percentiles in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LatencyPercentiles {
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

/// Per-operation breakdown in a [`FleetTraceReport`].
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OperationSummary {
    pub operation: String,
    pub count: u64,
    pub share: f64,
    pub ok_count: u64,
    pub error_count: u64,
    pub total_records: u64,
    pub total_results: u64,
    pub latency: LatencyPercentiles,
    pub bound: LatencyBound,
    pub within_bounds: bool,
}

/// Citation coverage and agent follow-through statistics.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CitationSummary {
    /// Number of recall/context-compilation operations observed.
    pub recall_ops: u64,
    /// Number of recall/context operations that returned at least one cited record ID.
    pub recalls_with_citations: u64,
    /// `recalls_with_citations / recall_ops` (0.0 when `recall_ops == 0`).
    pub recall_citation_rate: f64,
    /// Distinct record IDs/digests surfaced by recall/context operations.
    pub unique_recalled_ids: u64,
    /// Distinct recalled record IDs subsequently cited by follow-up agent operations.
    pub unique_agent_cited_ids: u64,
    /// `unique_agent_cited_ids / unique_recalled_ids` (0.0 when `unique_recalled_ids == 0`).
    pub agent_citation_rate: f64,
}

/// Exact parameter JSON consumed by `crates/mneme-eval/examples/sustained.rs`.
///
/// Field names (`camelCase`) and bounds match `sustained.rs::Parameters`
/// (`#[serde(rename_all = "camelCase", deny_unknown_fields)]`).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SustainedParameters {
    pub live_records: u64,
    pub historical_revisions: u64,
    pub source_count: u64,
    pub source_bytes: u64,
    pub scopes: u64,
    pub repetitions: u32,
    pub mixed_cycles: u32,
    pub storage_medium: String,
}

/// Replayable `#17` sustained-workload profile synthesized from real fleet traces.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SustainedWorkloadProfile {
    pub format: String,
    pub observed_events: u64,
    pub observed_sessions: u64,
    pub observed_scopes: u64,
    pub read_ops: u64,
    pub write_ops: u64,
    pub control_ops: u64,
    pub read_write_ratio: f64,
    pub mean_records_per_write: f64,
    pub mean_results_per_read: f64,
    pub operation_weights: BTreeMap<String, f64>,
    pub sustained_parameters: SustainedParameters,
}

/// Complete trace analysis report (`mneme.fleet-trace-report.v1`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FleetTraceReport {
    pub format: String,
    pub total_events: u64,
    pub ok_events: u64,
    pub tool_error_events: u64,
    pub rpc_error_events: u64,
    pub unique_sessions: u64,
    pub unique_scopes: u64,
    pub harnesses: BTreeMap<String, u64>,
    pub transports: BTreeMap<String, u64>,
    pub operation_mix: Vec<OperationSummary>,
    pub overall_latency: LatencyPercentiles,
    pub all_bounds_satisfied: bool,
    pub bounds_violations: Vec<String>,
    pub citations: CitationSummary,
    pub workload_profile: SustainedWorkloadProfile,
}

impl FleetTraceReport {
    /// Render a concise human-readable report suitable for CLI stdout.
    pub fn render_human(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "Fleet Trace Summary ({})\n  events: {} (ok: {}, tool_error: {}, rpc_error: {})\n  sessions: {} | scopes: {}\n",
            self.format,
            self.total_events,
            self.ok_events,
            self.tool_error_events,
            self.rpc_error_events,
            self.unique_sessions,
            self.unique_scopes
        ));
        out.push_str(&format!(
            "  overall latency: p50={:.2}ms p95={:.2}ms p99={:.2}ms max={:.2}ms\n",
            self.overall_latency.p50_ms,
            self.overall_latency.p95_ms,
            self.overall_latency.p99_ms,
            self.overall_latency.max_ms
        ));
        out.push_str(&format!(
            "  citations: recall_coverage={:.1}% ({}/{}) | agent_followthrough={:.1}% ({}/{})\n",
            self.citations.recall_citation_rate * PERCENT_SCALE,
            self.citations.recalls_with_citations,
            self.citations.recall_ops,
            self.citations.agent_citation_rate * PERCENT_SCALE,
            self.citations.unique_agent_cited_ids,
            self.citations.unique_recalled_ids
        ));
        out.push_str("  operations:\n");
        for op in &self.operation_mix {
            let status = if op.within_bounds { "PASS" } else { "FAIL" };
            out.push_str(&format!(
                "    - {:<24} n={:<5} ({:>5.1}%) p50={:>6.2}ms p95={:>6.2}ms (<= {:.0}ms) p99={:>6.2}ms (<= {:.0}ms) [{}]\n",
                op.operation,
                op.count,
                op.share * PERCENT_SCALE,
                op.latency.p50_ms,
                op.latency.p95_ms,
                op.bound.p95_ms,
                op.latency.p99_ms,
                op.bound.p99_ms,
                status
            ));
        }
        let params = &self.workload_profile.sustained_parameters;
        out.push_str(&format!(
            "  #17 sustained profile: liveRecords={} historicalRevisions={} sourceCount={} sourceBytes={} scopes={} repetitions={} mixedCycles={}\n",
            params.live_records,
            params.historical_revisions,
            params.source_count,
            params.source_bytes,
            params.scopes,
            params.repetitions,
            params.mixed_cycles
        ));
        if !self.bounds_violations.is_empty() {
            out.push_str("  bounds violations:\n");
            for violation in &self.bounds_violations {
                out.push_str(&format!("    - {violation}\n"));
            }
        }
        out
    }
}

/// Parse and validate a content-free JSONL trace string.
///
/// Blank lines are skipped; any malformed JSON line or record failing
/// [`TraceRecord::validate`] returns an error naming the 1-based line number.
pub fn parse_jsonl(input: &str) -> Result<Vec<TraceRecord>, String> {
    let mut records = Vec::new();
    for (index, raw_line) in input.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_no = index.saturating_add(1);
        let record: TraceRecord = serde_json::from_str(trimmed)
            .map_err(|error| format!("line {line_no}: invalid trace JSON: {error}"))?;
        record
            .validate()
            .map_err(|error| format!("line {line_no}: {error}"))?;
        records.push(record);
    }
    Ok(records)
}

/// Read, parse, and validate a JSONL trace file from disk.
pub fn read_jsonl_file(path: &std::path::Path) -> Result<Vec<TraceRecord>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read trace {}: {error}", path.display()))?;
    parse_jsonl(&text)
}

/// Analyze validated trace records against `policy` and synthesize a `#17`
/// sustained-workload profile.
pub fn analyze(
    records: &[TraceRecord],
    policy: &LatencyPolicy,
    storage_medium: &str,
) -> Result<FleetTraceReport, String> {
    if records.is_empty() {
        return Err("trace contains zero records".to_owned());
    }
    for (index, record) in records.iter().enumerate() {
        record
            .validate()
            .map_err(|error| format!("record {}: {error}", index.saturating_add(1)))?;
    }

    let mut accumulator = Accumulator::default();
    for record in records {
        accumulator.ingest(record);
    }

    let total_events =
        u64::try_from(records.len()).map_err(|_| "trace event count overflowed u64".to_owned())?;
    let overall_latency = compute_percentiles(&mut accumulator.all_latencies);
    let (operation_mix, bounds_violations) =
        summarize_operations(&mut accumulator.by_operation, total_events, policy)?;
    let citations = accumulator.citations()?;
    let unique_sessions = u64::try_from(accumulator.sessions.len())
        .map_err(|_| "session count overflowed u64".to_owned())?;
    let unique_scopes = u64::try_from(accumulator.scopes.len())
        .map_err(|_| "scope count overflowed u64".to_owned())?;
    let workload_profile = build_workload_profile(
        &accumulator,
        total_events,
        unique_sessions,
        unique_scopes,
        &operation_mix,
        storage_medium,
    )?;

    Ok(FleetTraceReport {
        format: REPORT_FORMAT.to_owned(),
        total_events,
        ok_events: accumulator.ok_events,
        tool_error_events: accumulator.tool_error_events,
        rpc_error_events: accumulator.rpc_error_events,
        unique_sessions,
        unique_scopes,
        harnesses: accumulator.harnesses,
        transports: accumulator.transports,
        operation_mix,
        overall_latency,
        all_bounds_satisfied: bounds_violations.is_empty(),
        bounds_violations,
        citations,
        workload_profile,
    })
}

#[derive(Default)]
struct OpBucket {
    count: u64,
    ok_count: u64,
    error_count: u64,
    total_records: u64,
    total_results: u64,
    latencies: Vec<f64>,
}

#[derive(Default)]
struct Accumulator {
    ok_events: u64,
    tool_error_events: u64,
    rpc_error_events: u64,
    sessions: BTreeSet<String>,
    scopes: BTreeSet<String>,
    harnesses: BTreeMap<String, u64>,
    transports: BTreeMap<String, u64>,
    by_operation: BTreeMap<String, OpBucket>,
    all_latencies: Vec<f64>,
    recall_ops: u64,
    recalls_with_citations: u64,
    recalled_ids: BTreeSet<String>,
    agent_cited_ids: BTreeSet<String>,
    read_ops: u64,
    write_ops: u64,
    control_ops: u64,
    total_write_records: u64,
    total_read_results: u64,
    history_mutating_ops: u64,
    source_write_ops: u64,
}

impl Accumulator {
    fn ingest(&mut self, record: &TraceRecord) {
        match record.status {
            TraceStatus::Ok => self.ok_events = self.ok_events.saturating_add(1),
            TraceStatus::ToolError => {
                self.tool_error_events = self.tool_error_events.saturating_add(1);
            }
            TraceStatus::RpcError => {
                self.rpc_error_events = self.rpc_error_events.saturating_add(1);
            }
        }
        self.sessions.insert(record.session_id.clone());
        if let Some(scope) = &record.scope {
            self.scopes.insert(scope.clone());
        }
        increment_map(&mut self.harnesses, &record.harness);
        increment_map(&mut self.transports, record.transport.as_str());

        let latency = record.effective_latency_ms();
        self.all_latencies.push(latency);

        let bucket = self
            .by_operation
            .entry(record.operation.clone())
            .or_default();
        bucket.count = bucket.count.saturating_add(1);
        if record.status == TraceStatus::Ok {
            bucket.ok_count = bucket.ok_count.saturating_add(1);
        } else {
            bucket.error_count = bucket.error_count.saturating_add(1);
        }
        bucket.total_records = bucket.total_records.saturating_add(record.record_count);
        bucket.total_results = bucket.total_results.saturating_add(record.result_count);
        bucket.latencies.push(latency);

        self.ingest_classification(record);
    }

    fn ingest_classification(&mut self, record: &TraceRecord) {
        let class = classify_operation(&record.operation);
        match class {
            OperationClass::Control => {
                self.control_ops = self.control_ops.saturating_add(1);
            }
            OperationClass::Recall | OperationClass::ContextCompile => {
                self.read_ops = self.read_ops.saturating_add(1);
                self.total_read_results =
                    self.total_read_results.saturating_add(record.result_count);
                self.recall_ops = self.recall_ops.saturating_add(1);
                if !record.cited_record_ids.is_empty() {
                    self.recalls_with_citations = self.recalls_with_citations.saturating_add(1);
                    for id in &record.cited_record_ids {
                        self.recalled_ids.insert(id.clone());
                    }
                }
            }
            OperationClass::PointLookup => {
                self.read_ops = self.read_ops.saturating_add(1);
                self.total_read_results =
                    self.total_read_results.saturating_add(record.result_count);
                for id in &record.cited_record_ids {
                    if self.recalled_ids.contains(id) {
                        self.agent_cited_ids.insert(id.clone());
                    }
                }
            }
            OperationClass::Write => {
                self.write_ops = self.write_ops.saturating_add(1);
                let records_written = record.record_count.max(1);
                self.total_write_records = self.total_write_records.saturating_add(records_written);
                if matches!(
                    record.operation.as_str(),
                    "mneme_record" | "mneme_command:record"
                ) {
                    self.source_write_ops = self.source_write_ops.saturating_add(1);
                }
                if matches!(
                    record.operation.as_str(),
                    "mneme_accept"
                        | "mneme_revise"
                        | "mneme_command:accept"
                        | "mneme_command:revise"
                ) {
                    self.history_mutating_ops = self.history_mutating_ops.saturating_add(1);
                }
                for id in &record.cited_record_ids {
                    if self.recalled_ids.contains(id) {
                        self.agent_cited_ids.insert(id.clone());
                    }
                }
            }
            OperationClass::Other => {
                self.read_ops = self.read_ops.saturating_add(1);
                self.total_read_results =
                    self.total_read_results.saturating_add(record.result_count);
                for id in &record.cited_record_ids {
                    if self.recalled_ids.contains(id) {
                        self.agent_cited_ids.insert(id.clone());
                    }
                }
            }
        }
    }

    fn citations(&self) -> Result<CitationSummary, String> {
        let recall_citation_rate = ratio(self.recalls_with_citations, self.recall_ops);
        let unique_recalled_ids = u64::try_from(self.recalled_ids.len())
            .map_err(|_| "recalled ID count overflowed u64".to_owned())?;
        let unique_agent_cited_ids = u64::try_from(self.agent_cited_ids.len())
            .map_err(|_| "agent cited ID count overflowed u64".to_owned())?;
        let agent_citation_rate = ratio(unique_agent_cited_ids, unique_recalled_ids);
        Ok(CitationSummary {
            recall_ops: self.recall_ops,
            recalls_with_citations: self.recalls_with_citations,
            recall_citation_rate,
            unique_recalled_ids,
            unique_agent_cited_ids,
            agent_citation_rate,
        })
    }
}

fn increment_map(map: &mut BTreeMap<String, u64>, key: &str) {
    let entry = map.entry(key.to_owned()).or_insert(0);
    *entry = entry.saturating_add(1);
}

const fn ratio(numerator: u64, denominator: u64) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        (numerator as f64) / (denominator as f64)
    }
}

fn summarize_operations(
    buckets: &mut BTreeMap<String, OpBucket>,
    total_events: u64,
    policy: &LatencyPolicy,
) -> Result<(Vec<OperationSummary>, Vec<String>), String> {
    let mut summaries = Vec::with_capacity(buckets.len());
    let mut violations = Vec::new();
    for (operation, bucket) in buckets.iter_mut() {
        let latency = compute_percentiles(&mut bucket.latencies);
        let bound = policy.bound_for(operation);
        let within_bounds = latency.p95_ms <= bound.p95_ms && latency.p99_ms <= bound.p99_ms;
        if !within_bounds {
            violations.push(format!(
                "{operation}: p95={:.2}ms (bound {:.2}ms), p99={:.2}ms (bound {:.2}ms)",
                latency.p95_ms, bound.p95_ms, latency.p99_ms, bound.p99_ms
            ));
        }
        summaries.push(OperationSummary {
            operation: operation.clone(),
            count: bucket.count,
            share: ratio(bucket.count, total_events),
            ok_count: bucket.ok_count,
            error_count: bucket.error_count,
            total_records: bucket.total_records,
            total_results: bucket.total_results,
            latency,
            bound,
            within_bounds,
        });
    }
    summaries.sort_by(|left, right| {
        right
            .count
            .cmp(&left.count)
            .then_with(|| left.operation.cmp(&right.operation))
    });
    Ok((summaries, violations))
}

fn compute_percentiles(samples: &mut [f64]) -> LatencyPercentiles {
    if samples.is_empty() {
        return LatencyPercentiles {
            p50_ms: 0.0,
            p95_ms: 0.0,
            p99_ms: 0.0,
            max_ms: 0.0,
        };
    }
    samples.sort_by(f64::total_cmp);
    let max_ms = samples.last().copied().unwrap_or(0.0);
    LatencyPercentiles {
        p50_ms: nearest_rank(samples, P50_NUM),
        p95_ms: nearest_rank(samples, P95_NUM),
        p99_ms: nearest_rank(samples, P99_NUM),
        max_ms,
    }
}

fn nearest_rank(sorted: &[f64], percentile: usize) -> f64 {
    let len = sorted.len();
    if len == 0 {
        return 0.0;
    }
    // Nearest-rank index: ceil(percentile / 100 * N) - 1.
    let rank_1_based = len
        .saturating_mul(percentile)
        .saturating_add(PERCENTILE_DENOM.saturating_sub(1))
        .checked_div(PERCENTILE_DENOM)
        .unwrap_or(1)
        .clamp(1, len);
    sorted
        .get(rank_1_based.saturating_sub(1))
        .copied()
        .unwrap_or(0.0)
}

fn build_workload_profile(
    acc: &Accumulator,
    total_events: u64,
    unique_sessions: u64,
    unique_scopes: u64,
    operation_mix: &[OperationSummary],
    storage_medium: &str,
) -> Result<SustainedWorkloadProfile, String> {
    let medium = if storage_medium.trim().is_empty() {
        DEFAULT_STORAGE_MEDIUM.to_owned()
    } else {
        storage_medium.trim().to_owned()
    };

    let scopes = unique_scopes.clamp(1, SUSTAINED_MAX_LIVE_RECORDS);
    let recalled_len = u64::try_from(acc.recalled_ids.len())
        .map_err(|_| "recalled ID count overflowed u64".to_owned())?;
    let inferred_live = acc
        .total_write_records
        .saturating_add(recalled_len)
        .max(scopes);
    let live_records = inferred_live.clamp(1, SUSTAINED_MAX_LIVE_RECORDS);
    let historical_revisions = acc.history_mutating_ops.min(SUSTAINED_MAX_HISTORY);
    let source_count = acc.source_write_ops.min(SUSTAINED_MAX_SOURCES);
    let repetitions_u64 = acc.read_ops.clamp(1, u64::from(SUSTAINED_MAX_REPETITIONS));
    let repetitions =
        u32::try_from(repetitions_u64).map_err(|_| "repetitions overflowed u32".to_owned())?;
    let mixed_cycles_u64 = acc.write_ops.min(u64::from(SUSTAINED_MAX_MIXED_CYCLES));
    let mixed_cycles =
        u32::try_from(mixed_cycles_u64).map_err(|_| "mixed_cycles overflowed u32".to_owned())?;

    let mut operation_weights = BTreeMap::new();
    for entry in operation_mix {
        operation_weights.insert(entry.operation.clone(), entry.share);
    }

    let read_write_ratio = if acc.write_ops == 0 {
        acc.read_ops as f64
    } else {
        ratio(acc.read_ops, acc.write_ops)
    };

    Ok(SustainedWorkloadProfile {
        format: PROFILE_FORMAT.to_owned(),
        observed_events: total_events,
        observed_sessions: unique_sessions,
        observed_scopes: unique_scopes,
        read_ops: acc.read_ops,
        write_ops: acc.write_ops,
        control_ops: acc.control_ops,
        read_write_ratio,
        mean_records_per_write: ratio(acc.total_write_records, acc.write_ops),
        mean_results_per_read: ratio(acc.total_read_results, acc.read_ops),
        operation_weights,
        sustained_parameters: SustainedParameters {
            live_records,
            historical_revisions,
            source_count,
            source_bytes: DEFAULT_SOURCE_BYTES,
            scopes,
            repetitions,
            mixed_cycles,
            storage_medium: medium,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(hex_byte: &str) -> String {
        hex_byte.repeat(16)
    }

    fn sample_record(
        harness: &str,
        operation: &str,
        scope: Option<&str>,
        record_count: u64,
        result_count: u64,
        latency_us: u64,
        cited_record_ids: Vec<String>,
    ) -> TraceRecord {
        TraceRecord {
            schema: TRACE_SCHEMA.to_owned(),
            timestamp: "2026-12-10T03:30:00.000000000Z".to_owned(),
            session_id: "0123456789abcdef".to_owned(),
            harness: harness.to_owned(),
            transport: TraceTransport::Stdio,
            operation: operation.to_owned(),
            scope: scope.map(str::to_owned),
            record_count,
            result_count,
            latency_ms: (latency_us as f64) / MICROS_PER_MILLI,
            latency_us,
            status: TraceStatus::Ok,
            error_kind: None,
            cited_record_ids,
        }
    }

    #[test]
    fn analyzes_synthetic_trace_and_builds_valid_sustained_profile() {
        let id_a = id("aa");
        let id_b = id("bb");
        let id_c = id("cc");
        let trace = [
            sample_record("omp", "initialize", None, 0, 0, 1_500, Vec::new()),
            sample_record(
                "omp",
                "mneme_compile_context",
                Some("workspace:fleet-agents"),
                0,
                3,
                42_000,
                vec![id_a.clone(), id_b.clone()],
            ),
            sample_record(
                "omp",
                "mneme_recall",
                Some("project:mneme"),
                0,
                2,
                18_000,
                vec![id_c.clone()],
            ),
            sample_record(
                "omp",
                "mneme_recall",
                Some("project:mneme"),
                0,
                0,
                12_000,
                Vec::new(),
            ),
            sample_record(
                "claude-code",
                "mneme_explain",
                Some("workspace:fleet-agents"),
                0,
                1,
                9_000,
                vec![id_a.clone()],
            ),
            sample_record(
                "claude-code",
                "mneme_record",
                Some("project:mneme"),
                4,
                0,
                25_000,
                vec![id_b.clone()],
            ),
            sample_record(
                "claude-code",
                "mneme_revise",
                Some("project:mneme"),
                1,
                0,
                19_000,
                Vec::new(),
            ),
        ];

        let jsonl = trace
            .iter()
            .map(|r| serde_json::to_string(r).unwrap())
            .collect::<Vec<_>>()
            .join("\n");
        let parsed = parse_jsonl(&jsonl).unwrap();
        assert_eq!(parsed.len(), 7);

        let report = analyze(&parsed, &LatencyPolicy::default_fleet(), "local-nvme").unwrap();
        assert_eq!(report.format, REPORT_FORMAT);
        assert_eq!(report.total_events, 7);
        assert_eq!(report.ok_events, 7);
        assert_eq!(report.unique_scopes, 2);
        assert!(report.all_bounds_satisfied);
        assert!(report.bounds_violations.is_empty());

        // 3 recall/compile ops; 2 returned cited IDs -> 2/3 coverage.
        assert_eq!(report.citations.recall_ops, 3);
        assert_eq!(report.citations.recalls_with_citations, 2);
        assert!((report.citations.recall_citation_rate - (2.0 / 3.0)).abs() < 1e-9);
        // 3 unique recalled IDs (a, b, c); 2 cited in follow-up ops (a in explain, b in record).
        assert_eq!(report.citations.unique_recalled_ids, 3);
        assert_eq!(report.citations.unique_agent_cited_ids, 2);
        assert!((report.citations.agent_citation_rate - (2.0 / 3.0)).abs() < 1e-9);

        // Verify #17 sustained.rs JSON compatibility (exact camelCase field names & bounds).
        let params = &report.workload_profile.sustained_parameters;
        assert_eq!(params.scopes, 2);
        assert_eq!(params.live_records, 8); // 4 + 1 written + 3 recalled
        assert_eq!(params.historical_revisions, 1);
        assert_eq!(params.source_count, 1);
        assert_eq!(params.repetitions, 4); // compile + 2 recall + explain
        assert_eq!(params.mixed_cycles, 2); // record + revise
        let params_json = serde_json::to_value(params).unwrap();
        assert_eq!(params_json["liveRecords"], 8);
        assert_eq!(params_json["historicalRevisions"], 1);
        assert_eq!(params_json["sourceCount"], 1);
        assert_eq!(params_json["sourceBytes"], DEFAULT_SOURCE_BYTES);
        assert_eq!(params_json["scopes"], 2);
        assert_eq!(params_json["repetitions"], 4);
        assert_eq!(params_json["mixedCycles"], 2);
        assert_eq!(params_json["storageMedium"], "local-nvme");
        assert!(report.render_human().contains("Fleet Trace Summary"));
    }

    #[test]
    fn flags_latency_bound_violations_and_rejects_content_leakage() {
        let slow = [
            sample_record(
                "omp",
                "mneme_recall",
                Some("project:mneme"),
                0,
                1,
                420_000, // 420ms exceeds 150ms p95 and 300ms p99
                vec![id("11")],
            ),
            sample_record(
                "omp",
                "mneme_recall",
                Some("project:mneme"),
                0,
                1,
                10_000,
                vec![id("22")],
            ),
        ];
        let report = analyze(&slow, &LatencyPolicy::default_fleet(), "local-nvme").unwrap();
        assert!(!report.all_bounds_satisfied);
        assert_eq!(report.bounds_violations.len(), 1);
        assert!(report.bounds_violations[0].contains("mneme_recall"));

        // Non-hex text in cited_record_ids must be rejected as content leakage.
        let mut leaky = sample_record(
            "omp",
            "mneme_recall",
            Some("project:mneme"),
            0,
            1,
            5_000,
            vec!["secret note text".to_owned()],
        );
        assert!(leaky.validate().is_err());

        // Prefixed digest is allowed.
        leaky.cited_record_ids = vec!["blake3:0123456789abcdef".to_owned()];
        assert!(leaky.validate().is_ok());
    }
}
