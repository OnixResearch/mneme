//! Read-only bitemporal time travel and support/blast-radius exploration.
//!
//! A scrubbed view reads an exact past revision, but always under the CURRENT
//! eligibility generation and suppressions: the snapshot is loaded pinned to
//! the generation read first, every record a current forget suppresses is
//! withheld (whatever revision the suppression names), and before the result
//! is returned the custody it was read under is checked again on a handle
//! opened after the read (see [`recheck`]). Scrubbing back to a revision from
//! before a source was forgotten therefore never shows that source again.
//!
//! Every handle is opened strictly read-only
//! ([`mneme_store::Workspace::open_read_only_with_cache`]): no migration, no
//! participant registration, no lock file. The engine's
//! [`mneme_store::Workspace::eligibility_guard`] takes the shared commit lock,
//! which only a writable handle may hold, so this reader does not hold it.
//! What the guard would exclude it detects instead: every barrier advances
//! the generation, which `snapshot_at` checks around its one read transaction
//! and the fresh handle checks afterwards. A pending restore does not move the
//! generation and is read only when a handle opens, so the fresh handle also
//! reads the head through the restore gate. This is the catalog's
//! post-publication check (`notes::catalog`), done on every read.
//!
//! The timeline lists only revisions that changed a record of the reader's
//! scope, so it never discloses another scope's commit activity. Support is
//! read as the retention engine grounds it: one conjunctive support per
//! evidence excerpt and per derivation, exact source pins followed through
//! their derivation ancestry, sources deduplicated by content identity, and
//! withdrawn, retracted or incomplete records shown but never supporting.
//!
//! Nothing here writes: the counterfactual retraction preview runs on the
//! returned in-memory graph ([`mneme_notes::direction::epistemics::support`]),
//! so asking "what if retracted?" never advances the workspace revision.

use mneme_notes::direction::epistemics::support::{
    EdgeKind, Graph, Grounding, Limits, Node, NodeKind, Support,
};
use mneme_notes::direction::epistemics::timeline::{Counts, MAX_STOPS, Stop};
use std::collections::{BTreeMap, BTreeSet};

/// Longest node label shown, in UTF-8 bytes, the ellipsis included.
const LABEL_BYTES: usize = 160;
const ELLIPSIS: &str = "…";
/// Longest source derivation chain followed from one source.
const MAX_ANCESTRY: u32 = 64;

/// Which revision and valid-time instant to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// Scrubbed revision in transport spelling; `None` reads the live head.
    pub recorded: Option<String>,
    /// Instant claims must be valid at, in Unix nanoseconds.
    pub valid_at: Option<i64>,
}

/// One bounded epistemic view of the authorized scope.
#[derive(Clone, Debug)]
pub struct Exploration {
    /// The live head and CURRENT eligibility generation the view was read under.
    pub metadata: super::ViewMetadata,
    /// The committed sequence of the live head.
    pub head_sequence: u64,
    /// The revision whose records the graph shows.
    pub viewed: mneme_core::WorkspaceRevisionId,
    /// The committed sequence of the viewed revision.
    pub viewed_sequence: u64,
    /// The request this view answers: the applied recorded and valid time.
    pub request: Request,
    /// The newest revisions that changed this scope, oldest first; the
    /// viewed stop has counts.
    pub stops: Vec<Stop>,
    /// Older revisions exist beyond the window.
    pub stops_truncated: bool,
    pub graph: Graph,
    /// Records of each kind in the graph.
    pub counts: Counts,
    /// Claims the valid-time filter left out, including claims whose valid
    /// time is unknown.
    pub outside_valid_time: u32,
    /// Records in view that could not be parsed. They are missing from the
    /// graph, and supports naming them leave their conclusions unknown.
    pub unreadable: u32,
    /// A node or support bound stopped the collection early.
    pub truncated: bool,
    custody: Custody,
}

impl Exploration {
    /// Whether the view shows a revision other than the live head.
    pub fn is_historical(&self) -> bool {
        self.viewed != self.metadata.revision
    }

    /// Whether every record in view is in the graph.
    pub fn is_complete(&self) -> bool {
        self.unreadable == 0 && !self.truncated && !self.graph.is_truncated()
    }
}

/// Node identity of a record that is not a source.
///
/// A source node is identified by its exact revision's content identity
/// instead, so two copies of one content are one observation.
pub fn node_id(record: mneme_core::RecordId) -> String {
    record.to_hex()
}

/// Read the timeline window and the support graph at the requested revision.
pub fn explore(
    reader: &super::runtime::ViewReader,
    request: &Request,
) -> Result<Exploration, super::super::UiError> {
    let workspace = reader.read_only_handle()?;
    explore_on(&workspace, reader, request)
}

/// [`explore`] through an already open `workspace`.
///
/// The custody the read starts under is checked again on a fresh read-only
/// handle before anything is returned, so a handle opened before a restore
/// was marked pending, or before a suppression or barrier landed, never
/// serves its view.
pub fn explore_on(
    workspace: &mneme_store::Workspace,
    reader: &super::runtime::ViewReader,
    request: &Request,
) -> Result<Exploration, super::super::UiError> {
    let scope = &reader.scope;
    let custody = Custody::read(workspace, scope)?;
    let head_sequence = workspace.current_sequence()?;
    let head = revision_at(workspace, head_sequence)?;
    let suppressions = workspace.active_suppressions()?;
    let withheld = Withheld::of(&suppressions);
    let window = Window {
        scope,
        head_sequence,
        generation: custody.generation,
        withheld: &withheld,
    };
    let (stops, stops_truncated) = timeline_stops(workspace, &window)?;
    let (viewed, viewed_sequence) = viewed_revision(&stops, request, (head, head_sequence))?;
    let snapshot = workspace.snapshot_at(viewed, Some(custody.generation))?;
    let collected = collect_view(workspace, snapshot, suppressions, &window, request.valid_at)?;
    recheck_custody(reader, &custody, head_sequence)?;
    let mut metadata = super::ViewMetadata::capture(workspace, scope)?;
    metadata.revision = head;
    metadata.generation = custody.generation;
    Ok(Exploration {
        metadata,
        head_sequence,
        viewed,
        viewed_sequence,
        request: request.clone(),
        stops: with_counts(stops, viewed, collected.counts),
        stops_truncated,
        graph: Graph::new(collected.nodes, collected.supports, collected.limits),
        counts: collected.counts,
        outside_valid_time: collected.outside_valid_time,
        unreadable: collected.unreadable,
        truncated: collected.truncated,
        custody,
    })
}

/// Check, on a handle opened now, that `exploration` may still be shown:
/// no restore is pending and the erasure generation, suppressions and key
/// punctures are the ones it was read under.
pub fn recheck(
    reader: &super::runtime::ViewReader,
    exploration: &Exploration,
) -> Result<(), super::super::UiError> {
    recheck_custody(reader, &exploration.custody, exploration.head_sequence)
}

/// The retention and custody state a view is served under; see the note
/// catalog's custody token, which this mirrors.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Custody {
    generation: u64,
    suppressions: mneme_core::ContentDigest,
    punctures: Vec<mneme_store::KeyPunctureBarrier>,
}

impl Custody {
    fn read(
        workspace: &mneme_store::Workspace,
        scope: &mneme_core::ScopeId,
    ) -> Result<Self, super::super::UiError> {
        Ok(Custody {
            generation: workspace.eligibility_generation()?,
            suppressions: workspace.suppression_state_digest()?,
            punctures: workspace.key_puncture_barriers(scope)?,
        })
    }
}

fn recheck_custody(
    reader: &super::runtime::ViewReader,
    custody: &Custody,
    head_sequence: u64,
) -> Result<(), super::super::UiError> {
    let fresh = reader.read_only_handle()?;
    // A handle reads the restore marker when it opens, so this one sees a
    // restore marked pending after the read's handle was opened, and the
    // restore gate refuses with the engine's denial.
    revision_at(&fresh, head_sequence)?;
    let current = Custody::read(&fresh, &reader.scope)?;
    if current.generation != custody.generation {
        return Err(super::super::UiError::Conflict(format!(
            "the erasure generation moved from {} to {} while the time-travel view was read",
            custody.generation, current.generation
        )));
    }
    if current != *custody {
        return Err(super::super::UiError::Conflict(
            "the retention state changed while the time-travel view was read".to_owned(),
        ));
    }
    Ok(())
}

fn revision_at(
    workspace: &mneme_store::Workspace,
    sequence: u64,
) -> Result<mneme_core::WorkspaceRevisionId, super::super::UiError> {
    workspace.revision_at_sequence(sequence)?.ok_or_else(|| {
        super::super::UiError::State("the head revision is missing from the ledger".to_owned())
    })
}

/// What bounds one timeline read.
struct Window<'a> {
    scope: &'a mneme_core::ScopeId,
    head_sequence: u64,
    generation: u64,
    withheld: &'a Withheld,
}

/// The newest revisions among the last [`MAX_STOPS`] commits that changed a
/// record of the scope, oldest first.
///
/// A revision counts when it adds a visible record of the scope, or removes
/// one added in the scope inside the window. A revision whose only change
/// removes records not seen in the window is left out: its scope cannot be
/// told without reading other scopes' records, so it is fenced.
fn timeline_stops(
    workspace: &mneme_store::Workspace,
    window: &Window<'_>,
) -> Result<(Vec<Stop>, bool), super::super::UiError> {
    let first = window.head_sequence.saturating_sub(u64::from(MAX_STOPS));
    let mut previous = None;
    let mut seen = BTreeSet::new();
    let mut touching = Vec::new();
    for sequence in first..=window.head_sequence {
        let Some(revision) = workspace.revision_at_sequence(sequence)? else {
            continue;
        };
        if let Some(from) = previous {
            let delta = workspace.revision_delta(from, revision, Some(window.generation))?;
            if touches_scope(&delta, window, &mut seen) {
                touching.push((sequence, revision));
            }
        }
        previous = Some(revision);
    }
    let named = touching.iter().map(|(_, revision)| *revision).collect();
    let commits = workspace.revision_commits_for(&named)?;
    let stops = touching
        .into_iter()
        .map(|(sequence, revision)| Stop {
            revision: revision.to_hex(),
            sequence,
            recorded_at: commits
                .get(&revision)
                .map_or(0, |commit| commit.committed_at_ns),
            counts: None,
        })
        .collect();
    Ok((stops, first > 0))
}

/// Whether one commit changed a visible record of the scope; records the
/// scope gains are remembered so a later removal of one counts too.
fn touches_scope(
    delta: &mneme_store::RevisionDelta,
    window: &Window<'_>,
    seen: &mut BTreeSet<mneme_core::RecordId>,
) -> bool {
    let mut touches = false;
    for record in &delta.added {
        if record.scope == *window.scope && !window.withheld.is_forgotten(record.record_id) {
            seen.insert(record.record_id);
            touches = true;
        }
    }
    touches
        || delta
            .removed
            .iter()
            .any(|record| seen.contains(&record.record_id))
}

fn viewed_revision(
    stops: &[Stop],
    request: &Request,
    head: (mneme_core::WorkspaceRevisionId, u64),
) -> Result<(mneme_core::WorkspaceRevisionId, u64), super::super::UiError> {
    let Some(recorded) = request.recorded.as_deref() else {
        return Ok(head);
    };
    let Some(stop) = stops.iter().find(|stop| stop.revision == recorded) else {
        return Err(super::super::UiError::State(
            "the scrubbed revision is outside the timeline window".to_owned(),
        ));
    };
    let revision = mneme_core::WorkspaceRevisionId::from_hex(recorded)
        .map_err(|reason| super::super::UiError::State(format!("scrubbed revision: {reason}")))?;
    Ok((revision, stop.sequence))
}

fn with_counts(
    mut stops: Vec<Stop>,
    viewed: mneme_core::WorkspaceRevisionId,
    counts: Counts,
) -> Vec<Stop> {
    let viewed = viewed.to_hex();
    for stop in stops.iter_mut().filter(|stop| stop.revision == viewed) {
        stop.counts = Some(counts);
    }
    stops
}

/// Record identities a current suppression withholds from support.
struct Withheld {
    /// Forgotten identities: never shown, at any revision.
    forgotten: BTreeSet<mneme_core::RecordId>,
    /// Withdrawn identities: shown, but never supporting anything.
    withdrawn: BTreeSet<mneme_core::RecordId>,
}

impl Withheld {
    fn of(suppressions: &[mneme_store::RetentionSuppression]) -> Self {
        let of = |mode: mneme_store::SuppressionMode| {
            suppressions
                .iter()
                .filter(|suppression| suppression.mode == mode)
                .map(|suppression| suppression.target)
                .collect()
        };
        Withheld {
            forgotten: of(mneme_store::SuppressionMode::Forgotten),
            withdrawn: of(mneme_store::SuppressionMode::Withdrawn),
        }
    }

    fn is_forgotten(&self, id: mneme_core::RecordId) -> bool {
        self.forgotten.contains(&id)
    }

    fn is_withdrawn(&self, id: mneme_core::RecordId) -> bool {
        self.withdrawn.contains(&id)
    }
}

/// Build the memory view of `snapshot` and collect its bounded graph.
fn collect_view(
    workspace: &mneme_store::Workspace,
    snapshot: mneme_store::Snapshot,
    suppressions: Vec<mneme_store::RetentionSuppression>,
    window: &Window<'_>,
    valid_at: Option<i64>,
) -> Result<Collector, super::super::UiError> {
    let context = mneme_memory::view_context(workspace, &snapshot)?;
    let sequences = context.revision_sequences.clone();
    let view = mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions,
    )
    .with_access(mneme_memory::Access::scopes([window.scope.clone()]));
    let reading = Reading::new(&view, window, &sequences, valid_at);
    Ok(reading.collect(Limits::default()))
}

/// What one collection reads.
struct Reading<'a> {
    view: &'a mneme_memory::View,
    scope: &'a mneme_core::ScopeId,
    withheld: &'a Withheld,
    sequences: &'a BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
    valid_at: Option<i64>,
    /// The scope's records in view, without forgotten ones, by identity.
    records: BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>,
}

/// The bounded nodes and supports one view discloses, collected under the
/// graph bounds as they are found.
struct Collector {
    limits: Limits,
    nodes: Vec<Node>,
    present: BTreeSet<String>,
    supports: Vec<Support>,
    node_count: u32,
    support_count: u32,
    /// Nodes some support of which could not be disclosed.
    partial: BTreeSet<String>,
    /// Nodes left out on purpose (outside the valid time): a support resting
    /// on one is not complete at this instant, so it is dropped, not unknown.
    excluded: BTreeSet<String>,
    counts: Counts,
    outside_valid_time: u32,
    unreadable: u32,
    truncated: bool,
}

impl Collector {
    fn new(limits: Limits) -> Self {
        Collector {
            limits,
            nodes: Vec::new(),
            present: BTreeSet::new(),
            supports: Vec::new(),
            node_count: 0,
            support_count: 0,
            partial: BTreeSet::new(),
            excluded: BTreeSet::new(),
            counts: Counts::default(),
            outside_valid_time: 0,
            unreadable: 0,
            truncated: false,
        }
    }

    /// Add `node` unless the node bound is reached; whether it is present.
    fn add(&mut self, node: Node) -> bool {
        if self.present.contains(&node.id) {
            return true;
        }
        if self.node_count >= self.limits.nodes {
            self.truncated = true;
            return false;
        }
        self.node_count = self.node_count.saturating_add(1);
        self.present.insert(node.id.clone());
        self.nodes.push(node);
        true
    }

    fn is_full(&self) -> bool {
        self.node_count >= self.limits.nodes
    }

    /// Add one support unless the support bound is reached, which leaves
    /// its conclusion partial.
    fn support(&mut self, premises: Vec<String>, conclusion: &str, kind: EdgeKind) {
        if self.support_count >= self.limits.supports {
            self.truncated = true;
            self.partial.insert(conclusion.to_owned());
            return;
        }
        self.support_count = self.support_count.saturating_add(1);
        self.supports.push(Support {
            premises,
            conclusion: conclusion.to_owned(),
            kind,
        });
    }

    /// Apply partial groundings and drop supports resting on excluded nodes.
    fn finish(mut self) -> Self {
        for node in &mut self.nodes {
            if self.partial.contains(&node.id) && node.grounding == Grounding::Supported {
                node.grounding = Grounding::Partial;
            }
        }
        let excluded = std::mem::take(&mut self.excluded);
        self.supports
            .retain(|support| !support.premises.iter().any(|id| excluded.contains(id)));
        self
    }
}

/// How one source's derivation parent resolves.
enum Parent {
    /// An original source.
    None,
    /// The exact parent revision, readable in this scope.
    Found(Box<mneme_memory::SourceView>),
    /// The parent was forgotten: the source grounds nothing.
    Forgotten,
    /// The parent is outside the scope, unreadable, or past the bound.
    Undisclosed,
}

impl<'a> Reading<'a> {
    fn new(
        view: &'a mneme_memory::View,
        window: &'a Window<'a>,
        sequences: &'a BTreeMap<mneme_core::WorkspaceRevisionId, u64>,
        valid_at: Option<i64>,
    ) -> Self {
        let records = view
            .snapshot()
            .records
            .iter()
            .filter(|record| record.scope == *window.scope)
            .filter(|record| !window.withheld.is_forgotten(record.record_id))
            .map(|record| (record.record_id, record))
            .collect();
        Reading {
            view,
            scope: window.scope,
            withheld: window.withheld,
            sequences,
            valid_at,
            records,
        }
    }

    /// Collect in record order, stopping once the node bound is reached.
    fn collect(&self, limits: Limits) -> Collector {
        let mut out = Collector::new(limits);
        for record in self.records.values() {
            match record.kind {
                mneme_core::RecordKind::SourceRevision
                | mneme_core::RecordKind::Evidence
                | mneme_core::RecordKind::Assertion
                | mneme_core::RecordKind::Derivation
                | mneme_core::RecordKind::Decision
                    if out.is_full() =>
                {
                    out.truncated = true;
                    break;
                }
                mneme_core::RecordKind::SourceRevision => self.add_source_record(&mut out, record),
                mneme_core::RecordKind::Evidence => self.add_evidence(&mut out, record),
                mneme_core::RecordKind::Assertion => self.add_claim(&mut out, record),
                mneme_core::RecordKind::Derivation => self.add_summary(&mut out, record),
                mneme_core::RecordKind::Decision => self.add_decision(&mut out, record),
                _ => {}
            }
        }
        out.finish()
    }

    fn add_source_record(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        match mneme_memory::SourceView::parse(record.clone()) {
            Ok(source) => {
                self.add_source_chain(out, source);
            }
            Err(_) => out.unreadable = out.unreadable.saturating_add(1),
        }
    }

    /// Add `source` and its exact derivation ancestry; its node id when it is
    /// in the graph.
    fn add_source_chain(
        &self,
        out: &mut Collector,
        source: mneme_memory::SourceView,
    ) -> Option<String> {
        let first = source_node_id(&source);
        let mut current = source;
        let mut child: Option<String> = None;
        for depth in 0..=MAX_ANCESTRY {
            let id = source_node_id(&current);
            let is_known = out.present.contains(&id);
            let parent = if is_known {
                Parent::None
            } else {
                self.parent_of(&current, depth)
            };
            if !is_known && !out.add(source_node(&current, &id, &parent, self.withheld)) {
                if let Some(child) = child {
                    out.partial.insert(child);
                }
                break;
            }
            if !is_known {
                out.counts.sources = out.counts.sources.saturating_add(1);
            }
            if let Some(child) = child.take() {
                out.support(vec![id.clone()], &child, EdgeKind::DerivedFrom);
            }
            match parent {
                Parent::Found(parent) => {
                    child = Some(id);
                    current = *parent;
                }
                Parent::None | Parent::Forgotten | Parent::Undisclosed => break,
            }
        }
        out.present.contains(&first).then_some(first)
    }

    fn parent_of(&self, source: &mneme_memory::SourceView, depth: u32) -> Parent {
        let Some(pin) = source.derived_from else {
            return Parent::None;
        };
        if self.withheld.is_forgotten(pin.source()) {
            return Parent::Forgotten;
        }
        if depth >= MAX_ANCESTRY {
            return Parent::Undisclosed;
        }
        match self.view.source_at(pin.source(), pin.revision()) {
            Ok(parent) if parent.record.scope == *self.scope => Parent::Found(Box::new(parent)),
            _ => Parent::Undisclosed,
        }
    }

    fn add_evidence(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(evidence) = mneme_memory::EvidenceView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        if evidence.relation != mneme_memory::SupportRelation::Supports {
            return;
        }
        let id = node_id(record.record_id);
        let premises = self.evidence_premises(out, &evidence);
        let node = Node {
            id: id.clone(),
            kind: NodeKind::Evidence,
            label: bounded(&format!("supporting excerpt {}", short(record.record_id))),
            grounding: Grounding::Supported,
            eligible: premises.is_eligible && !self.withheld.is_withdrawn(record.record_id),
        };
        if !out.add(node) {
            return;
        }
        match premises.support {
            Some((premises, kind)) => out.support(premises, &id, kind),
            None if premises.is_disclosed => {}
            None => {
                out.partial.insert(id);
            }
        }
    }

    /// The one conjunctive support of an excerpt: its own exact source when
    /// it declares no ancestry, otherwise every declared ancestor; a citation
    /// that restates other observations is never an observation of its own.
    fn evidence_premises(
        &self,
        out: &mut Collector,
        evidence: &mneme_memory::EvidenceView,
    ) -> Premises {
        if evidence.ancestry.is_empty() {
            if self.withheld.is_forgotten(evidence.source) {
                return Premises::forgotten();
            }
            let source = self
                .view
                .evidence_source(evidence)
                .ok()
                .filter(|source| source.record.scope == *self.scope);
            let Some(source) = source else {
                return Premises::undisclosed();
            };
            let kind = match source.derived_from {
                None => EdgeKind::IndependentRoot,
                Some(_) => EdgeKind::CorroboratedBy,
            };
            return match self.add_source_chain(out, source) {
                Some(id) => Premises::of(vec![id], kind),
                None => Premises::undisclosed(),
            };
        }
        if evidence
            .ancestry
            .iter()
            .any(|ancestor| self.withheld.is_forgotten(*ancestor))
        {
            return Premises::forgotten();
        }
        let ancestors = evidence
            .ancestry
            .iter()
            .map(|ancestor| self.ancestor_node(out, *ancestor))
            .collect::<Option<Vec<_>>>();
        match ancestors {
            Some(ids) => Premises::of(ids, EdgeKind::DerivedFrom),
            None => Premises::undisclosed(),
        }
    }

    /// The node an excerpt's declared ancestor is, when this view shows it.
    fn ancestor_node(&self, out: &mut Collector, ancestor: mneme_core::RecordId) -> Option<String> {
        let record = self.records.get(&ancestor)?;
        match record.kind {
            mneme_core::RecordKind::SourceRevision => {
                let source = mneme_memory::SourceView::parse((*record).clone()).ok()?;
                self.add_source_chain(out, source)
            }
            mneme_core::RecordKind::Evidence
            | mneme_core::RecordKind::Assertion
            | mneme_core::RecordKind::Derivation => Some(node_id(ancestor)),
            _ => None,
        }
    }

    fn add_claim(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(claim) = mneme_memory::AssertionView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let id = node_id(record.record_id);
        if let Some(at) = self.valid_at
            && !holds_at(claim.valid_time, at)
        {
            out.outside_valid_time = out.outside_valid_time.saturating_add(1);
            out.excluded.insert(id);
            return;
        }
        let is_withdrawn = self.withheld.is_withdrawn(record.record_id);
        let node = Node {
            id: id.clone(),
            kind: NodeKind::Claim,
            label: bounded(&claim_label(&claim, is_withdrawn)),
            grounding: Grounding::Supported,
            eligible: !is_withdrawn && claim.lifecycle != mneme_core::Lifecycle::Retracted,
        };
        if !out.add(node) {
            return;
        }
        out.counts.claims = out.counts.claims.saturating_add(1);
        for excerpt in &claim.evidence {
            match self.roster_entry(*excerpt, record.record_id) {
                Roster::Supports => {
                    out.support(vec![node_id(*excerpt)], &id, EdgeKind::CorroboratedBy);
                }
                Roster::Ignored => {}
                Roster::Undisclosed => {
                    out.partial.insert(id.clone());
                }
            }
        }
    }

    /// What one excerpt on a claim's evidence roster contributes.
    fn roster_entry(&self, excerpt: mneme_core::RecordId, claim: mneme_core::RecordId) -> Roster {
        if self.withheld.is_forgotten(excerpt) {
            return Roster::Ignored;
        }
        let Some(record) = self.records.get(&excerpt) else {
            return Roster::Undisclosed;
        };
        if record.kind != mneme_core::RecordKind::Evidence {
            return Roster::Ignored;
        }
        match mneme_memory::EvidenceView::parse((*record).clone()) {
            Ok(evidence)
                if evidence.assertion == claim
                    && evidence.relation == mneme_memory::SupportRelation::Supports =>
            {
                Roster::Supports
            }
            Ok(_) => Roster::Ignored,
            Err(_) => Roster::Undisclosed,
        }
    }

    fn add_summary(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(summary) = mneme_memory::DerivationView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let id = node_id(record.record_id);
        let eligible = self.derivation_eligible(&summary);
        let node = Node {
            id: id.clone(),
            kind: NodeKind::Summary,
            label: bounded(&summary_label(&summary, eligible)),
            grounding: Grounding::Supported,
            eligible,
        };
        if !out.add(node) {
            return;
        }
        out.counts.summaries = out.counts.summaries.saturating_add(1);
        let premises = summary
            .premises
            .iter()
            .map(|premise| self.premise_node(*premise))
            .collect::<Vec<_>>();
        // A forgotten premise can never hold again, so the derivation has no
        // support at all rather than an undisclosed one.
        if !premises.contains(&Premise::Forgotten) {
            match premises.iter().map(Premise::id).collect::<Option<Vec<_>>>() {
                Some(ids) => out.support(ids, &id, EdgeKind::DerivedFrom),
                None => {
                    out.partial.insert(id.clone());
                }
            }
        }
        if !self.withheld.is_forgotten(summary.conclusion) {
            out.support(
                vec![id],
                &node_id(summary.conclusion),
                EdgeKind::DerivedFrom,
            );
        }
    }

    fn premise_node(&self, premise: mneme_core::RecordId) -> Premise {
        if self.withheld.is_forgotten(premise) {
            return Premise::Forgotten;
        }
        match self.records.get(&premise).map(|record| record.kind) {
            Some(mneme_core::RecordKind::Assertion | mneme_core::RecordKind::Derivation) => {
                Premise::Shown(node_id(premise))
            }
            _ => Premise::Undisclosed,
        }
    }

    /// The engine's eligibility for a derivation: not withdrawn, declared
    /// complete, evaluated no later than the viewed revision, and every
    /// premise an admissible kind, claims accepted.
    fn derivation_eligible(&self, summary: &mneme_memory::DerivationView) -> bool {
        let viewed = self.view.snapshot().sequence;
        let is_evaluated = self
            .sequences
            .get(&summary.evaluation_revision)
            .is_some_and(|sequence| *sequence <= viewed);
        !self.withheld.is_withdrawn(summary.record.record_id)
            && summary.is_complete()
            && !summary.premises.is_empty()
            && is_evaluated
            && summary
                .premises
                .iter()
                .all(|premise| self.is_admissible_premise(*premise))
    }

    fn is_admissible_premise(&self, premise: mneme_core::RecordId) -> bool {
        let Some(record) = self.records.get(&premise) else {
            // Undisclosed: the premise's own grounding decides, as unknown.
            return true;
        };
        match record.kind {
            mneme_core::RecordKind::Assertion => {
                mneme_memory::AssertionView::parse((*record).clone()).is_ok_and(|claim| {
                    claim.lifecycle == mneme_core::Lifecycle::Accepted
                        && !self.withheld.is_withdrawn(premise)
                        && self.view.accepted_decision(&claim).unwrap_or(false)
                })
            }
            mneme_core::RecordKind::Derivation | mneme_core::RecordKind::Episode => true,
            _ => false,
        }
    }

    /// A decision is recorded outside support: retraction never collapses
    /// it, and no excerpt is scanned for it.
    fn add_decision(&self, out: &mut Collector, record: &mneme_core::RecordEnvelope) {
        let Ok(decision) = mneme_memory::DecisionView::parse(record.clone()) else {
            out.unreadable = out.unreadable.saturating_add(1);
            return;
        };
        let node = Node {
            id: node_id(record.record_id),
            kind: NodeKind::Decision,
            label: bounded(&format!(
                "{}: {}",
                decision.decision_kind.name(),
                decision.outcome
            )),
            grounding: Grounding::Detached,
            eligible: !self.withheld.is_withdrawn(record.record_id),
        };
        if out.add(node) {
            out.counts.decisions = out.counts.decisions.saturating_add(1);
        }
    }
}

/// The support an excerpt rests on, if it can be disclosed.
struct Premises {
    support: Option<(Vec<String>, EdgeKind)>,
    /// False when the excerpt's support exists but cannot be shown.
    is_disclosed: bool,
    is_eligible: bool,
}

impl Premises {
    fn of(premises: Vec<String>, kind: EdgeKind) -> Self {
        Premises {
            support: Some((premises, kind)),
            is_disclosed: true,
            is_eligible: true,
        }
    }

    /// A forgotten source or ancestor: the excerpt grounds nothing.
    fn forgotten() -> Self {
        Premises {
            support: None,
            is_disclosed: true,
            is_eligible: false,
        }
    }

    fn undisclosed() -> Self {
        Premises {
            support: None,
            is_disclosed: false,
            is_eligible: true,
        }
    }
}

enum Roster {
    Supports,
    Ignored,
    Undisclosed,
}

#[derive(PartialEq, Eq)]
enum Premise {
    Shown(String),
    Forgotten,
    Undisclosed,
}

impl Premise {
    fn id(&self) -> Option<String> {
        match self {
            Premise::Shown(id) => Some(id.clone()),
            Premise::Forgotten | Premise::Undisclosed => None,
        }
    }
}

/// A source's node identity: the content digest of its exact revision, or
/// the revision pin when it has none, so copies of one content are one node.
fn source_node_id(source: &mneme_memory::SourceView) -> String {
    match source.digest().or(source.prior_digest) {
        Some(digest) => format!("content:{}", digest.to_hex()),
        None => format!(
            "revision:{}@{}",
            source.record.record_id.to_hex(),
            source.record.revision_id.to_hex()
        ),
    }
}

fn source_node(
    source: &mneme_memory::SourceView,
    id: &str,
    parent: &Parent,
    withheld: &Withheld,
) -> Node {
    let (grounding, is_grounded) = match parent {
        Parent::None if source.derived_from.is_none() => (Grounding::Root, true),
        Parent::None | Parent::Found(_) => (Grounding::Supported, true),
        Parent::Forgotten => (Grounding::Supported, false),
        Parent::Undisclosed => (Grounding::Partial, true),
    };
    let name = source
        .path_hint
        .clone()
        .unwrap_or_else(|| format!("source {}", short(source.record.record_id)));
    Node {
        id: id.to_owned(),
        kind: NodeKind::Source,
        label: bounded(&name),
        grounding,
        eligible: is_grounded && !withheld.is_withdrawn(source.record.record_id),
    }
}

fn claim_label(claim: &mneme_memory::AssertionView, is_withdrawn: bool) -> String {
    let withdrawn = if is_withdrawn { " · withdrawn" } else { "" };
    format!(
        "{} = {} · {}{withdrawn}",
        claim.predicate,
        mneme_core::text::render(&claim.value),
        claim.lifecycle.symbol()
    )
}

fn summary_label(summary: &mneme_memory::DerivationView, eligible: bool) -> String {
    let standing = if eligible { "" } else { " · ineligible" };
    format!(
        "{} v{} · {}{standing}",
        summary.rule_id, summary.rule_version, summary.completeness
    )
}

/// Whether a claim's valid time contains `at`. Valid time is half-open,
/// `[start, end)`, as the kernel and the engine read it; an unknown period
/// holds at no particular instant, so a valid-time filter leaves it out.
fn holds_at(valid: mneme_core::ValidTime, at: i64) -> bool {
    match valid {
        mneme_core::ValidTime::Unknown => false,
        mneme_core::ValidTime::Bounded { start, end } => {
            start.is_none_or(|start| start.nanos() <= at) && end.is_none_or(|end| at < end.nanos())
        }
    }
}

fn short(id: mneme_core::RecordId) -> String {
    id.to_hex().chars().take(8).collect()
}

/// `label` in at most [`LABEL_BYTES`] UTF-8 bytes, the ellipsis included.
fn bounded(label: &str) -> String {
    if label.len() <= LABEL_BYTES {
        return label.to_owned();
    }
    let mut end = LABEL_BYTES.saturating_sub(ELLIPSIS.len());
    while !label.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    format!("{}{ELLIPSIS}", label.get(..end).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bounded_label_fits_its_byte_limit_with_the_ellipsis() {
        let ascii = bounded(&"x".repeat(400));
        assert_eq!(ascii.len(), LABEL_BYTES);
        assert!(ascii.ends_with(ELLIPSIS));
        let wide = bounded(&"é".repeat(200));
        assert!(wide.len() <= LABEL_BYTES);
        assert!(wide.ends_with(ELLIPSIS));
        let exact = "y".repeat(LABEL_BYTES);
        assert_eq!(bounded(&exact), exact);
    }

    #[test]
    fn valid_time_is_half_open() {
        let start = mneme_core::Timestamp::from_nanos(10);
        let end = mneme_core::Timestamp::from_nanos(20);
        let period = mneme_core::ValidTime::between(start, end);
        assert_eq!(period.map(|period| holds_at(period, 9)), Ok(false));
        assert_eq!(period.map(|period| holds_at(period, 10)), Ok(true));
        assert_eq!(period.map(|period| holds_at(period, 19)), Ok(true));
        assert_eq!(period.map(|period| holds_at(period, 20)), Ok(false));
    }
}
