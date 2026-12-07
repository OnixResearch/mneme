//! Read-only bitemporal time travel and support/blast-radius exploration.
//!
//! A scrubbed view reads an exact past revision, but always under the CURRENT
//! eligibility generation: the generation is pinned and held under
//! [`mneme_store::Workspace::eligibility_guard`] for the whole read, the
//! snapshot is loaded with that pin, every record a current forget suppresses
//! is withheld (whatever revision the suppression names), and the snapshot is
//! rechecked before the result is returned. Scrubbing back to a revision from
//! before a source was forgotten therefore never shows that source again.
//!
//! Nothing here writes: the counterfactual retraction preview runs on the
//! returned in-memory graph ([`mneme_notes::direction::epistemics::support`]),
//! so asking "what if retracted?" never advances the workspace revision.

use mneme_notes::direction::epistemics::support::{Edge, EdgeKind, Graph, Limits, Node, NodeKind};
use mneme_notes::direction::epistemics::timeline::{Counts, MAX_STOPS, Stop};

/// Longest node label shown, in bytes.
const LABEL_BYTES: usize = 160;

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
    /// The revision whose records the graph shows.
    pub viewed: mneme_core::WorkspaceRevisionId,
    /// The newest committed revisions, oldest first; the viewed stop has counts.
    pub stops: Vec<Stop>,
    /// Older revisions exist beyond the window.
    pub stops_truncated: bool,
    pub graph: Graph,
    /// Records of each kind in view, before the graph's node bound.
    pub counts: Counts,
    /// Claims the valid-time filter left out, including claims whose valid
    /// time is unknown.
    pub outside_valid_time: u32,
}

impl Exploration {
    /// Whether the view shows a revision other than the live head.
    pub fn is_historical(&self) -> bool {
        self.viewed != self.metadata.revision
    }
}

/// Node identity of a record in an exploration graph.
pub fn node_id(record: mneme_core::RecordId) -> String {
    record.to_hex()
}

/// Read the timeline window and the support graph at the requested revision.
pub fn explore(
    reader: &super::runtime::ViewReader,
    request: &Request,
) -> Result<Exploration, super::super::UiError> {
    let workspace = reader.workspace_handle()?;
    read(&workspace, &reader.scope, request)
}

fn read(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    request: &Request,
) -> Result<Exploration, super::super::UiError> {
    let generation = workspace.eligibility_generation()?;
    // No forget can commit its barrier while this guard is held, and a forget
    // that committed first makes the guard refuse.
    let _guard = workspace.eligibility_guard(generation)?;
    let metadata = super::ViewMetadata::capture(workspace, scope)?;
    let (mut stops, stops_truncated) = timeline_stops(workspace)?;
    let viewed = viewed_revision(&stops, request, metadata.revision)?;
    let suppressions = workspace.active_suppressions()?;
    let snapshot = workspace.snapshot_at(viewed, Some(generation))?;
    let context = mneme_memory::view_context(workspace, &snapshot)?;
    let view = mneme_memory::View::with_retention(
        snapshot,
        workspace.root(),
        context.history,
        context.revision_sequences,
        suppressions.clone(),
    )
    .with_access(mneme_memory::Access::scopes([scope.clone()]));
    let collected = collect(&view, scope, &suppressions, request.valid_at);
    workspace.recheck(view.snapshot())?;
    let viewed_hex = viewed.to_hex();
    for stop in stops.iter_mut().filter(|stop| stop.revision == viewed_hex) {
        stop.counts = Some(collected.counts);
    }
    Ok(Exploration {
        metadata,
        viewed,
        stops,
        stops_truncated,
        graph: Graph::new(collected.nodes, collected.edges, Limits::default()),
        counts: collected.counts,
        outside_valid_time: collected.outside_valid_time,
    })
}

/// The newest [`MAX_STOPS`] committed revisions, oldest first.
fn timeline_stops(
    workspace: &mneme_store::Workspace,
) -> Result<(Vec<Stop>, bool), super::super::UiError> {
    let head = workspace.current_sequence()?;
    let first = head.saturating_sub(u64::from(MAX_STOPS.saturating_sub(1)));
    let mut revisions = Vec::new();
    for sequence in first..=head {
        if let Some(revision) = workspace.revision_at_sequence(sequence)? {
            revisions.push((sequence, revision));
        }
    }
    let named = revisions.iter().map(|(_, revision)| *revision).collect();
    let commits = workspace.revision_commits_for(&named)?;
    let stops = revisions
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

fn viewed_revision(
    stops: &[Stop],
    request: &Request,
    head: mneme_core::WorkspaceRevisionId,
) -> Result<mneme_core::WorkspaceRevisionId, super::super::UiError> {
    let Some(recorded) = request.recorded.as_deref() else {
        return Ok(head);
    };
    if !stops.iter().any(|stop| stop.revision == recorded) {
        return Err(super::super::UiError::State(
            "the scrubbed revision is outside the timeline window".to_owned(),
        ));
    }
    mneme_core::WorkspaceRevisionId::from_hex(recorded)
        .map_err(|reason| super::super::UiError::State(format!("scrubbed revision: {reason}")))
}

/// Nodes and edges disclosed by one view, before the graph bounds.
#[derive(Default)]
struct Collected {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    counts: Counts,
    outside_valid_time: u32,
}

/// Record identities a current suppression withholds from support.
struct Withheld {
    /// Forgotten identities: never shown, at any revision.
    forgotten: std::collections::BTreeSet<mneme_core::RecordId>,
    /// Withdrawn identities: shown, but never supporting anything.
    withdrawn: std::collections::BTreeSet<mneme_core::RecordId>,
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

    fn supports(&self, id: mneme_core::RecordId) -> bool {
        !self.forgotten.contains(&id) && !self.withdrawn.contains(&id)
    }
}

fn collect(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    suppressions: &[mneme_store::RetentionSuppression],
    valid_at: Option<i64>,
) -> Collected {
    let withheld = Withheld::of(suppressions);
    let records = view
        .snapshot()
        .records
        .iter()
        .filter(|record| record.scope == *scope && !withheld.forgotten.contains(&record.record_id))
        .collect::<Vec<_>>();
    let sources = records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::SourceRevision)
        .filter_map(|record| mneme_memory::SourceView::parse((*record).clone()).ok())
        .collect::<Vec<_>>();
    let evidence = records
        .iter()
        .filter(|record| record.kind == mneme_core::RecordKind::Evidence)
        .filter_map(|record| mneme_memory::EvidenceView::parse((*record).clone()).ok())
        .filter(|evidence| evidence.relation == mneme_memory::SupportRelation::Supports)
        .filter(|evidence| withheld.supports(evidence.record.record_id))
        .filter(|evidence| withheld.supports(evidence.source))
        .collect::<Vec<_>>();
    let mut collected = Collected::default();
    let derived = add_sources(&mut collected, &sources, &withheld);
    add_evidence(&mut collected, &evidence, &derived);
    for record in &records {
        match record.kind {
            mneme_core::RecordKind::Assertion => add_claim(&mut collected, record, valid_at),
            mneme_core::RecordKind::Derivation => add_summary(&mut collected, record),
            mneme_core::RecordKind::Decision => add_decision(&mut collected, record, &evidence),
            _ => {}
        }
    }
    collected
}

/// Add source nodes and their derivation edges; return the derived sources.
fn add_sources(
    collected: &mut Collected,
    sources: &[mneme_memory::SourceView],
    withheld: &Withheld,
) -> std::collections::BTreeSet<mneme_core::RecordId> {
    let mut derived = std::collections::BTreeSet::new();
    for source in sources {
        let id = source.record.record_id;
        let label = source
            .path_hint
            .clone()
            .unwrap_or_else(|| format!("source {}", short(id)));
        collected.nodes.push(node(id, NodeKind::Source, &label));
        collected.counts.sources = collected.counts.sources.saturating_add(1);
        if let Some(upstream) = source.derived_from {
            derived.insert(id);
            if withheld.supports(upstream.source()) {
                collected
                    .edges
                    .push(edge(upstream.source(), EdgeKind::DerivedFrom, id));
            }
        }
    }
    derived
}

/// A supporting excerpt from an original source is an independent root of
/// its claim; one from a derived source only corroborates it.
fn add_evidence(
    collected: &mut Collected,
    evidence: &[mneme_memory::EvidenceView],
    derived: &std::collections::BTreeSet<mneme_core::RecordId>,
) {
    for item in evidence {
        let kind = if derived.contains(&item.source) {
            EdgeKind::CorroboratedBy
        } else {
            EdgeKind::IndependentRoot
        };
        collected
            .edges
            .push(edge(item.source, kind, item.assertion));
    }
}

fn add_claim(
    collected: &mut Collected,
    record: &mneme_core::RecordEnvelope,
    valid_at: Option<i64>,
) {
    let Ok(claim) = mneme_memory::AssertionView::parse(record.clone()) else {
        return;
    };
    if let Some(at) = valid_at
        && !holds_at(claim.valid_time, at)
    {
        collected.outside_valid_time = collected.outside_valid_time.saturating_add(1);
        return;
    }
    let label = format!(
        "{} = {} · {}",
        claim.predicate,
        mneme_core::text::render(&claim.value),
        claim.lifecycle.symbol()
    );
    collected
        .nodes
        .push(node(record.record_id, NodeKind::Claim, &label));
    collected.counts.claims = collected.counts.claims.saturating_add(1);
}

fn add_summary(collected: &mut Collected, record: &mneme_core::RecordEnvelope) {
    let Ok(summary) = mneme_memory::DerivationView::parse(record.clone()) else {
        return;
    };
    let id = record.record_id;
    let label = format!(
        "{} v{} · {}",
        summary.rule_id, summary.rule_version, summary.completeness
    );
    collected.nodes.push(node(id, NodeKind::Summary, &label));
    collected.counts.summaries = collected.counts.summaries.saturating_add(1);
    for premise in &summary.premises {
        collected
            .edges
            .push(edge(*premise, EdgeKind::DerivedFrom, id));
    }
    collected
        .edges
        .push(edge(id, EdgeKind::DerivedFrom, summary.conclusion));
}

fn add_decision(
    collected: &mut Collected,
    record: &mneme_core::RecordEnvelope,
    evidence: &[mneme_memory::EvidenceView],
) {
    let Ok(decision) = mneme_memory::DecisionView::parse(record.clone()) else {
        return;
    };
    let id = record.record_id;
    let label = format!("{}: {}", decision.decision_kind.name(), decision.outcome);
    collected.nodes.push(node(id, NodeKind::Decision, &label));
    collected.counts.decisions = collected.counts.decisions.saturating_add(1);
    collected
        .edges
        .push(edge(decision.target, EdgeKind::DerivedFrom, id));
    for item in evidence
        .iter()
        .filter(|item| decision.evidence.contains(&item.record.record_id))
    {
        collected
            .edges
            .push(edge(item.source, EdgeKind::CorroboratedBy, id));
    }
}

/// Whether a claim's valid time contains `at`. An unknown period holds at no
/// particular instant, so a valid-time filter leaves it out.
fn holds_at(valid: mneme_core::ValidTime, at: i64) -> bool {
    match valid {
        mneme_core::ValidTime::Unknown => false,
        mneme_core::ValidTime::Bounded { start, end } => {
            start.is_none_or(|start| start.nanos() <= at) && end.is_none_or(|end| at <= end.nanos())
        }
    }
}

fn node(id: mneme_core::RecordId, kind: NodeKind, label: &str) -> Node {
    Node {
        id: node_id(id),
        kind,
        label: bounded(label),
    }
}

fn edge(from: mneme_core::RecordId, kind: EdgeKind, to: mneme_core::RecordId) -> Edge {
    Edge {
        from: node_id(from),
        to: node_id(to),
        kind,
    }
}

fn short(id: mneme_core::RecordId) -> String {
    id.to_hex().chars().take(8).collect()
}

fn bounded(label: &str) -> String {
    let mut end = label.len().min(LABEL_BYTES);
    while !label.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    let mut text = label[..end].to_owned();
    if end < label.len() {
        text.push('…');
    }
    text
}
