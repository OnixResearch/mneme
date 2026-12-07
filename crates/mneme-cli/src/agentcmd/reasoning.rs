//! Bounded read-only reasoning MCP tools (#175).
//!
//! - `mneme_blast_radius`: a counterfactual retraction query. It removes one
//!   source, assertion or assumption from the pinned view in memory only and
//!   reports which current beliefs lose every independent corroboration root
//!   and which still keep one, using the engine's own explanation evidence,
//!   ancestry roots and minimal-support antichains. Nothing is written.
//! - `mneme_query_datalog`: one bounded Datalog evaluation over the pinned
//!   scope.
//! - `mneme_reason_prolog`: one bounded query through the sandboxed Prolog
//!   adapter of the shared API service.
//!
//! Every caller limit may lower, never raise, a hard MCP ceiling; a value above
//! the ceiling is refused. The session is reloaded and the one named scope is
//! authorized on every call, and results are released only under the pinned
//! eligibility generation.

const BLAST_RADIUS: &str = "mneme_blast_radius";
const QUERY_DATALOG: &str = "mneme_query_datalog";
const REASON_PROLOG: &str = "mneme_reason_prolog";

const BLAST_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "target_record_id",
    "as_of",
    "limits",
];
const DATALOG_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "revision",
    "bundle",
    "relation",
    "limits",
];
const PROLOG_FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "mode",
    "goal",
    "rules",
    "limits",
];

/// The `limits` member every reasoning tool accepts.
const LIMIT_FIELDS: &[&str] = &[
    "max_work",
    "max_rows",
    "max_depth",
    "max_time_ms",
    "max_solutions",
    "max_output_bytes",
];

const BLAST_WORK: Bounds = bounds(20_000, 100_000);
const BLAST_ROWS: Bounds = bounds(64, 256);
const BLAST_DEPTH: Bounds = bounds(8, 16);
const BLAST_TIME_MS: Bounds = bounds(2_000, 5_000);
const DATALOG_WORK: Bounds = bounds(10_000, 100_000);
const DATALOG_ROWS: Bounds = bounds(100, 1_000);
const DATALOG_DEPTH: Bounds = bounds(16, 32);
const DATALOG_TIME_MS: Bounds = bounds(1_000, 2_000);
const PROLOG_TIME_MS: Bounds = bounds(500, 2_000);
const PROLOG_SOLUTIONS: Bounds = bounds(16, 64);
const PROLOG_OUTPUT_BYTES: Bounds = bounds(16_384, 65_536);
/// Largest graph walk one explanation inside a blast-radius query may take.
const EXPLAIN_NODES: u64 = 4_096;
/// Datalog support witnesses kept per derived fact.
const DATALOG_SUPPORTS_PER_FACT: usize = 8;
const MAX_RELATION_BYTES: usize = 256;
const MAX_PROLOG_RULES: usize = 64;
const PROLOG_TERM_DEPTH: usize = 8;
const PROLOG_TERM_COLLECTION: usize = 16;
/// The two fixed image relations every Prolog profile may name.
const PROLOG_IMAGE_RELATIONS: [&str; 2] = ["assertion", "relation"];

type Bounds = super::context::Bounds;
type RootSet = std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RevisionId)>;

const fn bounds(default: u32, max: u32) -> Bounds {
    Bounds {
        default,
        min: 1,
        max,
    }
}

/// Whether `name` is one of the bounded reasoning tools.
pub(super) fn is_tool(name: &str) -> bool {
    matches!(name, BLAST_RADIUS | QUERY_DATALOG | REASON_PROLOG)
}

/// Execute one bounded reasoning tool call.
pub(super) fn call(
    server: &super::Server<'_>,
    input: super::ToolCall<'_>,
) -> Result<serde_json::Value, (i64, &'static str)> {
    let result = match input.name {
        BLAST_RADIUS => blast_radius(server, input.raw),
        QUERY_DATALOG => query_datalog(server, input.raw),
        _ => reason_prolog(server, input.raw),
    };
    match result {
        Ok(frame) => Ok(frame),
        Err(error) => super::structured_tool_error(error, server.diagnostics),
    }
}

/// The caller's `limits` object, with unknown members refused.
fn limits(
    envelope: &super::context::Envelope,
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

fn hex_roots(roots: &RootSet) -> Vec<serde_json::Value> {
    roots
        .iter()
        .map(|(source, revision)| {
            serde_json::json!({ "source_id": source.to_hex(), "source_revision": revision.to_hex() })
        })
        .collect()
}

/// Applied blast-radius ceilings.
#[derive(Clone, Copy)]
struct BlastLimits {
    max_work: u32,
    max_rows: u32,
    max_depth: u32,
    max_time_ms: u32,
}

impl BlastLimits {
    fn parse(envelope: &super::context::Envelope) -> Result<Self, mneme_api::ApiError> {
        let limits = limits(envelope)?;
        if limits.contains_key("max_solutions") || limits.contains_key("max_output_bytes") {
            return Err(mneme_api::ApiError::invalid(
                "blast radius accepts max_work, max_rows, max_depth and max_time_ms",
            ));
        }
        Ok(BlastLimits {
            max_work: super::context::bounded(&limits, "max_work", BLAST_WORK)?,
            max_rows: super::context::bounded(&limits, "max_rows", BLAST_ROWS)?,
            max_depth: super::context::bounded(&limits, "max_depth", BLAST_DEPTH)?,
            max_time_ms: super::context::bounded(&limits, "max_time_ms", BLAST_TIME_MS)?,
        })
    }

    fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "max_work": self.max_work,
            "max_rows": self.max_rows,
            "max_depth": self.max_depth,
            "max_time_ms": self.max_time_ms,
        })
    }
}

fn blast_radius(
    server: &super::Server<'_>,
    raw: &str,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::context::envelope(server.session, raw, BLAST_FIELDS)?;
    let limits = BlastLimits::parse(&envelope)?;
    let target_text = envelope
        .arguments
        .get("target_record_id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid("target_record_id must be a string"))?;
    let target = mneme_core::RecordId::from_hex(target_text)
        .map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))?;
    let at = super::context::timestamp(&envelope.arguments, "as_of")?;
    let pinned = super::context::pin(&envelope.session, server.cache, &envelope.scope)?;
    let kind = resolve_target(&pinned.view, &envelope.scope, target)?;
    let beliefs = pinned
        .view
        .current_beliefs(&mneme_memory::BeliefView {
            scope: envelope.scope.clone(),
            at,
            include_hypothetical: envelope.scope.class() == mneme_core::ScopeClass::Hypothesis,
            include_disputed: true,
        })
        .map_err(mneme_api::ApiError::from_memory)?;
    let deadline = Deadline::start(limits.max_time_ms);
    let mut analysis = Analysis::new(&pinned.view, target, limits, &deadline);
    let report = analysis.run(&beliefs);
    let document = serde_json::json!({
        "format": "mneme.blast-radius",
        "version": 1,
        "request_id": envelope.request_id,
        "scope": envelope.scope.to_string(),
        "target": { "record_id": target.to_hex(), "kind": kind.symbol() },
        "as_of": at.to_rfc3339(),
        "revision": pinned.view.revision().to_hex(),
        "eligibility_generation": pinned.generation,
        "mutated": false,
        "collapsing_conclusions": report.collapsing,
        "surviving_conclusions": report.surviving,
        "examined_conclusions": report.examined,
        "total_conclusions": beliefs.len(),
        "work_used": analysis.work,
        "limits": limits.to_json(),
        "truncation": analysis.truncation.to_json(),
        "complete": analysis.truncation.is_clear() && report.complete,
    });
    super::context::release(&pinned, &encode(&document)?)
}

/// The target must be a live, unsuppressed source or assertion in exactly the
/// authorized scope. A missing, forgotten, withdrawn or out-of-scope record is
/// refused with one indistinguishable error.
fn resolve_target(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    target: mneme_core::RecordId,
) -> Result<mneme_core::RecordKind, mneme_api::ApiError> {
    let Ok(record) = view.record(target) else {
        return Err(mneme_api::ApiError::missing());
    };
    if record.scope != *scope || view.suppression_for(record).is_some() {
        return Err(mneme_api::ApiError::missing());
    }
    match record.kind {
        mneme_core::RecordKind::SourceRevision | mneme_core::RecordKind::Assertion => {
            Ok(record.kind)
        }
        _ => Err(mneme_api::ApiError::invalid(
            "target_record_id must name a source, assertion or assumption record",
        )),
    }
}

/// A wall-clock bound that reads no ambient clock: a watchdog thread waits on
/// a bounded channel and raises the flag only when the wait times out. Dropping
/// the deadline disconnects the channel and ends the watchdog at once.
struct Deadline {
    expired: std::sync::Arc<std::sync::atomic::AtomicBool>,
    _stop: std::sync::mpsc::SyncSender<()>,
}

impl Deadline {
    fn start(milliseconds: u32) -> Self {
        let expired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (stop, wait) = std::sync::mpsc::sync_channel::<()>(1);
        let flag = std::sync::Arc::clone(&expired);
        let watchdog = std::thread::Builder::new()
            .name("mneme-blast-radius-deadline".to_owned())
            .spawn(move || {
                let timeout = std::time::Duration::from_millis(u64::from(milliseconds));
                if matches!(
                    wait.recv_timeout(timeout),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                ) {
                    flag.store(true, std::sync::atomic::Ordering::Release);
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
}

/// Which hard limit cut the analysis short.
#[derive(Default)]
struct Truncation {
    work: bool,
    rows: bool,
    depth: bool,
    time: bool,
    explanation: bool,
}

impl Truncation {
    fn is_clear(&self) -> bool {
        !(self.work || self.rows || self.depth || self.time || self.explanation)
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "work": self.work,
            "rows": self.rows,
            "depth": self.depth,
            "time": self.time,
            "explanation": self.explanation,
        })
    }
}

/// The counterfactual standing of one record once the target is retracted.
#[derive(Clone, Default)]
struct Survival {
    /// At least one support path avoids the target.
    survives: bool,
    /// Some support path runs through the target.
    referenced: bool,
    /// Every support path was evaluated within the limits.
    complete: bool,
    surviving_roots: RootSet,
    lost_roots: RootSet,
    decisions: std::collections::BTreeSet<mneme_core::RecordId>,
}

impl Survival {
    /// The retracted target itself.
    fn retracted() -> Self {
        Survival {
            complete: true,
            referenced: true,
            ..Survival::default()
        }
    }

    /// A non-assertion leaf, such as an episode, that does not depend on the
    /// target.
    fn independent() -> Self {
        Survival {
            survives: true,
            complete: true,
            ..Survival::default()
        }
    }

    /// Not evaluated: collapse is never claimed without a complete proof.
    fn unknown() -> Self {
        Survival {
            survives: true,
            ..Survival::default()
        }
    }
}

/// The reported rows of one blast-radius query.
#[derive(Default)]
struct Report {
    collapsing: Vec<serde_json::Value>,
    surviving: Vec<serde_json::Value>,
    examined: u64,
    complete: bool,
}

/// One bounded, memoised counterfactual walk over the pinned view.
struct Analysis<'v> {
    view: &'v mneme_memory::View,
    target: mneme_core::RecordId,
    limits: BlastLimits,
    deadline: &'v Deadline,
    memo: std::collections::BTreeMap<mneme_core::RecordId, Survival>,
    active: std::collections::BTreeSet<mneme_core::RecordId>,
    work: u64,
    truncation: Truncation,
}

impl<'v> Analysis<'v> {
    fn new(
        view: &'v mneme_memory::View,
        target: mneme_core::RecordId,
        limits: BlastLimits,
        deadline: &'v Deadline,
    ) -> Self {
        Analysis {
            view,
            target,
            limits,
            deadline,
            memo: std::collections::BTreeMap::new(),
            active: std::collections::BTreeSet::new(),
            work: 0,
            truncation: Truncation::default(),
        }
    }

    fn run(&mut self, beliefs: &[mneme_memory::AssertionView]) -> Report {
        let mut report = Report {
            complete: true,
            ..Report::default()
        };
        for belief in beliefs {
            let id = belief.record.record_id;
            if id == self.target {
                continue;
            }
            if self.is_exhausted() {
                break;
            }
            report.examined = report.examined.saturating_add(1);
            let survival = self.survival(id, 0);
            if !survival.referenced {
                continue;
            }
            let rows = report
                .collapsing
                .len()
                .saturating_add(report.surviving.len());
            if u64::try_from(rows).map_or(true, |rows| rows >= u64::from(self.limits.max_rows)) {
                self.truncation.rows = true;
                break;
            }
            report.complete &= survival.complete;
            let row = conclusion_json(belief, &survival);
            if survival.survives {
                report.surviving.push(row);
            } else {
                report.collapsing.push(row);
            }
        }
        report
    }

    /// Whether the work or time bound stops the walk, recording which.
    fn is_exhausted(&mut self) -> bool {
        if self.deadline.is_expired() {
            self.truncation.time = true;
        }
        if self.work >= u64::from(self.limits.max_work) {
            self.truncation.work = true;
        }
        self.truncation.time || self.truncation.work
    }

    fn survival(&mut self, id: mneme_core::RecordId, depth: u32) -> Survival {
        if id == self.target {
            return Survival::retracted();
        }
        if let Some(known) = self.memo.get(&id) {
            return known.clone();
        }
        if depth > self.limits.max_depth {
            self.truncation.depth = true;
            return Survival::unknown();
        }
        if self.active.contains(&id) || self.is_exhausted() {
            return Survival::unknown();
        }
        let result = match self.view.record(id).map(|record| record.kind) {
            Ok(mneme_core::RecordKind::Assertion) => self.assertion_survival(id, depth),
            Ok(_) => Survival::independent(),
            Err(_) => Survival::unknown(),
        };
        if result.complete {
            self.memo.insert(id, result.clone());
        }
        result
    }

    fn assertion_survival(&mut self, id: mneme_core::RecordId, depth: u32) -> Survival {
        let remaining = u64::from(self.limits.max_work).saturating_sub(self.work);
        let Ok(nodes) = usize::try_from(remaining.clamp(1, EXPLAIN_NODES)) else {
            return Survival::unknown();
        };
        let policy = mneme_memory::Policy {
            max_explanation_nodes: nodes,
            max_excerpt_bytes: 0,
        };
        let Ok(explanation) = self.view.explain(id, policy) else {
            return Survival::unknown();
        };
        self.work = self.work.saturating_add(explanation.visited_nodes.max(1));
        if explanation.truncated {
            self.truncation.explanation = true;
        }
        let mut survival = Survival {
            complete: !explanation.truncated,
            decisions: explanation
                .decisions
                .iter()
                .map(|decision| decision.record.record_id)
                .collect(),
            ..Survival::default()
        };
        self.direct_support(&explanation, &mut survival);
        self.active.insert(id);
        for set in &explanation.minimal_supports {
            self.derived_support(set, id, depth, &mut survival);
        }
        self.active.remove(&id);
        survival
    }

    /// Direct supporting evidence: it depends on the target when the target is
    /// the cited source or one of its ancestry roots.
    fn direct_support(&self, explanation: &mneme_memory::Explanation, survival: &mut Survival) {
        for item in &explanation.evidence {
            if item.inaccessible {
                survival.complete = false;
                continue;
            }
            let is_support = matches!(
                self.view.evidence(item.evidence),
                Ok(evidence) if evidence.relation == mneme_memory::SupportRelation::Supports
            );
            if !item.eligible || item.withdrawn || !is_support {
                continue;
            }
            let mut roots = item.ancestry_roots.clone();
            roots.insert((item.source, item.source_revision));
            if roots.iter().any(|(source, _)| *source == self.target) {
                survival.referenced = true;
                survival.lost_roots.extend(roots);
            } else {
                survival.survives = true;
                survival.surviving_roots.extend(roots);
            }
        }
    }

    /// One minimal-support alternative survives only when every leaf survives.
    fn derived_support(
        &mut self,
        set: &std::collections::BTreeSet<mneme_core::RecordId>,
        owner: mneme_core::RecordId,
        depth: u32,
        survival: &mut Survival,
    ) {
        if set.contains(&owner) {
            // `{owner}` is the direct-evidence alternative handled above.
            return;
        }
        let mut is_alive = true;
        let mut roots = RootSet::new();
        for leaf in set {
            let sub = self.survival(*leaf, depth.saturating_add(1));
            survival.referenced |= sub.referenced;
            survival.complete &= sub.complete;
            is_alive &= sub.survives;
            roots.extend(sub.surviving_roots);
            survival.lost_roots.extend(sub.lost_roots);
        }
        if is_alive {
            survival.survives = true;
            survival.surviving_roots.extend(roots);
        }
    }
}

fn conclusion_json(belief: &mneme_memory::AssertionView, survival: &Survival) -> serde_json::Value {
    serde_json::json!({
        "claim_id": belief.record.record_id.to_hex(),
        "revision_id": belief.record.revision_id.to_hex(),
        "subject": belief.subject.to_hex(),
        "predicate": belief.predicate,
        "lifecycle": belief.lifecycle.symbol(),
        "decisions": survival.decisions.iter().map(|id| id.to_hex()).collect::<Vec<_>>(),
        "surviving_roots": hex_roots(&survival.surviving_roots),
        "lost_roots": hex_roots(&survival.lost_roots),
        "complete": survival.complete,
    })
}

/// Applied Datalog ceilings.
#[derive(Clone, Copy)]
struct DatalogLimits {
    max_work: u32,
    max_rows: u32,
    max_depth: u32,
    max_time_ms: u32,
}

impl DatalogLimits {
    fn parse(envelope: &super::context::Envelope) -> Result<Self, mneme_api::ApiError> {
        let limits = limits(envelope)?;
        if limits.contains_key("max_solutions") || limits.contains_key("max_output_bytes") {
            return Err(mneme_api::ApiError::invalid(
                "Datalog accepts max_work, max_rows, max_depth and max_time_ms",
            ));
        }
        Ok(DatalogLimits {
            max_work: super::context::bounded(&limits, "max_work", DATALOG_WORK)?,
            max_rows: super::context::bounded(&limits, "max_rows", DATALOG_ROWS)?,
            max_depth: super::context::bounded(&limits, "max_depth", DATALOG_DEPTH)?,
            max_time_ms: super::context::bounded(&limits, "max_time_ms", DATALOG_TIME_MS)?,
        })
    }

    fn engine(self) -> Result<mneme_datalog::Limits, mneme_api::ApiError> {
        // The caller's row ceiling bounds the answer; the projection itself is
        // built under the hard row ceiling so a small answer limit does not
        // turn every base extent incomplete.
        Ok(mneme_datalog::Limits {
            max_work: u64::from(self.max_work),
            max_time_ms: u128::from(self.max_time_ms),
            max_result_rows: to_usize(DATALOG_ROWS.max)?,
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
        })
    }
}

fn query_datalog(
    server: &super::Server<'_>,
    raw: &str,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::context::envelope(server.session, raw, DATALOG_FIELDS)?;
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
    let pinned_revision = match envelope.arguments.get("revision") {
        Some(value) => Some(
            value
                .as_str()
                .and_then(|text| mneme_core::WorkspaceRevisionId::from_hex(text).ok())
                .ok_or_else(|| {
                    mneme_api::ApiError::invalid("revision must be a 32-hex workspace revision")
                })?,
        ),
        None => None,
    };
    let mut pinned = super::context::pin(&envelope.session, server.cache, &envelope.scope)?;
    let request = mneme_datalog::BuildRequest {
        actor: envelope.session.principal.clone(),
        scope: envelope.scope.clone(),
        revision: pinned_revision.unwrap_or_else(|| pinned.view.revision()),
        bundle,
        limits: limits.engine()?,
        publish: false,
        incomplete_extents: std::collections::BTreeSet::new(),
        cancellation: None,
        access: mneme_memory::Access::scopes([envelope.scope.clone()]),
        at: None,
    };
    let allow_stale = AllowStale(pinned_revision.is_some());
    let answer = Answer {
        relation,
        max_rows: to_usize(limits.max_rows)?,
        allow_stale,
    };
    let result = evaluate(&mut pinned, request, answer)?;
    if result.context.eligibility_generation != pinned.generation {
        return Err(super::context::stale());
    }
    let document = datalog_json(&envelope, limits, &result);
    super::context::release(&pinned, &encode(&document)?)
}

/// Build the one-shot projection and query it; nothing is published.
fn evaluate(
    pinned: &mut super::context::Pinned,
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
    envelope: &super::context::Envelope,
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

/// Applied Prolog ceilings.
#[derive(Clone, Copy)]
struct PrologLimits {
    max_time_ms: u32,
    max_solutions: u32,
    max_output_bytes: u32,
}

impl PrologLimits {
    fn parse(envelope: &super::context::Envelope) -> Result<Self, mneme_api::ApiError> {
        let limits = limits(envelope)?;
        if ["max_work", "max_rows", "max_depth"]
            .iter()
            .any(|name| limits.contains_key(*name))
        {
            return Err(mneme_api::ApiError::invalid(
                "Prolog accepts max_time_ms, max_solutions and max_output_bytes",
            ));
        }
        Ok(PrologLimits {
            max_time_ms: super::context::bounded(&limits, "max_time_ms", PROLOG_TIME_MS)?,
            max_solutions: super::context::bounded(&limits, "max_solutions", PROLOG_SOLUTIONS)?,
            max_output_bytes: super::context::bounded(
                &limits,
                "max_output_bytes",
                PROLOG_OUTPUT_BYTES,
            )?,
        })
    }

    fn to_value(self) -> mneme_core::Value {
        mneme_core::Value::symbol_dictionary([
            (
                mneme_core::Symbol::from("max-time-ms"),
                mneme_core::Value::integer(i64::from(self.max_time_ms)),
            ),
            (
                mneme_core::Symbol::from("max-solutions"),
                mneme_core::Value::integer(i64::from(self.max_solutions)),
            ),
            (
                mneme_core::Symbol::from("max-output-bytes"),
                mneme_core::Value::integer(i64::from(self.max_output_bytes)),
            ),
        ])
    }

    fn profile(self) -> Result<mneme_prolog::ProfileLimits, mneme_api::ApiError> {
        Ok(mneme_prolog::ProfileLimits {
            max_time_ms: u64::from(self.max_time_ms),
            max_solutions: to_usize(self.max_solutions)?,
            max_output_bytes: to_usize(self.max_output_bytes)?,
            max_term_depth: PROLOG_TERM_DEPTH,
            max_rule_count: MAX_PROLOG_RULES,
        })
    }
}

fn reason_prolog(
    server: &super::Server<'_>,
    raw: &str,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::context::envelope(server.session, raw, PROLOG_FIELDS)?;
    let limits = PrologLimits::parse(&envelope)?;
    let query = prolog_query(&envelope, limits)?;
    let names = predicate_names(&query);
    if let Some(name) = names
        .iter()
        .find(|name| mneme_prolog::is_forbidden_predicate(name))
    {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Denied,
            format!(
                "predicate {name} is forbidden: no clause-store, filesystem, network or side-effect predicates"
            ),
        ));
    }
    let engine = configured_engine().ok_or_else(|| {
        mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Unavailable,
            "Prolog is unavailable: MNEME_SCRYER_PROLOG does not name an engine executable",
        )
    })?;
    let metadata = capability_metadata(&engine, names, limits)?;
    let service = mneme_api::ApiService::new(envelope.session.clone())
        .with_record_cache(server.cache.clone())
        .with_prolog(engine, metadata)?;
    let response = service.execute(&mneme_api::ApiCommand::ReasonQuery {
        request_id: envelope.request_id.clone(),
        scope: envelope.scope.clone(),
        query: Box::new(query),
    });
    if !response.ok {
        super::report_error_document(&response.value, server.diagnostics);
    }
    let text =
        serde_json::to_string(&mneme_core::encode_document(&response.value)).map_err(|_| {
            mneme_api::ApiError::new(mneme_api::ApiErrorCode::Failed, "cannot encode result")
        })?;
    Ok(super::tool_result(&text, !response.ok))
}

/// Lower the tagged goal and rules through the shared API command decoder,
/// then mark every goal variable as an output.
fn prolog_query(
    envelope: &super::context::Envelope,
    limits: PrologLimits,
) -> Result<mneme_api::ReasonQuery, mneme_api::ApiError> {
    let arguments = &envelope.arguments;
    let goal = arguments
        .get("goal")
        .ok_or_else(|| mneme_api::ApiError::invalid("goal is required"))?;
    let goal = mneme_core::decode_nested_value(goal, &mneme_core::Path::root().named("goal"), 2)
        .map_err(mneme_api::ApiError::from_diagnostic)?;
    let rules = prolog_rules(arguments.get("rules"))?;
    let mode = match arguments.get("mode") {
        Some(mode) => mode
            .as_str()
            .ok_or_else(|| mneme_api::ApiError::invalid("mode must be a string"))?,
        None => "find-one",
    };
    let payload = mneme_core::Value::symbol_dictionary([
        (mneme_core::Symbol::from("scope"), envelope.scope.to_value()),
        (
            mneme_core::Symbol::from("mode"),
            mneme_core::Value::symbol(mode),
        ),
        (mneme_core::Symbol::from("goal"), goal),
        (
            mneme_core::Symbol::from("variables"),
            mneme_core::Value::sequence(Vec::new()),
        ),
        (
            mneme_core::Symbol::from("rules"),
            mneme_core::Value::sequence(rules),
        ),
        (
            mneme_core::Symbol::from("assumptions"),
            mneme_core::Value::sequence(Vec::new()),
        ),
        (
            mneme_core::Symbol::from("features"),
            mneme_core::Value::sequence(vec![mneme_core::Value::symbol("positive-query")]),
        ),
        (mneme_core::Symbol::from("limits"), limits.to_value()),
    ]);
    let mneme_api::ApiCommand::ReasonQuery { query, .. } =
        mneme_api::ApiCommand::from_value(&reason_command(envelope, payload)?)?
    else {
        return Err(mneme_api::ApiError::invalid(
            "goal did not lower to a reasoning query",
        ));
    };
    let mut query = *query;
    query.variables = mneme_prolog::goal_variables(&query.goal)
        .into_iter()
        .map(|name| mneme_prolog::QueryVariable {
            name,
            role: mneme_prolog::VariableRole::Output,
        })
        .collect();
    Ok(query)
}

/// The versioned `reason.query` command document around one payload.
fn reason_command(
    envelope: &super::context::Envelope,
    payload: mneme_core::Value,
) -> Result<mneme_core::Value, mneme_api::ApiError> {
    let version = i64::try_from(mneme_api::COMMAND_VERSION)
        .map_err(|_| mneme_api::ApiError::invalid("command version is out of range"))?;
    Ok(mneme_core::Value::symbol_dictionary([
        (
            mneme_core::Symbol::from("format"),
            mneme_core::Value::string(mneme_api::COMMAND_FORMAT),
        ),
        (
            mneme_core::Symbol::from("version"),
            mneme_core::Value::integer(version),
        ),
        (
            mneme_core::Symbol::from("request-id"),
            mneme_core::Value::string(envelope.request_id.clone()),
        ),
        (
            mneme_core::Symbol::from("operation"),
            mneme_core::Value::symbol("reason.query"),
        ),
        (mneme_core::Symbol::from("payload"), payload),
    ]))
}

fn prolog_rules(
    rules: Option<&serde_json::Value>,
) -> Result<Vec<mneme_core::Value>, mneme_api::ApiError> {
    let Some(rules) = rules else {
        return Ok(Vec::new());
    };
    let rules = rules.as_array().ok_or_else(|| {
        mneme_api::ApiError::invalid("rules must be an array of tagged rule values")
    })?;
    if rules.len() > MAX_PROLOG_RULES {
        return Err(mneme_api::ApiError::new(
            mneme_api::ApiErrorCode::Limit,
            "rules exceed the hard MCP ceiling of 64",
        ));
    }
    rules
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let path = mneme_core::Path::root().named("rules").index(index);
            mneme_core::decode_nested_value(rule, &path, 3)
                .map_err(mneme_api::ApiError::from_diagnostic)
        })
        .collect()
}

/// Every predicate and functor name the goal and rules use.
fn predicate_names(query: &mneme_api::ReasonQuery) -> std::collections::BTreeSet<String> {
    let mut atoms = vec![&query.goal];
    for rule in &query.rules {
        atoms.push(&rule.head);
        for literal in &rule.body {
            match literal {
                mneme_prolog::Literal::Positive(atom) | mneme_prolog::Literal::Negative(atom) => {
                    atoms.push(atom);
                }
            }
        }
    }
    let mut names = std::collections::BTreeSet::new();
    let mut pending = Vec::with_capacity(atoms.len());
    for atom in atoms {
        names.insert(atom.predicate.clone());
        pending.extend(atom.terms.iter());
    }
    while let Some(term) = pending.pop() {
        match term {
            mneme_prolog::Term::Compound { functor, args } => {
                names.insert(functor.clone());
                pending.extend(args.iter());
            }
            mneme_prolog::Term::List(items) => pending.extend(items.iter()),
            mneme_prolog::Term::Integer(_)
            | mneme_prolog::Term::String(_)
            | mneme_prolog::Term::Symbol(_)
            | mneme_prolog::Term::Variable(_)
            | mneme_prolog::Term::Reference { .. } => {}
        }
    }
    names
}

/// The host-configured engine: the same `MNEME_SCRYER_PROLOG` boundary the
/// `mneme memory prove` command uses. A request never names an executable.
fn configured_engine() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("MNEME_SCRYER_PROLOG")?;
    let path = std::path::PathBuf::from(path);
    path.is_file().then_some(path)
}

/// A positive-only profile allowing exactly the request's own names and the
/// two fixed image relations.
fn capability_metadata(
    engine: &std::path::Path,
    mut allowed: std::collections::BTreeSet<String>,
    limits: PrologLimits,
) -> Result<mneme_prolog::CapabilityMetadata, mneme_api::ApiError> {
    allowed.extend(PROLOG_IMAGE_RELATIONS.iter().map(|name| (*name).to_owned()));
    let name = engine
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(mneme_prolog::CapabilityMetadata {
        adapter_version: "1".to_owned(),
        profile: "positive-minimal/v1".to_owned(),
        engine: Some(mneme_prolog::EngineIdentity {
            name: if name.contains("scryer") {
                "scryer-prolog".to_owned()
            } else {
                name
            },
            version: "0.10.0".to_owned(),
            source_revision: "nixpkgs-pinned".to_owned(),
        }),
        state: mneme_prolog::CapabilityState::Enabled,
        features: std::collections::BTreeSet::from([mneme_prolog::Feature::PositiveQuery]),
        allowed_predicates: allowed,
        limits: limits.profile()?,
        terms: mneme_prolog::TermProfile {
            max_depth: PROLOG_TERM_DEPTH,
            max_collection: PROLOG_TERM_COLLECTION,
            references_allowed: false,
        },
    })
}

/// The `tools/list` contracts for the bounded reasoning tools.
pub(super) fn tools() -> Vec<serde_json::Value> {
    vec![
        blast_radius_tool(),
        query_datalog_tool(),
        reason_prolog_tool(),
    ]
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

fn blast_radius_tool() -> serde_json::Value {
    serde_json::json!({
        "name": BLAST_RADIUS,
        "description": "Contract version 1: read-only counterfactual retraction. Given one source, assertion or assumption in the authorized scope, report current beliefs that would lose every independent corroboration root (collapsing_conclusions) and those that keep at least one (surviving_conclusions), with exact provenance roots and completeness under hard work/row/depth/time ceilings. Nothing is written; forgotten, withdrawn and out-of-scope targets are refused.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["contract_version", "request_id", "scope", "target_record_id"],
            "properties": envelope_properties(serde_json::json!({
                "target_record_id": { "type": "string", "pattern": "^[0-9a-f]{32}$" },
                "as_of": { "type": "string", "format": "date-time" },
                "limits": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "max_work": limit_schema(BLAST_WORK),
                        "max_rows": limit_schema(BLAST_ROWS),
                        "max_depth": limit_schema(BLAST_DEPTH),
                        "max_time_ms": limit_schema(BLAST_TIME_MS)
                    }
                }
            }))
        }
    })
}

fn query_datalog_tool() -> serde_json::Value {
    serde_json::json!({
        "name": QUERY_DATALOG,
        "description": "Contract version 1: one bounded read-only Datalog evaluation over the pinned authorized scope. The rule bundle is never published; rows, coverage, completeness and absence are reported. Caller limits may only lower the hard ceilings.",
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
                        "max_time_ms": limit_schema(DATALOG_TIME_MS)
                    }
                }
            }))
        }
    })
}

fn reason_prolog_tool() -> serde_json::Value {
    serde_json::json!({
        "name": REASON_PROLOG,
        "description": "Contract version 1: one bounded read-only Prolog query through the sandboxed positive-only adapter over the pinned authorized scope. Clause-store, filesystem, network and side-effect predicates are refused; when the host has no engine configured the result is a typed unavailable error.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["contract_version", "request_id", "scope", "goal"],
            "properties": envelope_properties(serde_json::json!({
                "mode": { "type": "string", "enum": ["ground-test", "find-one", "enumerate", "collect"], "default": "find-one" },
                "goal": { "type": "object", "description": "Tagged reasoning atom value { predicate, terms }." },
                "rules": { "type": "array", "maxItems": MAX_PROLOG_RULES, "items": { "type": "object" } },
                "limits": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "max_time_ms": limit_schema(PROLOG_TIME_MS),
                        "max_solutions": limit_schema(PROLOG_SOLUTIONS),
                        "max_output_bytes": limit_schema(PROLOG_OUTPUT_BYTES)
                    }
                }
            }))
        }
    })
}
