//! `mneme_blast_radius`: a counterfactual retraction over the pinned
//! single-scope view. Nothing is written.
//!
//! Two questions are kept apart, as retention keeps them apart:
//!
//! - **Which beliefs are affected** is retention's dependency closure
//!   (`mneme-retention` `dependencies_for_sources`): a derived source depends
//!   on its parent, a recognition run on its input and output sources, a
//!   recognition segment on its sources and run, an episode on its source and
//!   related records, evidence on its source and ancestry whatever its
//!   relation (a challenge too), an assertion on every evidence record it
//!   names and on every derivation concluding it, a derivation on its
//!   premises.
//! - **How an affected belief stands** is retention's grounding graph
//!   (`contraction::compute_grounded_set`): a source without a foreign parent,
//!   an episode without dependencies and every record kind that needs no
//!   support are grounded leaves; a derived source is grounded by its parent;
//!   an episode by its source and related records; evidence by its source and
//!   ancestry; a complete derivation by all of its premises; an unretracted
//!   assertion by any one of its supporting evidence records or concluding
//!   derivations. Groundedness is the least fixpoint from the leaves, so an
//!   unfounded support cycle never grounds.
//!
//! A record already withdrawn is not a node, and a premise outside the scoped
//! view never grounds. Retracting the target removes it from the grounding
//! graph. A current belief in the target's dependency closure is collapsing
//! when it was grounded before and is not after, surviving when it is still
//! grounded (its witness roots are reported), and unknown otherwise. A belief
//! outside a closure that was walked completely over a fully readable graph
//! is known unaffected; when a limit or an unreadable record cut the closure
//! short, a belief it did not reach is unknown, never silently unaffected.
//! A dependency the scoped view does not hold (foreign, absent, withdrawn or
//! withheld alike, and never named) may carry the closure further than the
//! graph can see, so it sets the opaque `dependency_coverage_incomplete`
//! flag: every unreached belief is then unknown and the result incomplete.
//!
//! Every scoped record is charged before the graph build filters it. Belief
//! enumeration (`current_beliefs`) is a noninterruptible engine call,
//! precharged by the scoped record count; the graph build, the groundedness
//! fixpoints and the closure walk are host-bounded and stop when the budget
//! or the deadline is spent.

pub(super) const NAME: &str = "mneme_blast_radius";

const FIELDS: &[&str] = &[
    "contract_version",
    "request_id",
    "scope",
    "target_record_id",
    "as_of",
    "limits",
];
const WORK: super::Bounds = super::Bounds {
    default: 20_000,
    max: 100_000,
    ..super::AT_LEAST_ONE
};
const ROWS: super::Bounds = super::Bounds {
    default: 64,
    max: 256,
    ..super::AT_LEAST_ONE
};
const DEPTH: super::Bounds = super::Bounds {
    default: 8,
    max: 16,
    ..super::AT_LEAST_ONE
};
const TIME_MS: super::Bounds = super::Bounds {
    default: 2_000,
    max: 5_000,
    ..super::AT_LEAST_ONE
};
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
            &["max_solutions", "max_input_work"],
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

    /// The row ceiling as a collection length.
    fn row_ceiling(self) -> Result<usize, mneme_api::ApiError> {
        super::to_usize(self.max_rows)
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
    ceiling: &mut super::Ceiling,
) -> Result<serde_json::Value, mneme_api::ApiError> {
    let envelope = super::super::pinned::envelope(server.session, raw, FIELDS)?;
    let limits = Limits::parse(&envelope)?;
    ceiling.max_output_bytes = limits.max_output_bytes;
    let target = target_id(&envelope)?;
    let at = super::super::pinned::timestamp(&envelope.arguments, "as_of")?;
    // One deadline and one work budget cover the pin, the belief enumeration
    // and the analysis, each charged before the work it pays for.
    let deadline = super::Deadline::start(limits.max_time_ms);
    let mut budget = super::Budget::new(limits.max_work, deadline.flag());
    let pinned = super::super::pinned::pin(
        &envelope.session,
        server.cache,
        &envelope.scope,
        &mut budget,
    )?;
    let kind = resolve_target(&pinned.view, target)?;
    let (beliefs, excluded) = scoped_beliefs(&pinned, &envelope.scope, at, target, &mut budget)?;
    let max_rows = limits.row_ceiling()?;
    let mut meter = Meter {
        budget,
        truncation: Truncation::default(),
    };
    let report = analyse(
        &pinned.view,
        (target, &beliefs),
        (limits.max_depth, max_rows),
        &mut meter,
    );
    let is_complete = meter.truncation.is_clear() && report.is_decided();
    debug_assert!(report.examined <= beliefs.len());
    debug_assert!(
        beliefs
            .iter()
            .all(|belief| belief.record.record_id != target)
    );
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
        "excluded_targets": excluded,
        "work_used": meter.budget.used(),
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
        *ceiling,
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
    debug_assert_eq!(record.record_id, target);
    debug_assert!(!is_withdrawn(view, record));
    match record.kind {
        mneme_core::RecordKind::SourceRevision | mneme_core::RecordKind::Assertion => {
            Ok(record.kind)
        }
        mneme_core::RecordKind::Entity
        | mneme_core::RecordKind::Relation
        | mneme_core::RecordKind::Document
        | mneme_core::RecordKind::Episode
        | mneme_core::RecordKind::Evidence
        | mneme_core::RecordKind::Derivation
        | mneme_core::RecordKind::Checkpoint
        | mneme_core::RecordKind::Proposal
        | mneme_core::RecordKind::Decision
        | mneme_core::RecordKind::RetentionDirective
        | mneme_core::RecordKind::DocumentBinding
        | mneme_core::RecordKind::DocumentAnchor
        | mneme_core::RecordKind::Comment
        | mneme_core::RecordKind::RecognitionRun
        | mneme_core::RecordKind::RecognitionSegment
        | mneme_core::RecordKind::OracleVerdict => Err(mneme_api::ApiError::invalid(
            "target_record_id must name a source, assertion or assumption record",
        )),
    }
}

/// Current beliefs of the scope whose subject is in the scoped view, without
/// the target itself, and how many targets were excluded. A belief about a
/// foreign or absent subject is skipped before it is counted. The scoped
/// records the enumeration visits are charged before it runs.
fn scoped_beliefs(
    pinned: &super::super::pinned::Snapshot,
    scope: &mneme_core::ScopeId,
    at: mneme_core::Timestamp,
    target: RecordId,
    budget: &mut super::Budget,
) -> Result<(Vec<mneme_memory::AssertionView>, usize), mneme_api::ApiError> {
    if !budget.charge_len(pinned.view.snapshot().records.len()) {
        return Err(budget.exhausted());
    }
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
    Ok(without_target(beliefs, |belief| {
        belief.record.record_id == target
    }))
}

/// `items` without the target, and how many target items were removed. The
/// remaining items are the population `total_conclusions` counts.
fn without_target<T>(mut items: Vec<T>, is_target: impl Fn(&T) -> bool) -> (Vec<T>, usize) {
    let before = items.len();
    items.retain(|item| !is_target(item));
    let excluded = before.saturating_sub(items.len());
    (items, excluded)
}

/// Which limit or defect left part of the analysis undecided.
#[derive(Default)]
struct Truncation {
    work: bool,
    rows: bool,
    depth: bool,
    time: bool,
    unreadable: bool,
    /// A dependency edge led to a record the scoped view does not hold. It
    /// leaves unreached beliefs undecided and the closure itself unproven,
    /// so the result is never complete while it is set, even when no belief
    /// was left unreached.
    dependencies: bool,
}

impl Truncation {
    fn is_clear(&self) -> bool {
        !(self.work || self.rows || self.depth || self.time || self.unreadable || self.dependencies)
    }

    /// Why an undecided conclusion is undecided.
    fn reason(&self) -> &'static str {
        if self.time {
            "time"
        } else if self.work {
            "work"
        } else if self.unreadable {
            "unreadable"
        } else if self.dependencies && !self.depth {
            "dependency_coverage"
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
            "dependency_coverage_incomplete": self.dependencies,
        })
    }
}

/// The call's common budget, recording which limit cut the analysis short.
struct Meter {
    budget: super::Budget,
    truncation: Truncation,
}

impl Meter {
    /// Charge `units` before they are spent; false once the work or time
    /// limit is spent.
    fn charge(&mut self, units: u64) -> bool {
        let is_within = self.budget.charge(units);
        self.record(is_within)
    }

    fn charge_len(&mut self, items: usize) -> bool {
        let is_within = self.budget.charge_len(items);
        self.record(is_within)
    }

    /// Record which limit a charge spent.
    fn record(&mut self, is_within: bool) -> bool {
        self.truncation.work |= self.budget.is_work_spent();
        self.truncation.time |= self.budget.is_time_spent();
        is_within
    }
}

/// One conjunctive support: the target grounds once every premise is
/// grounded. An absent premise is `None` and never grounds.
struct Edge {
    target: Node,
    premises: Vec<Option<Node>>,
}

/// The support hypergraph and the dependency closure edges of the scoped view.
struct Graph {
    ids: Vec<RecordId>,
    index: std::collections::BTreeMap<RecordId, Node>,
    leaves: Vec<bool>,
    edges: Vec<Edge>,
    /// The records depending on each node, as retention's closure reads them.
    dependents: Vec<Vec<Node>>,
    /// Decision records by the record they target.
    decisions: std::collections::BTreeMap<RecordId, Vec<RecordId>>,
}

/// The supports one record declares.
enum Supports {
    Leaf,
    Alternatives(Vec<Vec<RecordId>>),
}

impl Graph {
    /// Build both edge sets, or `None` when the meter ran out first. Every
    /// record of the scoped view is charged before it is filtered or read.
    fn build(view: &mneme_memory::View, meter: &mut Meter) -> Option<Self> {
        let snapshot = &view.snapshot().records;
        if !meter.charge_len(snapshot.len()) {
            return None;
        }
        let records = snapshot
            .iter()
            .filter(|record| !is_withdrawn(view, record))
            .collect::<Vec<_>>();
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
            dependents: vec![Vec::new(); ids.len()],
            ids,
            index,
            edges: Vec::new(),
            decisions: std::collections::BTreeMap::new(),
        };
        for (node, record) in records.iter().enumerate() {
            let read = Read {
                view,
                record,
                conclusions: &conclusions,
            };
            if !(graph.add_supports(node, &read, meter)
                && graph.add_dependencies(node, &read, meter))
            {
                return None;
            }
            graph.add_decision(view, record);
        }
        debug_assert_eq!(graph.ids.len(), records.len());
        debug_assert!(graph.edges.iter().all(|edge| edge.target < graph.ids.len()));
        Some(graph)
    }

    /// Add `record`'s grounding edges; false once the meter ran out.
    fn add_supports(&mut self, node: Node, read: &Read<'_>, meter: &mut Meter) -> bool {
        match supports(read) {
            Ok(Supports::Leaf) => {
                self.leaves[node] = true;
                true
            }
            Ok(Supports::Alternatives(alternatives)) => {
                let premises = alternatives.iter().map(Vec::len).sum::<usize>();
                if !meter.charge_len(premises.saturating_add(1)) {
                    return false;
                }
                for alternative in alternatives {
                    self.push_edge(node, &alternative);
                }
                true
            }
            Err(_) => {
                meter.truncation.unreadable = true;
                true
            }
        }
    }

    /// Add `record` as a dependent of every record it depends on; false once
    /// the meter ran out. A dependency the graph does not hold is never
    /// named; it only marks the dependency coverage incomplete.
    fn add_dependencies(&mut self, node: Node, read: &Read<'_>, meter: &mut Meter) -> bool {
        match dependencies(read) {
            Ok(needs) => {
                if !meter.charge_len(needs.len()) {
                    return false;
                }
                for need in needs {
                    match self.index.get(&need).copied() {
                        Some(premise) => self.dependents[premise].push(node),
                        None => meter.truncation.dependencies = true,
                    }
                }
                true
            }
            Err(_) => {
                meter.truncation.unreadable = true;
                true
            }
        }
    }

    fn add_decision(&mut self, view: &mneme_memory::View, record: &mneme_core::RecordEnvelope) {
        if record.kind != mneme_core::RecordKind::Decision {
            return;
        }
        if let Ok(decision) = view.decision(record.record_id) {
            self.decisions
                .entry(decision.target)
                .or_default()
                .push(record.record_id);
        }
    }

    fn push_edge(&mut self, target: Node, premises: &[RecordId]) {
        let premises = premises
            .iter()
            .map(|premise| self.index.get(premise).copied())
            .collect::<Vec<_>>();
        self.edges.push(Edge { target, premises });
    }
}

/// What reading one record's edges needs.
struct Read<'a> {
    view: &'a mneme_memory::View,
    record: &'a mneme_core::RecordEnvelope,
    conclusions: &'a std::collections::BTreeMap<RecordId, Vec<RecordId>>,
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

/// The supports `record` declares, as retention's grounding graph reads them.
/// Every record kind is named, so a new kind cannot silently become a leaf.
fn supports(read: &Read<'_>) -> mneme_memory::Result<Supports> {
    let (view, id) = (read.view, read.record.record_id);
    let declared = match read.record.kind {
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
        mneme_core::RecordKind::Assertion => assertion_supports(read)?,
        mneme_core::RecordKind::Entity
        | mneme_core::RecordKind::Relation
        | mneme_core::RecordKind::Document
        | mneme_core::RecordKind::Checkpoint
        | mneme_core::RecordKind::Proposal
        | mneme_core::RecordKind::Decision
        | mneme_core::RecordKind::RetentionDirective
        | mneme_core::RecordKind::DocumentBinding
        | mneme_core::RecordKind::DocumentAnchor
        | mneme_core::RecordKind::Comment
        | mneme_core::RecordKind::RecognitionRun
        | mneme_core::RecordKind::RecognitionSegment
        | mneme_core::RecordKind::OracleVerdict => Supports::Leaf,
    };
    if let Supports::Alternatives(alternatives) = &declared {
        // Every conjunctive support names at least one premise.
        debug_assert!(alternatives.iter().all(|premises| !premises.is_empty()));
    }
    let is_supported_kind = matches!(
        read.record.kind,
        mneme_core::RecordKind::Evidence
            | mneme_core::RecordKind::Derivation
            | mneme_core::RecordKind::Assertion
    );
    if is_supported_kind {
        debug_assert!(matches!(declared, Supports::Alternatives(_)));
    }
    Ok(declared)
}

/// An unretracted assertion is supported by any one of its supporting
/// evidence records or concluding derivations.
fn assertion_supports(read: &Read<'_>) -> mneme_memory::Result<Supports> {
    let (view, id) = (read.view, read.record.record_id);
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
    if let Some(derivations) = read.conclusions.get(&id) {
        alternatives.extend(derivations.iter().map(|derivation| vec![*derivation]));
    }
    debug_assert!(alternatives.iter().all(|premises| premises.len() == 1));
    debug_assert!(
        alternatives.len()
            <= assertion
                .evidence
                .len()
                .saturating_add(read.conclusions.get(&id).map_or(0, Vec::len))
    );
    Ok(Supports::Alternatives(alternatives))
}

/// The records `record` depends on, as retention's dependency closure reads
/// them: evidence of either relation, and every evidence record an assertion
/// names, carry the dependency.
fn dependencies(read: &Read<'_>) -> mneme_memory::Result<Vec<RecordId>> {
    let (view, id) = (read.view, read.record.record_id);
    let needs = match read.record.kind {
        mneme_core::RecordKind::SourceRevision => foreign_parent(view, id)?.into_iter().collect(),
        mneme_core::RecordKind::RecognitionRun => {
            let run = view.recognition_run(id)?;
            vec![run.input.source(), run.output.source()]
        }
        mneme_core::RecordKind::RecognitionSegment => {
            let segment = view.recognition_segment(id)?;
            let mut needs = vec![segment.text_source.source(), segment.media_source.source()];
            needs.extend(segment.run);
            needs
        }
        mneme_core::RecordKind::Episode => {
            let episode = view.episode(id)?;
            let mut needs = episode.source.into_iter().collect::<Vec<_>>();
            needs.extend(episode.related.iter().copied());
            needs
        }
        mneme_core::RecordKind::Evidence => {
            let evidence = view.evidence(id)?;
            let mut needs = vec![evidence.source];
            needs.extend(evidence.ancestry.iter().copied());
            needs
        }
        mneme_core::RecordKind::Assertion => {
            let mut needs = view
                .assertion(id)?
                .evidence
                .iter()
                .copied()
                .collect::<Vec<_>>();
            needs.extend(read.conclusions.get(&id).into_iter().flatten().copied());
            needs
        }
        mneme_core::RecordKind::Derivation => {
            view.derivation(id)?.premises.iter().copied().collect()
        }
        mneme_core::RecordKind::OracleVerdict => {
            let verdict = view.oracle_verdict(id)?;
            let mut needs = vec![verdict.hypothesis];
            needs.extend(
                verdict
                    .artifact_sources
                    .iter()
                    .filter_map(mneme_core::Reference::target),
            );
            needs
        }
        mneme_core::RecordKind::Entity
        | mneme_core::RecordKind::Relation
        | mneme_core::RecordKind::Document
        | mneme_core::RecordKind::Checkpoint
        | mneme_core::RecordKind::Proposal
        | mneme_core::RecordKind::Decision
        | mneme_core::RecordKind::RetentionDirective
        | mneme_core::RecordKind::DocumentBinding
        | mneme_core::RecordKind::DocumentAnchor
        | mneme_core::RecordKind::Comment => Vec::new(),
    };
    if read.record.kind == mneme_core::RecordKind::RecognitionRun {
        debug_assert_eq!(needs.len(), 2);
    }
    if read.record.kind == mneme_core::RecordKind::Evidence {
        debug_assert!(!needs.is_empty());
    }
    Ok(needs)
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
fn ground(graph: &Graph, excluded: Option<Node>, meter: &mut Meter) -> Grounding {
    let mut grounded = graph.leaves.clone();
    debug_assert_eq!(grounded.len(), graph.ids.len());
    if let Some(node) = excluded {
        grounded[node] = false;
    }
    let mut via = vec![None; grounded.len()];
    for _ in 0..=grounded.len() {
        if !meter.charge_len(graph.edges.len().max(1)) {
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
    debug_assert!(excluded.is_none_or(|node| !grounded[node]));
    Grounding {
        grounded,
        via,
        complete: true,
    }
}

/// The target's transitive dependents with their layer, every intermediate
/// record kept, walked to at most `max_depth` layers. `complete` holds only
/// when the walk ran out of dependents within the limits.
struct Closure {
    depth: std::collections::BTreeMap<Node, u32>,
    complete: bool,
}

fn closure(graph: &Graph, target: Node, max_depth: u32, meter: &mut Meter) -> Closure {
    debug_assert!(target < graph.ids.len());
    let mut depth = std::collections::BTreeMap::from([(target, 0u32)]);
    let mut frontier = vec![target];
    let mut layer = 0u32;
    while !frontier.is_empty() {
        let mut next = Vec::new();
        for node in &frontier {
            if !meter.charge_len(graph.dependents[*node].len().max(1)) {
                return Closure {
                    depth,
                    complete: false,
                };
            }
            // The room for this node's dependents was paid for above.
            next.reserve(graph.dependents[*node].len());
            for dependent in &graph.dependents[*node] {
                if depth.contains_key(dependent) || next.contains(dependent) {
                    continue;
                }
                // A layer never holds more records than the graph.
                if layer >= max_depth || next.len() >= graph.ids.len() {
                    meter.truncation.depth = true;
                    return Closure {
                        depth,
                        complete: false,
                    };
                }
                next.push(*dependent);
            }
        }
        layer = layer.saturating_add(1);
        for node in &next {
            depth.insert(*node, layer);
        }
        frontier = next;
    }
    debug_assert!(depth.values().all(|layer| *layer <= max_depth));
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
    examined: usize,
    unexamined: usize,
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

/// Classify every belief (the target excluded) so that `examined +
/// unexamined` always equals the number of beliefs.
fn analyse(
    view: &mneme_memory::View,
    (target, beliefs): (RecordId, &[mneme_memory::AssertionView]),
    (max_depth, max_rows): (u32, usize),
    meter: &mut Meter,
) -> Report {
    let mut report = Report::default();
    let Some(graph) = Graph::build(view, meter) else {
        report.unexamined = beliefs.len();
        return report;
    };
    let Some(node) = graph.index.get(&target).copied() else {
        report.unexamined = beliefs.len();
        meter.truncation.unreadable = true;
        return report;
    };
    let before = ground(&graph, None, meter);
    let after = ground(&graph, Some(node), meter);
    let closure = closure(&graph, node, max_depth, meter);
    let analysis = Analysis {
        view,
        graph: &graph,
        before,
        after,
        closure,
    };
    for (position, belief) in beliefs.iter().enumerate() {
        if report.rows() >= max_rows {
            meter.truncation.rows = true;
            report.unexamined = beliefs.len().saturating_sub(position);
            break;
        }
        report.examined = report.examined.saturating_add(1);
        analysis.classify(belief, &mut report, meter);
    }
    debug_assert!(report.rows() <= max_rows);
    debug_assert_eq!(
        report.examined.saturating_add(report.unexamined),
        beliefs.len()
    );
    report
}

impl Analysis<'_> {
    /// Whether collapse can be decided: both fixpoints ran to completion over
    /// a fully readable graph.
    fn is_exact(&self, meter: &Meter) -> bool {
        self.before.complete && self.after.complete && !meter.truncation.unreadable
    }

    /// Whether a belief the closure did not reach is known to be unaffected:
    /// the closure was walked to its end over a fully readable graph whose
    /// every dependency edge stays inside the scoped view.
    fn is_unreached_unaffected(&self, meter: &Meter) -> bool {
        self.closure.complete && !meter.truncation.unreadable && !meter.truncation.dependencies
    }

    fn classify(
        &self,
        belief: &mneme_memory::AssertionView,
        report: &mut Report,
        meter: &mut Meter,
    ) {
        let Some(node) = self.graph.index.get(&belief.record.record_id).copied() else {
            report
                .unknown
                .push(unknown_json(belief, None, "unreadable"));
            return;
        };
        debug_assert!(node < self.graph.ids.len());
        debug_assert_eq!(self.graph.ids[node], belief.record.record_id);
        match self.closure.depth.get(&node).copied() {
            Some(depth) if self.after.grounded[node] => {
                let (roots, is_whole) = self.witness_roots(&self.after, node, meter);
                let mut row = conclusion_json(belief, Some(depth));
                insert(&mut row, "surviving_roots", hex_roots(&roots));
                insert(&mut row, "roots_complete", serde_json::json!(is_whole));
                self.insert_decisions(&mut row, node);
                report.surviving.push(row);
            }
            Some(depth) if self.is_exact(meter) && self.before.grounded[node] => {
                let (roots, is_whole) = self.witness_roots(&self.before, node, meter);
                let mut row = conclusion_json(belief, Some(depth));
                insert(&mut row, "lost_roots", hex_roots(&roots));
                insert(&mut row, "roots_complete", serde_json::json!(is_whole));
                self.insert_decisions(&mut row, node);
                report.collapsing.push(row);
            }
            Some(depth) if self.is_exact(meter) => {
                // Affected, but grounded neither before nor after.
                report
                    .unknown
                    .push(unknown_json(belief, Some(depth), "ungrounded"));
            }
            None if self.is_unreached_unaffected(meter) => {}
            depth => {
                let reason = meter.truncation.reason();
                report.unknown.push(unknown_json(belief, depth, reason));
            }
        }
    }

    /// The source and episode leaves of the proof that grounded `node`, and
    /// whether the walk finished within the limits.
    fn witness_roots(
        &self,
        grounding: &Grounding,
        node: Node,
        meter: &mut Meter,
    ) -> (RootSet, bool) {
        debug_assert!(node < self.graph.ids.len());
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
        debug_assert!(pending.is_empty());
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

    /// The decisions about `node`, from the index the graph build charged.
    fn insert_decisions(&self, row: &mut serde_json::Value, node: Node) {
        let decisions = self
            .graph
            .decisions
            .get(&self.graph.ids[node])
            .map(|decisions| decisions.iter().map(|id| id.to_hex()).collect::<Vec<_>>())
            .unwrap_or_default();
        insert(row, "decisions", serde_json::json!(decisions));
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

fn unknown_json(
    belief: &mneme_memory::AssertionView,
    depth: Option<u32>,
    reason: &str,
) -> serde_json::Value {
    let mut row = conclusion_json(belief, depth);
    insert(&mut row, "reason", serde_json::json!(reason));
    row
}

/// The `tools/list` contract for `mneme_blast_radius`.
pub(super) fn tool() -> serde_json::Value {
    serde_json::json!({
        "name": NAME,
        "description": "Contract version 1: read-only counterfactual retraction over the pinned authorized scope. Given one source, assertion or assumption, retract it in memory: retention's dependency closure (evidence of either relation, challenges included, and every record naming it) selects the affected beliefs, and well-founded groundedness over the support hypergraph classifies them: affected beliefs that lose every grounded support are collapsing_conclusions (with the lost proof roots), affected beliefs still grounded are surviving_conclusions (with witness roots), and beliefs a work/depth/time limit or an unreadable record left undecided, including beliefs a cut-short closure never reached, are unknown_conclusions. A dependency on a record outside the scoped view is never named; it sets truncation.dependency_coverage_incomplete, and every belief the closure did not reach is then unknown. The target itself is excluded and counted in excluded_targets, so examined_conclusions + unexamined_conclusions = total_conclusions. Nothing is written; forgotten, withdrawn and out-of-scope targets are refused, and the complete JSON-RPC response line, success or error, never exceeds max_output_bytes.",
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

#[cfg(test)]
mod tests {
    /// m1: the target is removed from the counted population and reported
    /// once in `excluded_targets`, also when it is the only belief, so
    /// `examined + unexamined == total_conclusions` can always hold.
    #[test]
    fn a_sole_target_belief_is_excluded_from_the_reconciled_total() {
        let sole = super::without_target(vec![0x31_u8], |belief| *belief == 0x31);
        assert_eq!(sole, (Vec::new(), 1));
        let mixed = super::without_target(vec![0x31_u8, 0x32], |belief| *belief == 0x31);
        assert_eq!(mixed, (vec![0x32], 1));
    }

    /// M3: a dependency outside the scoped view alone makes the result
    /// incomplete.
    #[test]
    fn a_missing_dependency_alone_is_never_clear() {
        let truncation = super::Truncation {
            dependencies: true,
            ..super::Truncation::default()
        };
        assert!(!truncation.is_clear());
        assert!(super::Truncation::default().is_clear());
    }
}
