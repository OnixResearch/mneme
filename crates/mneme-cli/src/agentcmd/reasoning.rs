//! Bounded read-only reasoning MCP tools (#175).
//!
//! - `mneme_blast_radius`: a counterfactual retraction query over the pinned
//!   single-scope view (see `blast`). Nothing is written.
//! - `mneme_query_datalog`: one bounded Datalog evaluation over the pinned
//!   scope.
//! - `mneme_reason_prolog`: one bounded query through the sandboxed Prolog
//!   adapter over a single-scope input image (see `prolog`).
//!
//! Every caller limit may lower, never raise, a hard MCP ceiling; a value above
//! the ceiling is refused. The session is reloaded and the one named scope is
//! authorized on every call. The wall-clock deadline and one common work
//! budget start before the workspace is pinned and are charged before each
//! host step (pinning, belief enumeration, decision scans, revision
//! authorization, image construction). Every result, success or error, goes
//! through one bounded final encoder: its serialized MCP tool-result envelope
//! never exceeds `max_output_bytes`, and an error that cannot fit falls back to
//! a fixed minimal error document. Results are released only under the pinned
//! custody's publication fence.

mod blast;
mod prolog;

const QUERY_DATALOG: &str = "mneme_query_datalog";

const DATALOG_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "revision",
    "bundle",
    "relation",
    "limits",
];

/// The `limits` members the reasoning tools accept; each tool refuses the
/// members that do not apply to it.
const LIMIT_FIELDS: &[&str] = &[
    "max_work",
    "max_input_work",
    "max_rows",
    "max_depth",
    "max_time_ms",
    "max_solutions",
    "max_output_bytes",
];

const DATALOG_WORK: Bounds = bounds(10_000, 100_000);
const DATALOG_ROWS: Bounds = bounds(100, 1_000);
const DATALOG_DEPTH: Bounds = bounds(16, 32);
const DATALOG_TIME_MS: Bounds = bounds(1_000, 2_000);
/// Final serialized result ceiling of the blast-radius and Datalog tools.
const OUTPUT_BYTES: Bounds = Bounds {
    default: 65_536,
    min: 1_024,
    max: 131_072,
};
/// Datalog support witnesses kept per derived fact.
const DATALOG_SUPPORTS_PER_FACT: usize = 8;
const MAX_RELATION_BYTES: usize = 256;
/// The Datalog base extents that carry an assertion's value.
const ASSERTION_EXTENTS: [&str; 6] = [
    "assertion",
    "denial",
    "hypothesis",
    "vault_assertion",
    "vault_denial",
    "vault_hypothesis",
];
/// The message of the fixed error document an oversized error falls back to.
const OVERSIZED_ERROR: &str = "the error result exceeds max_output_bytes";

type Bounds = super::pinned::Bounds;
type Envelope = super::pinned::Envelope;
type Budget = super::pinned::Budget;

const fn bounds(default: u32, max: u32) -> Bounds {
    Bounds {
        default,
        min: 1,
        max,
    }
}

/// Whether `name` is one of the bounded reasoning tools.
pub(super) fn is_tool(name: &str) -> bool {
    matches!(name, blast::NAME | QUERY_DATALOG | prolog::NAME)
}

/// Execute one bounded reasoning tool call.
///
/// Until a tool has validated its caller's limits, the result is bounded by
/// the `max_output_bytes` the request names when it lies within the tool's
/// bounds, else by the tool's default ceiling; a tool replaces it with its
/// validated value.
pub(super) fn call(
    server: &super::Server<'_>,
    input: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let bounds = if input.name == prolog::NAME {
        prolog::OUTPUT_BYTES
    } else {
        OUTPUT_BYTES
    };
    let mut ceiling = requested_ceiling(input.raw, bounds);
    let result = match input.name {
        blast::NAME => blast::run(server, input.raw, &mut ceiling),
        QUERY_DATALOG => query_datalog(server, input.raw, &mut ceiling),
        _ => prolog::run(server, input.raw, &mut ceiling),
    };
    Ok(result.unwrap_or_else(|error| error_result(&error, ceiling, server.diagnostics)))
}

/// The in-bounds `limits.max_output_bytes` of the raw request, else the
/// default ceiling.
fn requested_ceiling(raw: &str, bounds: Bounds) -> u32 {
    super::typed::raw_arguments(raw)
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .and_then(|arguments| arguments.get("limits")?.get("max_output_bytes")?.as_u64())
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| (bounds.min..=bounds.max).contains(value))
        .unwrap_or(bounds.default)
}

/// The bounded final encoder of an error: the structured error document when
/// its MCP tool-result envelope fits `ceiling` bytes, else a fixed minimal
/// document holding only the error code and a fixed message, which fits the
/// smallest ceiling any reasoning tool accepts.
fn error_result(
    error: &mneme_api::ApiError,
    ceiling: u32,
    diagnostics: &super::DiagnosticOutput,
) -> serde_json::Value {
    debug_assert!(ceiling >= OUTPUT_BYTES.min);
    let value = mneme_api::error_document_for(error);
    super::report_error_document(&value, diagnostics);
    let frame = super::tool_result(&document_text(&value), true);
    if let Ok(frame_bytes) = envelope_bytes(&frame)
        && frame_bytes <= u64::from(ceiling)
    {
        return frame;
    }
    let fallback = mneme_core::Value::symbol_dictionary([(
        mneme_core::Symbol::from("error"),
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("code"),
                mneme_core::Value::symbol(error.code.as_str()),
            ),
            (
                mneme_core::Symbol::from("message"),
                mneme_core::Value::string(OVERSIZED_ERROR),
            ),
        ]),
    )]);
    let fallback = super::tool_result(&document_text(&fallback), true);
    debug_assert!(
        envelope_bytes(&fallback).is_ok_and(|bytes| bytes <= u64::from(OUTPUT_BYTES.min))
    );
    fallback
}

fn document_text(value: &mneme_core::Value) -> String {
    serde_json::to_string(&mneme_core::encode_document(value)).unwrap_or_default()
}

/// The serialized length of one MCP tool-result envelope.
fn envelope_bytes(frame: &serde_json::Value) -> Result<u64, mneme_api::ApiError> {
    let bytes = serde_json::to_vec(frame).map_err(|_| cannot_encode())?;
    u64::try_from(bytes.len()).map_err(|_| cannot_encode())
}

/// The bytes `text` occupies once escaped inside the envelope's text member.
fn escaped_bytes(text: String) -> Result<u64, mneme_api::ApiError> {
    envelope_bytes(&serde_json::Value::String(text)).map(|bytes| bytes.saturating_sub(2))
}

/// The caller's `limits` object, with unknown members and the members in
/// `refused` rejected. A member name is caller text and is never echoed.
fn limits(
    envelope: &Envelope,
    refused: &[&str],
    accepted: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, mneme_api::ApiError> {
    let Some(value) = envelope.arguments.get("limits") else {
        return Ok(serde_json::Map::new());
    };
    let object = value
        .as_object()
        .ok_or_else(|| mneme_api::ApiError::invalid("limits must be a JSON object"))?;
    if object
        .keys()
        .any(|name| !LIMIT_FIELDS.contains(&name.as_str()))
    {
        return Err(mneme_api::ApiError::invalid(accepted.to_owned()));
    }
    if refused.iter().any(|name| object.contains_key(*name)) {
        return Err(mneme_api::ApiError::invalid(accepted.to_owned()));
    }
    Ok(object.clone())
}

fn to_usize(value: u32) -> Result<usize, mneme_api::ApiError> {
    usize::try_from(value).map_err(|_| mneme_api::ApiError::invalid("limit is out of range"))
}

fn encode(document: &serde_json::Value) -> Result<String, mneme_api::ApiError> {
    serde_json::to_string(document).map_err(|_| cannot_encode())
}

fn cannot_encode() -> mneme_api::ApiError {
    mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, "cannot encode result")
}

/// Serialize `document` so that its MCP tool-result envelope stays within
/// `limit` UTF-8 bytes.
///
/// Rows are dropped from the end of the named arrays, in the given order,
/// until the text fits; every drop is counted under `output`, and a document
/// that lost rows no longer claims to be complete, exhaustive or to establish
/// absence. A document that cannot fit even without rows is refused.
fn fit(
    mut document: serde_json::Value,
    arrays: &[&str],
    limit: u32,
) -> Result<String, mneme_api::ApiError> {
    let ceiling = u64::from(limit);
    let mut dropped = 0u64;
    loop {
        mark_output(&mut document, limit, dropped);
        let text = encode(&document)?;
        let result_bytes = envelope_bytes(&super::tool_result(&text, false))?;
        let Some(mut excess) = result_bytes
            .checked_sub(ceiling)
            .filter(|excess| *excess > 0)
        else {
            return Ok(text);
        };
        while excess > 0 {
            let Some(row) = pop_row(&mut document, arrays) else {
                return Err(mneme_api::ApiError::new(
                    mneme_api::ApiErrorCode::Limit,
                    "max_output_bytes cannot hold the minimal result",
                ));
            };
            dropped = dropped.saturating_add(1);
            excess = excess.saturating_sub(escaped_bytes(encode(&row)?)?.saturating_add(1));
        }
    }
}

/// Remove the last row of the first non-empty array in `arrays`.
fn pop_row(document: &mut serde_json::Value, arrays: &[&str]) -> Option<serde_json::Value> {
    arrays.iter().find_map(|name| {
        document
            .get_mut(*name)
            .and_then(serde_json::Value::as_array_mut)
            .and_then(Vec::pop)
    })
}

fn mark_output(document: &mut serde_json::Value, limit: u32, dropped: u64) {
    let Some(object) = document.as_object_mut() else {
        return;
    };
    object.insert(
        "output".to_owned(),
        serde_json::json!({ "max_output_bytes": limit, "dropped_rows": dropped, "truncated": dropped > 0 }),
    );
    if dropped == 0 {
        return;
    }
    for name in ["complete", "exhaustive", "absence_established"] {
        if let Some(value) = object.get_mut(name) {
            *value = serde_json::Value::Bool(false);
        }
    }
    if let Some(value) = object.get_mut("truncated") {
        *value = serde_json::Value::Bool(true);
    }
}

/// A wall-clock bound that reads no ambient clock: a watchdog thread waits on
/// a bounded channel and, only when the wait times out, raises the flag and
/// cancels the worker it guards. Dropping the deadline disconnects the channel
/// and ends the watchdog at once.
struct Deadline {
    expired: std::sync::Arc<std::sync::atomic::AtomicBool>,
    _stop: std::sync::mpsc::SyncSender<()>,
}

impl Deadline {
    fn start(milliseconds: u32) -> Self {
        Self::guarding(milliseconds, None)
    }

    /// Start a deadline that also cancels `worker` when it expires.
    fn guarding(milliseconds: u32, worker: Option<mneme_prolog::process::WorkerControl>) -> Self {
        let expired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop, wait) = std::sync::mpsc::sync_channel::<()>(1);
        let flag = std::sync::Arc::clone(&expired);
        let watchdog = std::thread::Builder::new()
            .name("mneme-reasoning-deadline".to_owned())
            .spawn(move || {
                let timeout = std::time::Duration::from_millis(u64::from(milliseconds));
                if matches!(
                    wait.recv_timeout(timeout),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    flag.store(true, std::sync::atomic::Ordering::Release);
                    if let Some(worker) = worker {
                        worker.cancel();
                    }
                }
            });
        if watchdog.is_err() {
            // Without a watchdog the bound cannot be observed: fail closed.
            expired.store(true, std::sync::atomic::Ordering::Release);
        }
        Deadline {
            expired,
            _stop: stop,
        }
    }

    /// The expiry flag, for engines that poll a cancellation flag.
    fn flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        std::sync::Arc::clone(&self.expired)
    }
}

/// Applied Datalog ceilings.
#[derive(Clone, Copy)]
struct DatalogLimits {
    max_work: u32,
    max_rows: u32,
    max_depth: u32,
    max_time_ms: u32,
    max_output_bytes: u32,
}

impl DatalogLimits {
    fn parse(envelope: &Envelope) -> Result<Self, mneme_api::ApiError> {
        let limits = limits(
            envelope,
            &["max_solutions", "max_input_work"],
            "Datalog accepts max_work, max_rows, max_depth, max_time_ms and max_output_bytes",
        )?;
        let bounded = super::pinned::bounded;
        Ok(DatalogLimits {
            max_work: bounded(&limits, "max_work", DATALOG_WORK)?,
            max_rows: bounded(&limits, "max_rows", DATALOG_ROWS)?,
            max_depth: bounded(&limits, "max_depth", DATALOG_DEPTH)?,
            max_time_ms: bounded(&limits, "max_time_ms", DATALOG_TIME_MS)?,
            max_output_bytes: bounded(&limits, "max_output_bytes", OUTPUT_BYTES)?,
        })
    }

    /// The engine limits: the caller's row ceiling bounds every evaluated
    /// relation, so a lower answer cap is never exceeded internally; an
    /// extent it cuts short is reported incomplete. The evaluator receives only
    /// the work the host steps left unspent.
    fn engine(self, remaining: u64) -> Result<mneme_datalog::Limits, mneme_api::ApiError> {
        Ok(mneme_datalog::Limits {
            max_work: u64::from(self.max_work).min(remaining),
            max_time_ms: u128::from(self.max_time_ms),
            max_result_rows: to_usize(self.max_rows)?,
            max_supports_per_fact: DATALOG_SUPPORTS_PER_FACT,
            max_recursion_depth: to_usize(self.max_depth)?,
        })
    }

    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "max_work": self.max_work,
            "max_rows": self.max_rows,
            "max_depth": self.max_depth,
            "max_time_ms": self.max_time_ms,
            "max_output_bytes": self.max_output_bytes,
        })
    }
}

fn query_datalog(
    server: &super::Server<'_>,
    raw: &str,
    ceiling: &mut u32,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::pinned::envelope(server.session, raw, DATALOG_FIELDS)?;
    let limits = DatalogLimits::parse(&envelope)?;
    *ceiling = limits.max_output_bytes;
    let relation = envelope
        .arguments
        .get("relation")
        .and_then(serde_json::Value::as_str)
        .filter(|relation| !relation.is_empty() && relation.len() <= MAX_RELATION_BYTES)
        .ok_or_else(|| mneme_api::ApiError::invalid("relation must hold 1 to 256 bytes"))?
        .to_owned();
    let bundle = envelope
        .arguments
        .get("bundle")
        .filter(|bundle| bundle.is_object())
        .ok_or_else(|| mneme_api::ApiError::invalid("bundle must be a rule bundle object"))?;
    let bundle = crate::datalogcmd::parse_bundle_text(&encode(bundle)?)
        .map_err(|error| mneme_api::ApiError::invalid(error.to_string()))?;
    let requested = requested_revision(&envelope)?;
    let deadline = Deadline::start(limits.max_time_ms);
    let mut budget = Budget::new(limits.max_work, deadline.flag());
    let mut pinned = super::pinned::pin(
        &envelope.session,
        server.cache,
        &envelope.scope,
        &mut budget,
    )?;
    if let Some(revision) = requested {
        authorize_revision(&pinned, &envelope.scope, revision, &mut budget)?;
    }
    refuse_withheld_assertions(&pinned, &bundle, (&envelope.scope, requested), &mut budget)?;
    if !budget.charge(0) || budget.remaining() == 0 {
        return Err(budget.exhausted());
    }
    let request = mneme_datalog::BuildRequest {
        actor: envelope.session.principal.clone(),
        scope: envelope.scope.clone(),
        revision: requested.unwrap_or_else(|| pinned.view.revision()),
        bundle,
        limits: limits.engine(budget.remaining())?,
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: Some(deadline.flag()),
        access: mneme_memory::Access::scopes([envelope.scope.clone()]),
        at: None,
    };
    let answer = Answer {
        relation,
        max_rows: to_usize(limits.max_rows)?,
        allow_stale: AllowStale(requested.is_some()),
    };
    let result = evaluate(&mut pinned, request, answer)?;
    if result.context.eligibility_generation != pinned.generation {
        return Err(super::pinned::stale());
    }
    let text = fit(
        datalog_json(&envelope, limits, &result, budget.used()),
        &["rows"],
        limits.max_output_bytes,
    )?;
    pinned.release(server, &text)
}

fn requested_revision(
    envelope: &Envelope,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, mneme_api::ApiError> {
    let Some(value) = envelope.arguments.get("revision") else {
        return Ok(None);
    };
    value
        .as_str()
        .and_then(|text| mneme_core::WorkspaceRevisionId::from_hex(text).ok())
        .map(Some)
        .ok_or_else(|| mneme_api::ApiError::invalid("revision must be a 32-hex workspace revision"))
}

/// An explicit revision is served only when its commit added a record of the
/// authorized scope; the current global head gets no exemption, so omitting
/// the revision is the only way to ask for the current scoped state. Every
/// other revision, whether unknown, foreign-only or unreadable, is refused
/// with one uniform error, so revision existence outside the scope is never
/// disclosed.
///
/// The three ledger reads are charged before they run, and only the delta's
/// scoped records are charged, after it is read. The budget is consulted only
/// once authorization is decided, so a spent budget never tells a foreign
/// revision from an unknown one.
fn authorize_revision(
    pinned: &super::pinned::Pinned,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    budget: &mut Budget,
) -> Result<(), mneme_api::ApiError> {
    let is_within = budget.charge(3);
    let workspace = &pinned.workspace;
    let commit = workspace
        .revision_commits_for(&std::collections::BTreeSet::from([revision]))
        .ok()
        .and_then(|commits| commits.get(&revision).map(|commit| commit.sequence));
    let parent = commit
        .and_then(|sequence| sequence.checked_sub(1))
        .and_then(|sequence| workspace.revision_at_sequence(sequence).ok().flatten());
    debug_assert!(commit.is_some() || parent.is_none());
    let scoped = parent
        .and_then(|parent| {
            workspace
                .revision_delta(parent, revision, Some(pinned.generation))
                .ok()
        })
        .map_or(0, |delta| {
            delta
                .added
                .iter()
                .filter(|record| record.scope == *scope)
                .count()
        });
    if scoped == 0 {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the requested revision is not available in this scope",
        ));
    }
    debug_assert!(parent.is_some());
    if !(is_within && budget.charge_len(scoped)) {
        return Err(budget.exhausted());
    }
    Ok(())
}

/// Engine boundary (`mneme-core@50aa72f`): `mneme_datalog::Service` loads its
/// own snapshot from the workspace and cannot evaluate over the pinned view,
/// so an assertion the pin withholds would reach the `assertion`, `denial` and
/// `hypothesis` extents with its value unfiltered, where a rule could match on
/// the record it names. A bundle reading one of those extents is therefore
/// refused while the evaluated revision holds a withheld assertion. The
/// refusal depends only on in-scope records: a value naming a foreign record
/// and one naming an absent record are refused alike.
fn refuse_withheld_assertions(
    pinned: &super::pinned::Pinned,
    bundle: &mneme_datalog::RuleBundle,
    (scope, requested): (
        &mneme_core::ScopeId,
        Option<mneme_core::WorkspaceRevisionId>,
    ),
    budget: &mut Budget,
) -> Result<(), mneme_api::ApiError> {
    let has_assertion_extent = bundle
        .base_predicates
        .keys()
        .any(|predicate| ASSERTION_EXTENTS.contains(&predicate.as_str()));
    if !has_assertion_extent {
        return Ok(());
    }
    debug_assert!(!bundle.base_predicates.is_empty());
    let has_withheld = match requested {
        None => !pinned.withheld.is_empty(),
        Some(revision) => {
            let mut snapshot = pinned
                .workspace
                .snapshot_at(revision, Some(pinned.generation))
                .map_err(mneme_api::ApiError::from_store)?;
            snapshot.records.retain(|record| record.scope == *scope);
            debug_assert!(snapshot.records.iter().all(|record| record.scope == *scope));
            if !budget.charge_len(snapshot.records.len()) {
                return Err(budget.exhausted());
            }
            !super::pinned::withheld_assertions(&snapshot.records).is_empty()
        }
    };
    if has_withheld {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the rule bundle reads an assertion extent holding a value that names a record outside the scoped view",
        ));
    }
    Ok(())
}

/// Build the one-shot projection and query it; nothing is published.
fn evaluate(
    pinned: &mut super::pinned::Pinned,
    request: mneme_datalog::BuildRequest,
    answer: Answer,
) -> Result<mneme_datalog::QueryResult, mneme_api::ApiError> {
    let mut service = mneme_datalog::Service::new(&mut pinned.workspace);
    let build = service
        .build(request)
        .map_err(mneme_api::ApiError::from_datalog)?;
    let mut query = mneme_datalog::Query::all(answer.relation, answer.max_rows);
    query.allow_stale = answer.allow_stale.0;
    service
        .query_build(&build, query)
        .map_err(mneme_api::ApiError::from_datalog)
}

/// The one relation answered and its caller row ceiling.
struct Answer {
    relation: String,
    max_rows: usize,
    allow_stale: AllowStale,
}

/// Whether an explicitly pinned older revision may be served.
struct AllowStale(bool);

fn datalog_json(
    envelope: &Envelope,
    limits: DatalogLimits,
    result: &mneme_datalog::QueryResult,
    host_work: u64,
) -> serde_json::Value {
    let rows = result
        .rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "values": row.values.iter().map(mneme_core::encode_value).collect::<Vec<_>>(),
                "epistemic": row.epistemic.name(),
                "supports": row.supports.iter().map(crate::datalogcmd::support_summary_json).collect::<Vec<_>>(),
                "support_truncated": row.support_truncated,
            })
        })
        .collect::<Vec<_>>();
    serde_json::json!({
        "format": "mneme.datalog-query",
        "version": 1,
        "request_id": envelope.request_id,
        "scope": envelope.scope.to_string(),
        "relation": result.relation,
        "status": result.status.name(),
        "requested_revision": result.requested_revision.to_hex(),
        "served_revision": result.served_revision.to_hex(),
        "stale": result.stale,
        "eligibility_generation": result.context.eligibility_generation,
        "rule_bundle": { "id": result.context.rule_bundle_id, "version": result.context.rule_bundle_version },
        "coverage": crate::datalogcmd::coverage_json(&result.coverage),
        "rows": rows,
        "exhaustive": result.exhaustive,
        "truncated": result.truncated,
        "absence_established": result.absence_established,
        "reason": result.reason,
        "work": result.work,
        "host_work_used": host_work,
        "limits": limits.to_json(),
    })
}

/// The `tools/list` contracts for the bounded reasoning tools.
pub(super) fn tools() -> Vec<serde_json::Value> {
    vec![blast::tool(), query_datalog_tool(), prolog::tool()]
}

fn envelope_properties(extra: serde_json::Value) -> serde_json::Value {
    let mut properties = serde_json::Map::from_iter([
        (
            "contract_version".to_owned(),
            serde_json::json!({ "const": 1 }),
        ),
        (
            "request_id".to_owned(),
            serde_json::json!({ "type": "string", "minLength": 1, "maxLength": 256 }),
        ),
        (
            "scope".to_owned(),
            serde_json::json!({ "type": "string", "pattern": "^(user|workspace|project|agent|task|hypothesis):.+$", "description": "One scope authorized by the session; never widened." }),
        ),
    ]);
    if let serde_json::Value::Object(extra) = extra {
        properties.extend(extra);
    }
    serde_json::Value::Object(properties)
}

fn limit_schema(bounds: Bounds) -> serde_json::Value {
    serde_json::json!({ "type": "integer", "minimum": bounds.min, "maximum": bounds.max, "default": bounds.default })
}

fn query_datalog_tool() -> serde_json::Value {
    serde_json::json!({
        "name": QUERY_DATALOG,
        "description": "Contract version 1: one bounded read-only Datalog evaluation over the pinned authorized scope. The rule bundle is never published; rows, coverage, completeness and absence are reported. An explicit revision, the current head included, is served only when its commit added a record of the authorized scope; any other revision is uniformly unavailable, and omitting the revision serves the current scoped state. A bundle reading the assertion, denial or hypothesis extents is refused while the scope holds an assertion whose value names a record outside the scoped view. max_work is one budget shared by the host steps (pinning, revision authorization, reported as host_work_used) and the evaluator (work). Caller limits may only lower the hard ceilings, and the serialized MCP tool result, success or error, never exceeds max_output_bytes.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["contract_version", "request_id", "scope", "bundle", "relation"],
            "properties": envelope_properties(serde_json::json!({
                "revision": { "type": "string", "pattern": "^[0-9a-f]{32}$" },
                "bundle": { "type": "object", "description": "Rule bundle object, as accepted by mneme memory query --rules." },
                "relation": { "type": "string", "minLength": 1, "maxLength": MAX_RELATION_BYTES },
                "limits": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "max_work": limit_schema(DATALOG_WORK),
                        "max_rows": limit_schema(DATALOG_ROWS),
                        "max_depth": limit_schema(DATALOG_DEPTH),
                        "max_time_ms": limit_schema(DATALOG_TIME_MS),
                        "max_output_bytes": limit_schema(OUTPUT_BYTES)
                    }
                }
            }))
        }
    })
}
