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
//! authorized on every call. The wall-clock deadline starts before the
//! workspace is pinned, every serialized result is held to a final UTF-8 byte
//! ceiling, and results are released only under the pinned eligibility
//! generation's publication fence.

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

type Bounds = super::pinned::Bounds;
type Envelope = super::pinned::Envelope;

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
pub(super) fn call(
    server: &super::Server<'_>,
    input: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let result = match input.name {
        blast::NAME => blast::run(server, input.raw),
        QUERY_DATALOG => query_datalog(server, input.raw),
        _ => prolog::run(server, input.raw),
    };
    match result {
        Ok(frame) => Ok(frame),
        Err(error) => super::structured_tool_error(error, server.diagnostics),
    }
}

/// The caller's `limits` object, with unknown members and the members in
/// `refused` rejected.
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
    if let Some(name) = object
        .keys()
        .find(|name| !LIMIT_FIELDS.contains(&name.as_str()))
    {
        return Err(mneme_api::ApiError::invalid(format!(
            "unsupported limit {name}"
        )));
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
    serde_json::to_string(document).map_err(|_| {
        mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, "cannot encode result")
    })
}

/// Serialize `document` within `limit` UTF-8 bytes.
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
    let ceiling = to_usize(limit)?;
    let mut dropped = 0u64;
    loop {
        mark_output(&mut document, limit, dropped);
        let text = encode(&document)?;
        let Some(mut excess) = text.len().checked_sub(ceiling).filter(|excess| *excess > 0) else {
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
            excess = excess.saturating_sub(encode(&row)?.len().saturating_add(1));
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

    fn is_expired(&self) -> bool {
        self.expired.load(std::sync::atomic::Ordering::Acquire)
    }

    /// The expiry flag, for engines that poll a cancellation flag.
    fn flag(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
        std::sync::Arc::clone(&self.expired)
    }
}

/// The time limit was spent before the evaluation could start.
fn time_exhausted() -> mneme_api::ApiError {
    mneme_api::ApiError::new(
        mneme_api::ApiErrorCode::Limit,
        "max_time_ms was exhausted before evaluation",
    )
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
            &["max_solutions"],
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
    /// extent it cuts short is reported incomplete.
    fn engine(self) -> Result<mneme_datalog::Limits, mneme_api::ApiError> {
        Ok(mneme_datalog::Limits {
            max_work: u64::from(self.max_work),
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
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::pinned::envelope(server.session, raw, DATALOG_FIELDS)?;
    let limits = DatalogLimits::parse(&envelope)?;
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
    let mut pinned = super::pinned::pin(&envelope.session, server.cache, &envelope.scope)?;
    if let Some(revision) = requested {
        authorize_revision(&pinned, &envelope.scope, revision)?;
    }
    if deadline.is_expired() {
        return Err(time_exhausted());
    }
    let request = mneme_datalog::BuildRequest {
        actor: envelope.session.principal.clone(),
        scope: envelope.scope.clone(),
        revision: requested.unwrap_or_else(|| pinned.view.revision()),
        bundle,
        limits: limits.engine()?,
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
        datalog_json(&envelope, limits, &result),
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

/// A historical revision is served only when it is the pinned head or a
/// commit that added a record of the authorized scope. Every other revision,
/// whether unknown, foreign-only or unreadable, is refused with one uniform
/// error, so revision existence outside the scope is never disclosed.
fn authorize_revision(
    pinned: &super::pinned::Pinned,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), mneme_api::ApiError> {
    if revision == pinned.view.revision() {
        return Ok(());
    }
    let workspace = &pinned.workspace;
    let commit = workspace
        .revision_commits_for(&std::collections::BTreeSet::from([revision]))
        .ok()
        .and_then(|commits| commits.get(&revision).map(|commit| commit.sequence));
    let parent = commit
        .and_then(|sequence| sequence.checked_sub(1))
        .and_then(|sequence| workspace.revision_at_sequence(sequence).ok().flatten());
    let is_authorized = parent
        .and_then(|parent| {
            workspace
                .revision_delta(parent, revision, Some(pinned.generation))
                .ok()
        })
        .is_some_and(|delta| delta.added.iter().any(|record| record.scope == *scope));
    if is_authorized {
        Ok(())
    } else {
        Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the requested revision is not available in this scope",
        ))
    }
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
        "description": "Contract version 1: one bounded read-only Datalog evaluation over the pinned authorized scope. The rule bundle is never published; rows, coverage, completeness and absence are reported. A historical revision is served only when it added a record of the authorized scope; any other revision is uniformly unavailable. Caller limits may only lower the hard ceilings, and the serialized result never exceeds max_output_bytes.",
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
