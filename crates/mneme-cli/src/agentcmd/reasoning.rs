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
//! authorization, image construction).
//!
//! Two kinds of work are kept apart. Host-bounded work (walking values,
//! filtering records, building graphs, scanning deltas) is charged before it
//! runs and stops when the budget or the deadline is spent. A pinned-engine
//! call (`snapshot_at`, `revision_delta`, `current_beliefs`, the Prolog input
//! image build, the Datalog build) is noninterruptible: it is precharged by
//! the records it will visit where that count is known, and only the
//! deadline flag, observed on its return, bounds its wall time.
//!
//! Every result, success or error, goes through one bounded final encoder:
//! the complete JSON-RPC wire line that carries it (`jsonrpc`, the caller's
//! serialized `id`, the MCP tool-result envelope and the trailing newline)
//! never exceeds `max_output_bytes`, and an error that cannot fit falls back
//! to a fixed minimal error document that fits every accepted ceiling under
//! the transport's request-id bound. Results are released only under the
//! pinned custody's publication fence.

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

/// The floor every reasoning ceiling shares: at least one unit. A tool's
/// ceiling names its default and maximum and takes the rest from here.
const AT_LEAST_ONE: Bounds = Bounds {
    default: 1,
    min: 1,
    max: 1,
};
const DATALOG_WORK: Bounds = Bounds {
    default: 10_000,
    max: 100_000,
    ..AT_LEAST_ONE
};
const DATALOG_ROWS: Bounds = Bounds {
    default: 100,
    max: 1_000,
    ..AT_LEAST_ONE
};
const DATALOG_DEPTH: Bounds = Bounds {
    default: 16,
    max: 32,
    ..AT_LEAST_ONE
};
const DATALOG_TIME_MS: Bounds = Bounds {
    default: 1_000,
    max: 2_000,
    ..AT_LEAST_ONE
};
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
/// The Datalog base extents that project an oracle episode's target.
const VERDICT_EXTENTS: [&str; 2] = ["verdict", "vault_verdict"];
/// The payload members an oracle episode's typed target is projected from,
/// in the engine's order (`mneme-datalog` `verdict::extract_target`).
const VERDICT_TARGET_MEMBERS: [&str; 2] = ["target-entity", "target"];
const ORACLE_EPISODE_TYPE: &str = "oracle_verdict";
const RECORD_ID_LABEL: &str = "record-id";
const LOCAL_REF_LABEL: &str = "local-ref";
/// The message of the fixed error document an oversized error falls back to.
const OVERSIZED_ERROR: &str = "the error result exceeds max_output_bytes";
/// The wire line bytes around a tool result besides the request id:
/// `{"jsonrpc":"2.0","id":` and `,"result":` and `}` plus the newline.
const MAX_WIRE_FRAMING_BYTES: u64 = 64;

type Bounds = super::pinned::Bounds;
type Envelope = super::pinned::Envelope;
type Budget = super::pinned::Budget;

/// The final byte ceiling of one call: the caller's `max_output_bytes` and the
/// bytes the JSON-RPC wire line adds around the tool result.
#[derive(Clone, Copy)]
struct Ceiling {
    max_output_bytes: u32,
    wire_overhead: u64,
}

impl Ceiling {
    /// The bytes left for the serialized MCP tool-result envelope.
    fn result_bytes(self) -> u64 {
        u64::from(self.max_output_bytes).saturating_sub(self.wire_overhead)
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
/// validated value. Either way the ceiling covers the whole wire line that
/// carries the result back under the caller's request id.
pub(super) fn call(
    server: &super::Server<'_>,
    input: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let bounds = if input.name == prolog::NAME {
        prolog::OUTPUT_BYTES
    } else {
        OUTPUT_BYTES
    };
    let mut ceiling = Ceiling {
        max_output_bytes: requested_ceiling(input.raw, bounds),
        wire_overhead: wire_overhead(input.id)?,
    };
    let result = match input.name {
        blast::NAME => blast::run(server, input.raw, &mut ceiling),
        QUERY_DATALOG => query_datalog(server, input.raw, &mut ceiling),
        _ => prolog::run(server, input.raw, &mut ceiling),
    };
    Ok(result.unwrap_or_else(|error| error_result(&error, ceiling, server.diagnostics)))
}

/// The bytes the wire line adds around a tool result answered under `id`:
/// `{"jsonrpc":"2.0","id":<id>,"result":` and `}` plus the newline.
fn wire_overhead(id: &serde_json::Value) -> Result<u64, (i64, &'static str)> {
    /// The serialized `null` result standing in for the tool result.
    const PLACEHOLDER_BYTES: u64 = 4;
    let line = serde_json::to_vec(&super::result_frame(id.clone(), serde_json::Value::Null))
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode result"))?;
    let line_bytes = u64::try_from(line.len().saturating_add(1))
        .map_err(|_| (super::INTERNAL_ERROR, "cannot encode result"))?;
    debug_assert!(line.ends_with(b"\"result\":null}"));
    Ok(line_bytes.saturating_sub(PLACEHOLDER_BYTES))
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
/// its wire line fits `ceiling`, else a fixed minimal document holding only
/// the error code and a fixed message, whose wire line fits the smallest
/// ceiling any reasoning tool accepts under the longest request id the
/// transport admits.
fn error_result(
    error: &mneme_api::ApiError,
    ceiling: Ceiling,
    diagnostics: &super::DiagnosticOutput,
) -> serde_json::Value {
    debug_assert!(ceiling.max_output_bytes >= OUTPUT_BYTES.min);
    let value = mneme_api::error_document_for(error);
    super::report_error_document(&value, diagnostics);
    let frame = super::tool_result(&document_text(&value), true);
    if let Ok(frame_bytes) = envelope_bytes(&frame)
        && frame_bytes <= ceiling.result_bytes()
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
    debug_assert!(envelope_bytes(&fallback).is_ok_and(|bytes| {
        bytes
            .saturating_add(super::MAX_RESPONSE_ID_BYTES)
            .saturating_add(MAX_WIRE_FRAMING_BYTES)
            <= u64::from(OUTPUT_BYTES.min)
    }));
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

/// Serialize `document` so that the wire line carrying its MCP tool-result
/// envelope stays within `ceiling`.
///
/// Rows are dropped from the end of the named arrays, in the given order,
/// until the text fits; every drop is counted under `output`, and a document
/// that lost rows no longer claims to be complete, exhaustive or to establish
/// absence. A document that cannot fit even without rows is refused.
fn fit(
    mut document: serde_json::Value,
    arrays: &[&str],
    ceiling: Ceiling,
) -> Result<String, mneme_api::ApiError> {
    let limit_bytes = ceiling.max_output_bytes;
    debug_assert!(!arrays.is_empty());
    debug_assert!(ceiling.result_bytes() <= u64::from(limit_bytes));
    let mut dropped = 0u64;
    loop {
        mark_output(&mut document, limit_bytes, dropped);
        let text = encode(&document)?;
        let result_bytes = envelope_bytes(&super::tool_result(&text, false))?;
        let Some(mut excess) = result_bytes
            .checked_sub(ceiling.result_bytes())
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

fn mark_output(document: &mut serde_json::Value, limit_bytes: u32, dropped: u64) {
    let Some(object) = document.as_object_mut() else {
        return;
    };
    object.insert(
        "output".to_owned(),
        serde_json::json!({ "max_output_bytes": limit_bytes, "dropped_rows": dropped, "truncated": dropped > 0 }),
    );
    debug_assert!(object.contains_key("output"));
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
    debug_assert_ne!(object.get("complete"), Some(&serde_json::Value::Bool(true)));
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
        // Every caller passes a validated `max_time_ms`, whose floor is one.
        debug_assert!(milliseconds > 0);
        let expired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        debug_assert!(!expired.load(std::sync::atomic::Ordering::Acquire));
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
    ceiling: &mut Ceiling,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::pinned::envelope(server.session, raw, DATALOG_FIELDS)?;
    let limits = DatalogLimits::parse(&envelope)?;
    ceiling.max_output_bytes = limits.max_output_bytes;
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
    refuse_unscoped_extents(&pinned, &bundle, (&envelope.scope, requested), &mut budget)?;
    if !budget.charge(0) || budget.remaining() == 0 {
        return Err(budget.exhausted());
    }
    debug_assert!(budget.remaining() > 0);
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
    debug_assert!(requested.is_none_or(|revision| revision == request.revision));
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
        *ceiling,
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
/// The three ledger reads are charged before they run, and a spent budget
/// refuses before any revision is looked up, so that refusal is the same for
/// every revision. The reads themselves are noninterruptible engine calls;
/// `revision_delta` loads the whole delta, foreign records included, before
/// the host scan. Only the delta's scoped records are then charged, once
/// authorization is decided, so a foreign delta's size never spends a
/// caller's budget and never tells a foreign revision from an unknown one.
fn authorize_revision(
    pinned: &super::pinned::Snapshot,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    budget: &mut Budget,
) -> Result<(), mneme_api::ApiError> {
    if !budget.charge(3) {
        return Err(budget.exhausted());
    }
    let workspace = &pinned.workspace;
    let commit = workspace
        .revision_commits_for(&std::collections::BTreeSet::from([revision]))
        .ok()
        .and_then(|commits| commits.get(&revision).map(|commit| commit.sequence));
    let parent = commit
        .and_then(|sequence| sequence.checked_sub(1))
        .and_then(|sequence| workspace.revision_at_sequence(sequence).ok().flatten());
    if commit.is_none() {
        debug_assert!(parent.is_none());
    }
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
    if !budget.charge_len(scoped) {
        return Err(budget.exhausted());
    }
    Ok(())
}

/// Engine boundary (`mneme-core@50aa72f`): `mneme_datalog::Service` loads its
/// own snapshot from the workspace and cannot evaluate over the pinned view.
/// Two of its extent families can carry a record identity the scoped view
/// lacks, where a rule could match on it or a row could name it:
///
/// - an assertion the pin withholds would reach the `assertion`, `denial` and
///   `hypothesis` extents with its value unfiltered;
/// - an in-scope oracle episode projects its typed target (from
///   `target-entity` or `target`, through one local reference, or the typed
///   verdict's hex target) into `verdict` without a membership check.
///
/// A bundle reading either family is refused, before Datalog runs, while the
/// evaluated revision holds such a record. Both checks depend only on
/// in-scope records, and a foreign and an absent identity fail the same
/// membership test, so the refusal never tells them apart.
fn refuse_unscoped_extents(
    pinned: &super::pinned::Snapshot,
    bundle: &mneme_datalog::RuleBundle,
    (scope, requested): (
        &mneme_core::ScopeId,
        Option<mneme_core::WorkspaceRevisionId>,
    ),
    budget: &mut Budget,
) -> Result<(), mneme_api::ApiError> {
    let reads = |extents: &[&str]| {
        bundle
            .base_predicates
            .keys()
            .any(|predicate| extents.contains(&predicate.as_str()))
    };
    let (reads_assertions, reads_verdicts) = (reads(&ASSERTION_EXTENTS), reads(&VERDICT_EXTENTS));
    if !(reads_assertions || reads_verdicts) {
        return Ok(());
    }
    debug_assert!(!bundle.base_predicates.is_empty());
    let evaluated;
    let computed;
    let (records, withheld) = match requested {
        None => (&pinned.view.snapshot().records, &pinned.withheld),
        Some(revision) => {
            evaluated = scoped_records(pinned, scope, revision, budget)?;
            computed = super::pinned::withheld_assertions(&evaluated, budget)?;
            (&evaluated, &computed)
        }
    };
    debug_assert!(records.iter().all(|record| record.scope == *scope));
    if reads_assertions && !withheld.is_empty() {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the rule bundle reads an assertion extent holding a value that names a record outside the scoped view",
        ));
    }
    if reads_verdicts && has_unscoped_verdict_target(records, withheld, budget)? {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "the rule bundle reads a verdict extent holding a target outside the scoped view",
        ));
    }
    Ok(())
}

/// The records of `scope` at an explicitly requested `revision`, charged
/// before any host step reads them. The snapshot load itself is a
/// noninterruptible engine call over every record of the revision.
fn scoped_records(
    pinned: &super::pinned::Snapshot,
    scope: &mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    budget: &mut Budget,
) -> Result<Vec<mneme_core::RecordEnvelope>, mneme_api::ApiError> {
    let mut snapshot = pinned
        .workspace
        .snapshot_at(revision, Some(pinned.generation))
        .map_err(mneme_api::ApiError::from_store)?;
    snapshot.records.retain(|record| record.scope == *scope);
    debug_assert!(snapshot.records.iter().all(|record| record.scope == *scope));
    if !budget.charge_len(snapshot.records.len()) {
        return Err(budget.exhausted());
    }
    Ok(snapshot.records)
}

/// Whether any oracle episode among `records` (the records of one scope)
/// projects a typed `verdict` target that is not a readable record of
/// `records`: foreign, absent, withheld or malformed alike. Every record is
/// charged before the scan.
fn has_unscoped_verdict_target(
    records: &[mneme_core::RecordEnvelope],
    withheld: &std::collections::BTreeSet<mneme_core::RecordId>,
    budget: &mut Budget,
) -> Result<bool, mneme_api::ApiError> {
    if !budget.charge_len(records.len()) {
        return Err(budget.exhausted());
    }
    let readable = records
        .iter()
        .map(|record| record.record_id)
        .filter(|id| !withheld.contains(id))
        .collect::<std::collections::BTreeSet<_>>();
    debug_assert!(readable.len() <= records.len());
    Ok(records
        .iter()
        .filter_map(verdict_target)
        .any(|target| target.is_none_or(|target| !readable.contains(&target))))
}

/// The typed record identity an oracle episode projects as its `verdict`
/// target, mirroring `mneme-datalog` `verdict::extract_target`: `None` for a
/// record that is no oracle episode or whose target is text, `Some(None)` for
/// a record-identity target that does not parse. Whether the episode also
/// carries an outcome is not checked, so the check can only refuse more.
fn verdict_target(record: &mneme_core::RecordEnvelope) -> Option<Option<mneme_core::RecordId>> {
    let verdict = oracle_episode(record)?;
    let typed = VERDICT_TARGET_MEMBERS
        .iter()
        .find_map(|member| record.payload.get(member).and_then(record_id_value));
    if let Some(value) = typed {
        return Some(mneme_core::RecordId::from_value(value, &mneme_core::Path::root()).ok());
    }
    let target = verdict?.target;
    mneme_core::RecordId::from_hex(&target).ok().map(Some)
}

/// `None` for a record the engine does not project into `verdict`, else its
/// typed oracle verdict when it carries one.
fn oracle_episode(
    record: &mneme_core::RecordEnvelope,
) -> Option<Option<mneme_core::OracleVerdict>> {
    if record.kind != mneme_core::RecordKind::Episode {
        return None;
    }
    let payload = &record.payload;
    let verdict = payload
        .get("oracle-verdict")
        .and_then(|value| mneme_core::OracleVerdict::from_value(value).ok());
    let is_oracle = payload
        .get("episode-type")
        .and_then(mneme_core::Value::as_symbol)
        .is_some_and(|symbol| symbol.as_str() == ORACLE_EPISODE_TYPE)
        || verdict.is_some()
        || payload
            .get("reproducibility-receipt")
            .is_some_and(|value| mneme_core::ReproducibilityReceipt::from_value(value).is_ok());
    is_oracle.then_some(verdict)
}

/// The `record-id` value `value` names directly or through one local
/// reference, as the engine reads a verdict target.
fn record_id_value(value: &mneme_core::Value) -> Option<&mneme_core::Value> {
    let mut current = value;
    for _ in 0..2 {
        let record = current.as_record()?;
        let label = record.label().as_symbol()?.as_str();
        if label == RECORD_ID_LABEL && record.fields().len() == 1 {
            return Some(current);
        }
        if label != LOCAL_REF_LABEL {
            return None;
        }
        current = record.fields().first()?;
    }
    None
}

/// Build the one-shot projection and query it; nothing is published.
fn evaluate(
    pinned: &mut super::pinned::Snapshot,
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
    debug_assert_eq!(rows.len(), result.rows.len());
    debug_assert!(rows.iter().all(serde_json::Value::is_object));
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
    debug_assert_eq!(properties.len(), 3);
    if let serde_json::Value::Object(extra) = extra {
        properties.extend(extra);
    }
    debug_assert!(properties.contains_key("scope"));
    serde_json::Value::Object(properties)
}

fn limit_schema(bounds: Bounds) -> serde_json::Value {
    serde_json::json!({ "type": "integer", "minimum": bounds.min, "maximum": bounds.max, "default": bounds.default })
}

fn query_datalog_tool() -> serde_json::Value {
    serde_json::json!({
        "name": QUERY_DATALOG,
        "description": "Contract version 1: one bounded read-only Datalog evaluation over the pinned authorized scope. The rule bundle is never published; rows, coverage, completeness and absence are reported. An explicit revision, the current head included, is served only when its commit added a record of the authorized scope; any other revision is uniformly unavailable, and omitting the revision serves the current scoped state. A bundle reading the assertion, denial or hypothesis extents is refused while the scope holds an assertion whose value names a record outside the scoped view, and a bundle reading the verdict or vault_verdict extents is refused while an oracle episode of the scope projects a verdict target outside the scoped view. max_work is one budget shared by the host steps (pinning, revision authorization, reported as host_work_used) and the evaluator (work). Caller limits may only lower the hard ceilings, and the complete JSON-RPC response line, success or error, never exceeds max_output_bytes.",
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
