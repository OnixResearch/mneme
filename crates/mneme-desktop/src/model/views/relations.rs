//! Bounded relation graphs rooted at one entity.

/// One bounded graph request rooted at an entity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphQuery {
    pub root: mneme_core::RecordId,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_depth: usize,
}

impl GraphQuery {
    /// A query with explicit node, edge, and depth bounds.
    #[allow(unknown_lints, usize_in_public_api)] // graph bounds mirror collection lengths
    pub fn new(
        root: mneme_core::RecordId,
        max_nodes: usize,
        max_edges: usize,
        max_depth: usize,
    ) -> Self {
        GraphQuery {
            root,
            max_nodes,
            max_edges,
            max_depth,
        }
    }
}

/// A canonical entity in the bounded graph, plus directly associated provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphNode {
    pub projection: super::entities::ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub label: String,
    pub depth: usize,
    pub properties: Vec<super::entities::PropertyControl>,
    pub documents: Vec<mneme_core::RecordId>,
    pub assertions: Vec<mneme_core::RecordId>,
    pub evidence: Vec<mneme_core::RecordId>,
}

/// Available provenance for one canonical relation edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdgeProvenance {
    pub relation: mneme_core::RecordId,
    pub revision: mneme_core::RevisionId,
    pub recorded: mneme_core::RecordedTime,
    pub scope: mneme_core::ScopeId,
    pub relation_type: String,
    pub properties: mneme_core::Value,
    pub explanation: String,
}

/// One canonical relation edge between two included entity nodes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphEdge {
    pub projection: super::entities::ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub from: mneme_core::RecordId,
    pub to: mneme_core::RecordId,
    pub provenance: GraphEdgeProvenance,
}

/// Explicit bounds and truncation evidence for a graph result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphCoverage {
    pub node_limit_reached: bool,
    pub edge_limit_reached: bool,
    pub depth_limit_reached: bool,
    pub ignored_non_entity_relations: usize,
}

/// One bounded graph result. Absence never establishes a negative relation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GraphPage {
    pub metadata: super::ViewMetadata,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub max_nodes: usize,
    pub max_edges: usize,
    pub max_depth: usize,
    pub coverage: GraphCoverage,
}

impl GraphPage {
    /// Human-readable coverage and an explicit non-existence disclaimer.
    pub fn coverage_label(&self) -> String {
        let mut reasons = Vec::new();
        if self.coverage.node_limit_reached {
            reasons.push("node limit reached");
        }
        if self.coverage.edge_limit_reached {
            reasons.push("edge limit reached");
        }
        if self.coverage.depth_limit_reached {
            reasons.push("depth limit reached");
        }
        if reasons.is_empty() {
            reasons.push("within declared limits");
        }
        if self.coverage.ignored_non_entity_relations > 0 {
            reasons.push("non-entity relations omitted");
        }
        format!(
            "{} nodes · {} edges · depth ≤ {} · node limit {} · edge limit {} · {} · omitted nodes/edges are not evidence of absence",
            self.nodes.len(),
            self.edges.len(),
            self.max_depth,
            self.max_nodes,
            self.max_edges,
            reasons.join(", ")
        )
    }
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub(crate) fn build_graph_page(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &GraphQuery,
) -> Result<GraphPage, super::super::UiError> {
    let limits = graph_limits(query)?;
    let snapshot = workspace.snapshot()?;
    validate_root(&snapshot, scope, query.root)?;
    let metadata = super::ViewMetadata::from_snapshot(&snapshot, scope);
    let entities = graph_entities(&snapshot, scope);
    let indexes = graph_record_indexes(&snapshot, scope);
    let (walk, ignored) = walk_snapshot(&snapshot, scope, &entities, query.root, limits);
    let nodes = graph_nodes(&walk, &entities, &indexes)?;
    Ok(finish_page(metadata, nodes, walk, limits, ignored))
}

fn validate_root(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    requested: mneme_core::RecordId,
) -> Result<(), super::super::UiError> {
    let root = snapshot
        .records
        .iter()
        .find(|record| record.record_id == requested)
        .ok_or(mneme_doc::DocumentError::Missing(requested))?;
    if root.scope != *scope {
        return Err(super::super::UiError::Denied);
    }
    if root.kind != mneme_core::RecordKind::Entity {
        return Err(super::super::UiError::State(
            "graph root is not an entity record".to_owned(),
        ));
    }
    Ok(())
}

type EntityIndex<'a> =
    std::collections::BTreeMap<mneme_core::RecordId, &'a mneme_core::RecordEnvelope>;

fn graph_entities<'a>(
    snapshot: &'a mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> EntityIndex<'a> {
    snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope && record.kind == mneme_core::RecordKind::Entity)
        .map(|record| (record.record_id, record))
        .collect()
}

fn walk_snapshot(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    entities: &EntityIndex<'_>,
    root: mneme_core::RecordId,
    limits: GraphLimits,
) -> (GraphWalk, usize) {
    let (relations, adjacency, ignored) = relation_index(snapshot, scope, entities);
    let walk = walk_graph(GraphWalkOptions {
        root,
        relations: &relations,
        adjacency: &adjacency,
        max_nodes: limits.nodes,
        max_edges: limits.edges,
        max_depth: limits.depth,
    });
    (walk, ignored)
}

fn finish_page(
    metadata: super::ViewMetadata,
    mut nodes: Vec<GraphNode>,
    walk: GraphWalk,
    limits: GraphLimits,
    ignored_non_entity_relations: usize,
) -> GraphPage {
    nodes.sort_by_key(|node| node.canonical.to_hex());
    let mut edges = walk.edges.into_values().collect::<Vec<_>>();
    edges.sort_by_key(|edge| edge.canonical.to_hex());
    GraphPage {
        metadata,
        nodes,
        edges,
        max_nodes: limits.nodes,
        max_edges: limits.edges,
        max_depth: limits.depth,
        coverage: GraphCoverage {
            node_limit_reached: walk.node_limit_reached,
            edge_limit_reached: walk.edge_limit_reached,
            depth_limit_reached: walk.depth_limit_reached,
            ignored_non_entity_relations,
        },
    }
}

#[derive(Clone, Copy)]
struct GraphLimits {
    nodes: usize,
    edges: usize,
    depth: usize,
}

fn graph_limits(query: &GraphQuery) -> Result<GraphLimits, super::super::UiError> {
    if query.max_nodes == 0 {
        return Err(super::super::UiError::State(
            "graph node limit must be positive".to_owned(),
        ));
    }
    Ok(GraphLimits {
        nodes: query.max_nodes.min(super::limits::GRAPH_MAX_NODES),
        edges: query.max_edges.min(super::limits::GRAPH_MAX_EDGES),
        depth: query.max_depth.min(super::limits::GRAPH_MAX_DEPTH),
    })
}

struct GraphRecordIndexes {
    documents_by_entity:
        std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
    assertions_by_subject:
        std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
    evidence_by_assertion:
        std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
}

type GraphRelation = (
    mneme_core::RecordEnvelope,
    mneme_core::RecordId,
    mneme_core::RecordId,
);
type GraphAdjacency = std::collections::BTreeMap<mneme_core::RecordId, Vec<usize>>;

struct GraphWalk {
    included: std::collections::BTreeSet<mneme_core::RecordId>,
    depths: std::collections::BTreeMap<mneme_core::RecordId, usize>,
    edges: std::collections::HashMap<mneme_core::RecordId, GraphEdge>,
    node_limit_reached: bool,
    edge_limit_reached: bool,
    depth_limit_reached: bool,
}

struct GraphWalkOptions<'a> {
    root: mneme_core::RecordId,
    relations: &'a [GraphRelation],
    adjacency: &'a GraphAdjacency,
    max_nodes: usize,
    max_edges: usize,
    max_depth: usize,
}

struct GraphVisitOptions<'a> {
    node: mneme_core::RecordId,
    depth: usize,
    index: usize,
    relations: &'a [GraphRelation],
    max_nodes: usize,
    max_edges: usize,
    max_depth: usize,
}

fn graph_record_indexes(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
) -> GraphRecordIndexes {
    let mut indexes = GraphRecordIndexes {
        documents_by_entity: std::collections::BTreeMap::new(),
        assertions_by_subject: std::collections::BTreeMap::new(),
        evidence_by_assertion: std::collections::BTreeMap::new(),
    };
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.scope == *scope)
    {
        index_bound_record(&mut indexes, record);
    }
    indexes
}

fn index_bound_record(indexes: &mut GraphRecordIndexes, record: &mneme_core::RecordEnvelope) {
    match record.kind {
        mneme_core::RecordKind::Document => index_binding(
            &mut indexes.documents_by_entity,
            record.record_id,
            mneme_doc::DocumentView::parse(record.clone())
                .ok()
                .and_then(|doc| doc.entity),
        ),
        mneme_core::RecordKind::Assertion => index_binding(
            &mut indexes.assertions_by_subject,
            record.record_id,
            payload_target(record, "subject"),
        ),
        mneme_core::RecordKind::Evidence => index_binding(
            &mut indexes.evidence_by_assertion,
            record.record_id,
            payload_target(record, "assertion"),
        ),
        _ => {}
    }
}

fn index_binding(
    index: &mut std::collections::BTreeMap<mneme_core::RecordId, Vec<mneme_core::RecordId>>,
    source: mneme_core::RecordId,
    target: Option<mneme_core::RecordId>,
) {
    if let Some(target) = target {
        index.entry(target).or_default().push(source);
    }
}

fn payload_target(record: &mneme_core::RecordEnvelope, name: &str) -> Option<mneme_core::RecordId> {
    record
        .payload
        .get(name)
        .and_then(super::super::reference_target)
}

fn relation_index(
    snapshot: &mneme_store::Snapshot,
    scope: &mneme_core::ScopeId,
    entities: &EntityIndex<'_>,
) -> (Vec<GraphRelation>, GraphAdjacency, usize) {
    let mut relations = Vec::with_capacity(snapshot.records.len());
    let mut adjacency = GraphAdjacency::new();
    let mut ignored = 0usize;
    for record in scoped_relations(snapshot, scope) {
        let Some((from, to)) = entity_endpoints(record, entities) else {
            ignored = ignored.saturating_add(1);
            continue;
        };
        let index = relations.len();
        relations.push((record.clone(), from, to));
        adjacency.entry(from).or_default().push(index);
        adjacency.entry(to).or_default().push(index);
    }
    (relations, adjacency, ignored)
}

fn scoped_relations<'a>(
    snapshot: &'a mneme_store::Snapshot,
    scope: &'a mneme_core::ScopeId,
) -> impl Iterator<Item = &'a mneme_core::RecordEnvelope> {
    snapshot.records.iter().filter(move |record| {
        record.scope == *scope && record.kind == mneme_core::RecordKind::Relation
    })
}

fn entity_endpoints(
    record: &mneme_core::RecordEnvelope,
    entities: &EntityIndex<'_>,
) -> Option<(mneme_core::RecordId, mneme_core::RecordId)> {
    let from = payload_target(record, "from").filter(|id| entities.contains_key(id))?;
    let to = payload_target(record, "to").filter(|id| entities.contains_key(id))?;
    Some((from, to))
}

fn walk_graph(options: GraphWalkOptions<'_>) -> GraphWalk {
    let GraphWalkOptions {
        root,
        relations,
        adjacency,
        max_nodes,
        max_edges,
        max_depth,
    } = options;
    let mut walk = GraphWalk {
        included: std::collections::BTreeSet::from([root]),
        depths: std::collections::BTreeMap::from([(root, 0usize)]),
        edges: std::collections::HashMap::with_capacity(max_edges),
        node_limit_reached: false,
        edge_limit_reached: false,
        depth_limit_reached: false,
    };
    let mut queue = std::collections::VecDeque::from([(root, 0usize)]);
    while let Some((node, depth)) = queue.pop_front() {
        let Some(indices) = adjacency.get(&node) else {
            continue;
        };
        for index in indices {
            visit_graph_relation(
                &mut walk,
                &mut queue,
                GraphVisitOptions {
                    node,
                    depth,
                    index: *index,
                    relations,
                    max_nodes,
                    max_edges,
                    max_depth,
                },
            );
        }
    }
    walk
}

fn visit_graph_relation(
    walk: &mut GraphWalk,
    queue: &mut std::collections::VecDeque<(mneme_core::RecordId, usize)>,
    options: GraphVisitOptions<'_>,
) {
    let GraphVisitOptions {
        node,
        depth,
        index,
        relations,
        max_nodes,
        max_edges,
        max_depth,
    } = options;
    let (relation, from, to) = &relations[index];
    if walk.edges.contains_key(&relation.record_id) {
        return;
    }
    let other = if *from == node { *to } else { *from };
    if walk.edges.len() >= max_edges {
        walk.edge_limit_reached = true;
        return;
    }
    if !walk.included.contains(&other) {
        if depth >= max_depth {
            walk.depth_limit_reached = true;
            return;
        }
        if walk.included.len() >= max_nodes {
            walk.node_limit_reached = true;
            return;
        }
        walk.included.insert(other);
        walk.depths.insert(other, depth + 1);
        queue.push_back((other, depth + 1));
    }
    add_graph_edge(walk, relation, *from, *to, max_edges);
}

fn add_graph_edge(
    walk: &mut GraphWalk,
    relation: &mneme_core::RecordEnvelope,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    max_edges: usize,
) {
    if walk.edges.len() >= max_edges {
        walk.edge_limit_reached = true;
        return;
    }
    let edge = GraphEdge {
        projection: super::entities::ProjectionId(format!("edge.{}", relation.record_id)),
        canonical: relation.record_id,
        from,
        to,
        provenance: edge_provenance(relation),
    };
    walk.edges.insert(relation.record_id, edge);
}

fn edge_provenance(relation: &mneme_core::RecordEnvelope) -> GraphEdgeProvenance {
    let properties = relation
        .payload
        .get("properties")
        .cloned()
        .unwrap_or_else(|| mneme_core::Value::dictionary([]));
    GraphEdgeProvenance {
        relation: relation.record_id,
        revision: relation.revision_id,
        recorded: relation.recorded,
        scope: relation.scope.clone(),
        relation_type: relation_kind_label(relation),
        properties,
        explanation: edge_explanation(relation),
    }
}

fn relation_kind_label(relation: &mneme_core::RecordEnvelope) -> String {
    relation
        .payload
        .get("relation-type")
        .and_then(mneme_core::Value::as_symbol)
        .map_or("<untyped>", |symbol| symbol.as_str())
        .to_owned()
}

fn edge_explanation(relation: &mneme_core::RecordEnvelope) -> String {
    format!(
        "canonical relation record {} at revision {}; this is available edge provenance, not a derived-rule claim",
        relation.record_id, relation.revision_id
    )
}

fn graph_nodes(
    walk: &GraphWalk,
    entities: &std::collections::BTreeMap<mneme_core::RecordId, &mneme_core::RecordEnvelope>,
    indexes: &GraphRecordIndexes,
) -> Result<Vec<GraphNode>, super::super::UiError> {
    walk.included
        .iter()
        .copied()
        .map(|id| {
            let record = entities
                .get(&id)
                .copied()
                .ok_or(mneme_doc::DocumentError::Missing(id))?;
            let assertions = indexes
                .assertions_by_subject
                .get(&id)
                .cloned()
                .unwrap_or_default();
            let evidence = assertions
                .iter()
                .flat_map(|assertion| {
                    indexes
                        .evidence_by_assertion
                        .get(assertion)
                        .cloned()
                        .unwrap_or_default()
                })
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            Ok(GraphNode {
                projection: super::entities::ProjectionId(format!("component.{}", id)),
                canonical: id,
                label: record
                    .payload
                    .get("label")
                    .and_then(mneme_core::Value::as_string)
                    .unwrap_or("<unlabelled>")
                    .to_owned(),
                depth: walk.depths.get(&id).copied().unwrap_or(0),
                properties: super::super::entity_property_controls(record),
                documents: indexes
                    .documents_by_entity
                    .get(&id)
                    .cloned()
                    .unwrap_or_default(),
                assertions,
                evidence,
            })
        })
        .collect()
}
