//! `mneme_blast_radius`: a counterfactual retraction over the pinned
//! single-scope view. Nothing is written.
//!
//! The view's records form one finite support hypergraph, built as retention's
//! well-founded withdrawal builds it (`mneme-retention`
//! `contraction::compute_grounded_set`): a source without a foreign parent,
//! an episode without dependencies and every record kind that needs no support
//! are grounded leaves; a derived source depends on its parent; an episode on
//! its source and related records; evidence on its source and ancestry; a
//! complete derivation on all of its premises; an unretracted assertion on any
//! one of its supporting evidence records or concluding derivations. A record
//! already withdrawn is not a node, and a premise outside the scoped view never
//! grounds. Groundedness is the least fixpoint from the leaves, so an
//! unfounded support cycle never grounds.
//!
//! Retracting the target removes it from the graph. A current belief in the
//! target's transitive dependency closure, with every intermediate record
//! kept, is collapsing when it was grounded before and is not after,
//! surviving when it is still grounded (its witness roots are reported), and
//! unknown when a limit or an unreadable record left its standing undecided.

pub(super) const NAME: &str = "mneme_blast_radius";

const FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "target_record_id",
    "as_of",
    "limits",
];
const WORK: super::Bounds = super::bounds(20_000, 100_000);
const ROWS: super::Bounds = super::bounds(64, 256);
const DEPTH: super::Bounds = super::bounds(8, 16);
const TIME_MS: super::Bounds = super::bounds(2_000, 5_000);
/// Longest own-revision chain followed to find a derived source's parent.
const MAX_SOURCE_CHAIN: u32 = 1_024;

type RecordId = mneme_core::RecordId;
type Node = usize;
type RootSet = std::collections::BTreeSet<(RecordId, mneme_core::RevisionId)>;

/// Applied blast-radius ceilings.
#[derive(Clone, Copy)]
struct Limits {
    max_work: u32,
    max_rows: u32,
    max_depth: u32,
    max_time_ms: u32,
    max_output_bytes: u32,
}

impl Limits {
    fn parse(envelope: &super::Envelope) -> Result<Self, mneme_api::ApiError> {
        let limits = super::limits(
            envelope,
            &["max_solutions"],
            "blast radius accepts max_work, max_rows, max_depth, max_time_ms and max_output_bytes",
        )?;
        let bounded = super::super::pinned::bounded;
        Ok(Limits {
            max_work: bounded(&limits, "max_work", WORK)?,
            max_rows: bounded(&limits, "max_rows", ROWS)?,
            max_depth: bounded(&limits, "max_depth", DEPTH)?,
            max_time_ms: bounded(&limits, "max_time_ms", TIME_MS)?,
            max_output_bytes: bounded(&limits, "max_output_bytes", super::OUTPUT_BYTES)?,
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

pub(super) fn run(
    server: &super::super::Server<'_>,
    raw: &str,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::super::pinned::envelope(server.session, raw, FIELDS)?;
    let limits = Limits::parse(&envelope)?;
    let target = target_id(&envelope)?;
    let at = super::super::pinned::timestamp(&envelope.arguments, "as_of")?;
    // The deadline covers the pin and the belief enumeration too.
    let deadline = super::Deadline::start(limits.max_time_ms);
    let pinned = super::super::pinned::pin(&envelope.session, server.cache, &envelope.scope)?;
    let kind = resolve_target(&pinned.view, target)?;
    let beliefs = scoped_beliefs(&pinned, &envelope.scope, at)?;
    let mut meter = Meter {
        limit: u64::from(limits.max_work),
        work: 0,
        deadline: &deadline,
        truncation: Truncation::default(),
    };
    meter.charge(beliefs.len());
    let report = analyse(&pinned.view, target, &beliefs, limits, &mut meter);
    let is_complete = meter.truncation.is_clear() && report.is_decided();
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
        "unknown_conclusions": report.unknown,
        "examined_conclusions": report.examined,
        "unexamined_conclusions": report.unexamined,
        "total_conclusions": beliefs.len(),
        "work_used": meter.work,
        "limits": limits.to_json(),
        "truncation": meter.truncation.to_json(),
        "complete": is_complete,
    });
    let text = super::fit(
        document,
        &[
            "unknown_conclusions",
            "surviving_conclusions",
            "collapsing_conclusions",
        ],
        limits.max_output_bytes,
    )?;
    pinned.release(server, &text)
}

fn target_id(envelope: &super::Envelope) -> Result<RecordId, mneme_api::ApiError> {
    let text = envelope
        .arguments
        .get("target_record_id")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| mneme_api::ApiError::invalid("target_record_id must be a string"))?;
    RecordId::from_hex(text).map_err(|message| mneme_api::ApiError::invalid(message.to_owned()))
}

/// The target must be a live, unsuppressed source or assertion of the scoped
/// view. A missing, forgotten, withdrawn or out-of-scope record is refused
/// with one indistinguishable error.
fn resolve_target(
    view: &mneme_memory::View,
    target: RecordId,
) -> Result<mneme_core::RecordKind, mneme_api::ApiError> {
    let Ok(record) = view.record(target) else {
        return Err(mneme_api::ApiError::missing());
    };
    if view.suppression_for(record).is_some() {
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

/// Current beliefs of the scope whose subject is in the scoped view; a belief
/// about a foreign or absent subject is skipped before it is counted.
fn scoped_beliefs(
    pinned: &super::super::pinned::Pinned,
    scope: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
) -> Result<Vec<mneme_memory::AssertionView>, mneme_api::ApiError> {
    let mut beliefs = pinned
        .view
        .current_beliefs(&mneme_memory::BeliefView {
            scope: scope.clone(),
            at,
            include_hypothetical: scope.class() == mneme_core::ScopeClass::Hypothesis,
            include_disputed: true,
        })
        .map_err(mneme_api::ApiError::from_memory)?;
    beliefs.retain(|belief| pinned.has_record(belief.subject));
    Ok(beliefs)
}

/// Which limit or defect left part of the analysis undecided.
#[derive(Default)]
struct Truncation {
    work: bool,
    rows: bool,
    depth: bool,
    time: bool,
    unreadable: bool,
}

impl Truncation {
    fn is_clear(&self) -> bool {
        !(self.work || self.rows || self.depth || self.time || self.unreadable)
    }

    /// Why an undecided conclusion is undecided.
    fn reason(&self) -> &'static str {
        if self.time {
            "time"
        } else if self.work {
            "work"
        } else if self.unreadable {
            "unreadable"
        } else {
            "depth"
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "work": self.work,
            "rows": self.rows,
            "depth": self.depth,
            "time": self.time,
            "unreadable": self.unreadable,
        })
    }
}

/// Work and wall-clock accounting: every unit is charged before it is spent.
struct Meter<'d> {
    limit: u64,
    work: u64,
    deadline: &'d super::Deadline,
    truncation: Truncation,
}

impl Meter<'_> {
    /// Charge `units`; false once the work or time limit is spent.
    fn charge(&mut self, units: usize) -> bool {
        self.work = self.work.saturating_add(units as u64);
        if self.work > self.limit {
            self.truncation.work = true;
        }
        if self.deadline.is_expired() {
            self.truncation.time = true;
        }
        !(self.truncation.work || self.truncation.time)
    }
}

/// One conjunctive support: the target grounds once every premise is
/// grounded. An absent premise is `None` and never grounds.
struct Edge {
    target: Node,
    premises: Vec<Option<Node>>,
}

/// The support hypergraph of the scoped view.
struct Graph {
    ids: Vec<RecordId>,
    index: std::collections::BTreeMap<RecordId, Node>,
    leaves: Vec<bool>,
    edges: Vec<Edge>,
    /// The edges naming each node as a premise.
    uses: Vec<Vec<usize>>,
}

/// The supports one record declares.
enum Supports {
    Leaf,
    Alternatives(Vec<Vec<RecordId>>),
}

impl Graph {
    /// Build the hypergraph, or `None` when the meter ran out first.
    fn build(view: &mneme_memory::View, meter: &mut Meter<'_>) -> Option<Self> {
        let records = view
            .snapshot()
            .records
            .iter()
            .filter(|record| !is_withdrawn(view, record))
            .collect::<Vec<_>>();
        if !meter.charge(records.len()) {
            return None;
        }
        let ids = records
            .iter()
            .map(|record| record.record_id)
            .collect::<Vec<_>>();
        let index = ids
            .iter()
            .enumerate()
            .map(|(node, id)| (*id, node))
            .collect::<std::collections::BTreeMap<_, _>>();
        let conclusions = derivations_by_conclusion(view, &records);
        let mut graph = Graph {
            leaves: vec![false; ids.len()],
            uses: vec![Vec::new(); ids.len()],
            ids,
            index,
            edges: Vec::new(),
        };
        for (node, record) in records.iter().enumerate() {
            match supports(view, record, &conclusions) {
                Ok(Supports::Leaf) => graph.leaves[node] = true,
                Ok(Supports::Alternatives(alternatives)) => {
                    let premises = alternatives.iter().map(Vec::len).sum::<usize>();
                    if !meter.charge(premises.saturating_add(1)) {
                        return None;
                    }
                    for alternative in alternatives {
                        graph.push_edge(node, &alternative);
                    }
                }
                Err(_) => meter.truncation.unreadable = true,
            }
        }
        Some(graph)
    }

    fn push_edge(&mut self, target: Node, premises: &[RecordId]) {
        let edge = self.edges.len();
        let premises = premises
            .iter()
            .map(|premise| self.index.get(premise).copied())
            .collect::<Vec<_>>();
        for premise in premises.iter().flatten() {
            self.uses[*premise].push(edge);
        }
        self.edges.push(Edge { target, premises });
    }
}

fn is_withdrawn(view: &mneme_memory::View, record: &mneme_core::RecordEnvelope) -> bool {
    view.suppression_for(record)
        .is_some_and(|suppression| suppression.mode == mneme_store::SuppressionMode::Withdrawn)
}

fn derivations_by_conclusion(
    view: &mneme_memory::View,
    records: &[&mneme_core::RecordEnvelope],
) -> std::collections::BTreeMap<RecordId, Vec<RecordId>> {
    let mut conclusions = std::collections::BTreeMap::<RecordId, Vec<RecordId>>::new();
    for record in records {
        if record.kind == mneme_core::RecordKind::Derivation
            && let Ok(derivation) = view.derivation(record.record_id)
        {
            conclusions
                .entry(derivation.conclusion)
                .or_default()
                .push(record.record_id);
        }
    }
    conclusions
}

/// The supports `record` declares, as retention's hypergraph reads them.
fn supports(
    view: &mneme_memory::View,
    record: &mneme_core::RecordEnvelope,
    conclusions: &std::collections::BTreeMap<RecordId, Vec<RecordId>>,
) -> mneme_memory::Result<Supports> {
    let id = record.record_id;
    Ok(match record.kind {
        mneme_core::RecordKind::SourceRevision => match foreign_parent(view, id)? {
            None => Supports::Leaf,
            Some(parent) => Supports::Alternatives(vec![vec![parent]]),
        },
        mneme_core::RecordKind::Episode => {
            let episode = view.episode(id)?;
            let mut needs = episode.source.into_iter().collect::<Vec<_>>();
            needs.extend(episode.related.iter().copied());
            if needs.is_empty() {
                Supports::Leaf
            } else {
                Supports::Alternatives(vec![needs])
            }
        }
        mneme_core::RecordKind::Evidence => {
            let evidence = view.evidence(id)?;
            let mut needs = vec![evidence.source];
            needs.extend(evidence.ancestry.iter().copied());
            Supports::Alternatives(vec![needs])
        }
        mneme_core::RecordKind::Derivation => {
            let derivation = view.derivation(id)?;
            let is_grounding = !derivation.premises.is_empty() && derivation.is_complete();
            Supports::Alternatives(if is_grounding {
                vec![derivation.premises.iter().copied().collect()]
            } else {
                Vec::new()
            })
        }
        mneme_core::RecordKind::Assertion => assertion_supports(view, id, conclusions)?,
        _ => Supports::Leaf,
    })
}

/// An unretracted assertion is supported by any one of its supporting
/// evidence records or concluding derivations.
fn assertion_supports(
    view: &mneme_memory::View,
    id: RecordId,
    conclusions: &std::collections::BTreeMap<RecordId, Vec<RecordId>>,
) -> mneme_memory::Result<Supports> {
    let assertion = view.assertion(id)?;
    if assertion.lifecycle == mneme_core::Lifecycle::Retracted {
        return Ok(Supports::Alternatives(Vec::new()));
    }
    let mut alternatives = assertion
        .evidence
        .iter()
        .filter(|evidence| {
            view.evidence(**evidence).is_ok_and(|evidence| {
                evidence.relation == mneme_memory::SupportRelation::Supports
                    && evidence.assertion == id
            })
        })
        .map(|evidence| vec![*evidence])
        .collect::<Vec<_>>();
    if let Some(derivations) = conclusions.get(&id) {
        alternatives.extend(derivations.iter().map(|derivation| vec![*derivation]));
    }
    Ok(Supports::Alternatives(alternatives))
}

/// The first parent of a source outside its own record: a correction derives
/// from an earlier revision of the same record, so that chain is followed.
fn foreign_parent(
    view: &mneme_memory::View,
    record: RecordId,
) -> mneme_memory::Result<Option<RecordId>> {
    let mut source = view.source(record)?;
    for _ in 0..MAX_SOURCE_CHAIN {
        match source.derived_from {
            Some(parent) if parent.source() == record => {
                source = view.source_at(parent.source(), parent.revision())?;
            }
            Some(parent) => return Ok(Some(parent.source())),
            None => return Ok(None),
        }
    }
    Err(mneme_memory::EvidenceError::Truncated)
}

/// One least-fixpoint groundedness run.
struct Grounding {
    grounded: Vec<bool>,
    /// The edge that grounded each node, for witness roots.
    via: Vec<Option<usize>>,
    complete: bool,
}

/// Ground the graph from its leaves, with `excluded` retracted.
fn ground(graph: &Graph, excluded: Option<Node>, meter: &mut Meter<'_>) -> Grounding {
    let mut grounded = graph.leaves.clone();
    if let Some(node) = excluded {
        grounded[node] = false;
    }
    let mut via = vec![None; grounded.len()];
    for _ in 0..=grounded.len() {
        if !meter.charge(graph.edges.len().max(1)) {
            return Grounding {
                grounded,
                via,
                complete: false,
            };
        }
        let mut is_changed = false;
        for (index, edge) in graph.edges.iter().enumerate() {
            if grounded[edge.target] || Some(edge.target) == excluded {
                continue;
            }
            if edge
                .premises
                .iter()
                .all(|premise| premise.is_some_and(|premise| grounded[premise]))
            {
                grounded[edge.target] = true;
                via[edge.target] = Some(index);
                is_changed = true;
            }
        }
        if !is_changed {
            break;
        }
    }
    Grounding {
        grounded,
        via,
        complete: true,
    }
}

/// The target's transitive dependents with their layer, every intermediate
/// record kept, walked to at most `max_depth` layers.
struct Closure {
    depth: std::collections::BTreeMap<Node, u32>,
    complete: bool,
}

fn closure(graph: &Graph, target: Node, max_depth: u32, meter: &mut Meter<'_>) -> Closure {
    let mut depth = std::collections::BTreeMap::from([(target, 0u32)]);
    let mut frontier = vec![target];
    let mut layer = 0u32;
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for node in &frontier {
            if !meter.charge(graph.uses[*node].len().max(1)) {
                return Closure {
                    depth,
                    complete: false,
                };
            }
            for edge in &graph.uses[*node] {
                let dependent = graph.edges[*edge].target;
                if depth.contains_key(&dependent) || next.contains(&dependent) {
                    continue;
                }
                if layer >= max_depth {
                    meter.truncation.depth = true;
                    return Closure {
                        depth,
                        complete: false,
                    };
                }
                next.push(dependent);
            }
        }
        layer = layer.saturating_add(1);
        for node in &next {
            depth.insert(*node, layer);
        }
        frontier = next;
    }
    Closure {
        depth,
        complete: true,
    }
}

/// The reported rows of one blast-radius query.
#[derive(Default)]
struct Report {
    collapsing: Vec<serde_json::Value>,
    surviving: Vec<serde_json::Value>,
    unknown: Vec<serde_json::Value>,
    examined: u64,
    unexamined: u64,
}

impl Report {
    fn is_decided(&self) -> bool {
        self.unknown.is_empty() && self.unexamined == 0
    }

    fn rows(&self) -> usize {
        self.collapsing
            .len()
            .saturating_add(self.surviving.len())
            .saturating_add(self.unknown.len())
    }
}

/// Everything one belief is classified against.
struct Analysis<'a> {
    view: &'a mneme_memory::View,
    graph: &'a Graph,
    before: Grounding,
    after: Grounding,
    closure: Closure,
}

fn analyse(
    view: &mneme_memory::View,
    target: RecordId,
    beliefs: &[mneme_memory::AssertionView],
    limits: Limits,
    meter: &mut Meter<'_>,
) -> Report {
    let mut report = Report::default();
    let Some(graph) = Graph::build(view, meter) else {
        report.unexamined = beliefs.len() as u64;
        return report;
    };
    let Some(node) = graph.index.get(&target).copied() else {
        report.unexamined = beliefs.len() as u64;
        meter.truncation.unreadable = true;
        return report;
    };
    let before = ground(&graph, None, meter);
    let after = ground(&graph, Some(node), meter);
    let closure = closure(&graph, node, limits.max_depth, meter);
    let analysis = Analysis {
        view,
        graph: &graph,
        before,
        after,
        closure,
    };
    for (position, belief) in beliefs.iter().enumerate() {
        if belief.record.record_id == target {
            continue;
        }
        if report.rows() >= limits.max_rows as usize {
            meter.truncation.rows = true;
            report.unexamined = beliefs.len().saturating_sub(position) as u64;
            break;
        }
        report.examined = report.examined.saturating_add(1);
        analysis.classify(belief, &mut report, meter);
    }
    report
}

impl Analysis<'_> {
    /// Whether collapse can be decided: both fixpoints ran to completion over
    /// a fully readable graph.
    fn is_exact(&self, meter: &Meter<'_>) -> bool {
        self.before.complete && self.after.complete && !meter.truncation.unreadable
    }

    fn classify(
        &self,
        belief: &mneme_memory::AssertionView,
        report: &mut Report,
        meter: &mut Meter<'_>,
    ) {
        let Some(node) = self.graph.index.get(&belief.record.record_id).copied() else {
            return;
        };
        let depth = self.closure.depth.get(&node).copied();
        let is_exact = self.is_exact(meter);
        let is_changed = self.before.grounded[node] != self.after.grounded[node];
        match depth {
            Some(depth) if self.after.grounded[node] => {
                let (roots, is_whole) = self.witness_roots(&self.after, node, meter);
                let mut row = conclusion_json(belief, Some(depth));
                insert(&mut row, "surviving_roots", hex_roots(&roots));
                insert(&mut row, "roots_complete", serde_json::json!(is_whole));
                insert(&mut row, "decisions", self.decisions(node, meter));
                report.surviving.push(row);
            }
            Some(depth) if is_exact && self.before.grounded[node] => {
                let (roots, is_whole) = self.witness_roots(&self.before, node, meter);
                let mut row = conclusion_json(belief, Some(depth));
                insert(&mut row, "lost_roots", hex_roots(&roots));
                insert(&mut row, "roots_complete", serde_json::json!(is_whole));
                insert(&mut row, "decisions", self.decisions(node, meter));
                report.collapsing.push(row);
            }
            None if self.closure.complete || (is_exact && !is_changed) => {}
            _ => {
                let mut row = conclusion_json(belief, depth);
                insert(
                    &mut row,
                    "reason",
                    serde_json::json!(meter.truncation.reason()),
                );
                report.unknown.push(row);
            }
        }
    }

    /// The source and episode leaves of the proof that grounded `node`, and
    /// whether the walk finished within the limits.
    fn witness_roots(
        &self,
        grounding: &Grounding,
        node: Node,
        meter: &mut Meter<'_>,
    ) -> (RootSet, bool) {
        let mut roots = RootSet::new();
        let mut seen = std::collections::BTreeSet::from([node]);
        let mut pending = vec![node];
        while let Some(current) = pending.pop() {
            if !meter.charge(1) {
                return (roots, false);
            }
            match grounding.via[current] {
                Some(edge) => {
                    for premise in self.graph.edges[edge].premises.iter().flatten() {
                        if seen.insert(*premise) {
                            pending.push(*premise);
                        }
                    }
                }
                None => self.push_root(current, &mut roots),
            }
        }
        (roots, true)
    }

    fn push_root(&self, node: Node, roots: &mut RootSet) {
        let Ok(record) = self.view.record(self.graph.ids[node]) else {
            return;
        };
        if matches!(
            record.kind,
            mneme_core::RecordKind::SourceRevision | mneme_core::RecordKind::Episode
        ) {
            roots.insert((record.record_id, record.revision_id));
        }
    }

    fn decisions(&self, node: Node, meter: &mut Meter<'_>) -> serde_json::Value {
        let decisions = self
            .view
            .decisions_for(self.graph.ids[node])
            .unwrap_or_default();
        meter.charge(decisions.len());
        serde_json::json!(
            decisions
                .iter()
                .map(|decision| decision.record.record_id.to_hex())
                .collect::<Vec<_>>()
        )
    }
}

fn insert(row: &mut serde_json::Value, name: &str, value: serde_json::Value) {
    if let Some(object) = row.as_object_mut() {
        object.insert(name.to_owned(), value);
    }
}

fn hex_roots(roots: &RootSet) -> serde_json::Value {
    serde_json::json!(
        roots
            .iter()
            .map(|(source, revision)| {
                serde_json::json!({ "source_id": source.to_hex(), "source_revision": revision.to_hex() })
            })
            .collect::<Vec<_>>()
    )
}

fn conclusion_json(belief: &mneme_memory::AssertionView, depth: Option<u32>) -> serde_json::Value {
    serde_json::json!({
        "claim_id": belief.record.record_id.to_hex(),
        "revision_id": belief.record.revision_id.to_hex(),
        "subject": belief.subject.to_hex(),
        "predicate": belief.predicate,
        "lifecycle": belief.lifecycle.symbol(),
        "depth": depth,
    })
}

/// The `tools/list` contract for `mneme_blast_radius`.
pub(super) fn tool() -> serde_json::Value {
    serde_json::json!({
        "name": NAME,
        "description": "Contract version 1: read-only counterfactual retraction over the pinned authorized scope. Given one source, assertion or assumption, retract it from the scope's support hypergraph in memory, follow its full transitive dependency closure (every intermediate record kept) and recompute well-founded groundedness: current beliefs that lose every grounded support are collapsing_conclusions (with the lost proof roots), beliefs still grounded are surviving_conclusions (with witness roots), and beliefs a work/depth/time limit left undecided are unknown_conclusions. Nothing is written; forgotten, withdrawn and out-of-scope targets are refused, and the serialized result never exceeds max_output_bytes.",
        "inputSchema": {
            "type": "object",
            "additionalProperties": false,
            "required": ["contract_version", "request_id", "scope", "target_record_id"],
            "properties": super::envelope_properties(serde_json::json!({
                "target_record_id": { "type": "string", "pattern": "^[0-9a-f]{32}$" },
                "as_of": { "type": "string", "format": "date-time" },
                "limits": {
                    "type": "object",
                    "additionalProperties": false,
                    "properties": {
                        "max_work": super::limit_schema(WORK),
                        "max_rows": super::limit_schema(ROWS),
                        "max_depth": super::limit_schema(DEPTH),
                        "max_time_ms": super::limit_schema(TIME_MS),
                        "max_output_bytes": super::limit_schema(super::OUTPUT_BYTES)
                    }
                }
            }))
        }
    })
}
