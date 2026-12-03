//! Interactive graph and cluster explorer model backed by the SQLite metadata
//! projection (`entities`, `relations`, `documents`) and targeted single-record
//! lookups.
//!
//! Every view is bounded and read-only over one committed revision and erasure
//! generation. Viewing a `proposed` edge never promotes it; acceptance or
//! rejection commits a new relation revision only on explicit user action.

/// Default node cap for bounded graph/cluster views.
pub const CLUSTER_DEFAULT_NODES: u32 = 40;
/// Hard node cap for bounded graph/cluster views.
pub const CLUSTER_MAX_NODES: u32 = 200;
/// Default edge cap for bounded graph/cluster views.
pub const CLUSTER_DEFAULT_EDGES: u32 = 80;
/// Hard edge cap for bounded graph/cluster views.
pub const CLUSTER_MAX_EDGES: u32 = 400;
/// Default neighborhood traversal depth.
pub const CLUSTER_DEFAULT_DEPTH: u32 = 2;
/// Hard neighborhood traversal depth cap.
pub const CLUSTER_MAX_DEPTH: u32 = 6;

/// Maximum SQLite metadata pages scanned when searching or seeding a large vault.
const MAX_ENTITY_SCAN_PAGES: u32 = 10;
/// Maximum SQLite relation rows fetched per overview page.
const OVERVIEW_RELATION_PAGE: u32 = 1_000;
/// Maximum relation blobs inspected when filtering for proposed edges.
const MAX_PROPOSAL_INSPECTIONS: usize = 600;
/// Maximum verbatim quote bytes extracted from a retained source span.
const MAX_QUOTE_BYTES: usize = 1_024;
/// Steps of the deterministic seeded force + cluster layout.
const LAYOUT_STEPS: usize = 96;
/// Gentle pull towards each cluster sector's centroid.
const CLUSTER_COHESION: f32 = 0.28;
/// Gentle center gravity so disconnected components stay in frame.
const CENTER_GRAVITY: f32 = 0.22;
/// Relative spring stiffness for proposed cross-links vs accepted edges.
const PROPOSED_EDGE_WEIGHT: f32 = 0.55;
/// Relative spring stiffness for accepted cross-links.
const ACCEPTED_EDGE_WEIGHT: f32 = 1.0;
/// Relative spring stiffness for rejected cross-links when they are shown.
const REJECTED_EDGE_WEIGHT: f32 = 0.25;
/// Golden angle in radians for deterministic spiral seeding.
const GOLDEN_ANGLE_RAD: f32 = 2.399_963;

/// Exploration mode for the interactive graph & cluster pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExplorerMode {
    /// Ego neighborhood within `depth` hops of a center entity.
    Neighborhood,
    /// Connected-component / topic-cluster overview of the active scope.
    #[default]
    Clusters,
    /// Focus on `proposed` relations awaiting human review.
    Proposals,
}

/// How nodes are grouped and colored into clusters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExplorerGrouping {
    /// Connected components (e.g. topic cliques and `lexically_similar` communities).
    #[default]
    Component,
    /// Deterministic Constant-Potts-Model Leiden communities with epistemic edge weights.
    Community,
    /// Entity `entity-type` (`paper`, `author`, `repo`, `bookmark`, `hypothesis`, etc.).
    EntityType,
    /// Dominant incident relation kind (or `isolated`).
    RelationKind,
}

/// Which epistemic statuses are admitted into the graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EpistemicFilter {
    /// Show both `accepted` and `proposed` edges; hide `rejected` edges.
    #[default]
    AllActive,
    /// Show only `proposed` edges and their incident entities.
    ProposedOnly,
    /// Show only `accepted` / deterministic edges and their incident entities.
    AcceptedOnly,
    /// Include `rejected` edges alongside `accepted` and `proposed`.
    IncludeRejected,
}

impl EpistemicFilter {
    /// Whether an edge with `status` is admitted under this filter.
    pub const fn admits(self, status: EdgeEpistemicStatus) -> bool {
        match self {
            Self::AllActive => !matches!(status, EdgeEpistemicStatus::Rejected),
            Self::ProposedOnly => matches!(status, EdgeEpistemicStatus::Proposed),
            Self::AcceptedOnly => matches!(status, EdgeEpistemicStatus::Accepted),
            Self::IncludeRejected => true,
        }
    }
}

/// Epistemic status of one canonical relation edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeEpistemicStatus {
    /// Accepted or deterministic relation (rendered as a solid line).
    Accepted,
    /// Proposed / mined / derived candidate relation (rendered as a dashed line).
    Proposed,
    /// Explicitly rejected relation (hidden by default; rendered dotted when shown).
    Rejected,
}

impl EdgeEpistemicStatus {
    /// Canonical lowercase label for UI badges and filters.
    pub const fn label(self) -> &'static str {
        self.presentation().label
    }

    /// Relative spring stiffness for the deterministic force layout.
    pub const fn layout_weight(self) -> f32 {
        self.presentation().layout_weight
    }

    const fn presentation(self) -> EdgePresentation {
        let (label, layout_weight) = match self {
            Self::Accepted => ("accepted", ACCEPTED_EDGE_WEIGHT),
            Self::Proposed => ("proposed", PROPOSED_EDGE_WEIGHT),
            Self::Rejected => ("rejected", REJECTED_EDGE_WEIGHT),
        };
        EdgePresentation {
            label,
            layout_weight,
        }
    }
}

struct EdgePresentation {
    label: &'static str,
    layout_weight: f32,
}

/// User decision committed on a `proposed` relation edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeDecisionKind {
    Accept,
    Reject,
}

impl EdgeDecisionKind {
    /// `(action_name, status_symbol)` recorded on the committed revision.
    pub const fn stamp(self) -> (&'static str, &'static str) {
        match self {
            Self::Accept => ("accept", "accepted"),
            Self::Reject => ("reject", "rejected"),
        }
    }
}

/// Parameters for one bounded cluster/neighborhood graph query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerQuery {
    pub mode: ExplorerMode,
    pub center: Option<mneme_core::RecordId>,
    pub depth: u32,
    pub max_nodes: u32,
    pub max_edges: u32,
    pub filter_text: String,
    pub relation_type: Option<String>,
    pub cluster_filter: Option<String>,
    pub grouping: ExplorerGrouping,
    pub epistemic: EpistemicFilter,
    /// Constant-Potts-Model resolution `gamma in {0.1, 0.25, 0.5}` used when
    /// `grouping == ExplorerGrouping::Community`.
    pub leiden_resolution: super::leiden::CpmResolution,
}

impl Default for ExplorerQuery {
    fn default() -> Self {
        Self {
            mode: ExplorerMode::Clusters,
            center: None,
            depth: CLUSTER_DEFAULT_DEPTH,
            max_nodes: CLUSTER_DEFAULT_NODES,
            max_edges: CLUSTER_DEFAULT_EDGES,
            filter_text: String::new(),
            relation_type: None,
            cluster_filter: None,
            grouping: ExplorerGrouping::Component,
            epistemic: EpistemicFilter::AllActive,
            leiden_resolution: super::leiden::CpmResolution::Balanced,
        }
    }
}

/// One laid-out entity node in the bounded cluster graph.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerNode {
    pub projection: super::ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub revision: mneme_core::RevisionId,
    pub entity_type: String,
    pub label: String,
    pub external_id: Option<String>,
    pub cluster: String,
    pub depth: u32,
    pub degree: u32,
    pub proposed_degree: u32,
    pub x: f32,
    pub y: f32,
}

/// One canonical relation edge in the bounded cluster graph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerEdge {
    pub projection: super::ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub revision: mneme_core::RevisionId,
    pub from: mneme_core::RecordId,
    pub to: mneme_core::RecordId,
    pub from_index: u32,
    pub to_index: u32,
    pub relation_type: String,
    pub status: EdgeEpistemicStatus,
    pub summary: String,
}

/// Summary of one cluster group rendered in the graph legend and filter chips.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupSummary {
    pub name: String,
    pub node_count: u32,
    pub proposed_edges: u32,
    pub accepted_edges: u32,
    /// Cross-cluster `Proposed` bridge edges incident to this cluster.
    pub proposed_bridge_edges: u32,
    /// Internal edge density `2 * e_c / (n_c * (n_c - 1))` over active
    /// community-forming edges (`0.0` when `node_count < 2`).
    pub internal_density: f64,
}

/// Coverage bounds and truncation indicators for one cluster graph query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerCoverage {
    pub node_limit_reached: bool,
    pub edge_limit_reached: bool,
    pub depth_limit_reached: bool,
    pub candidate_entities_seen: u32,
    pub candidate_relations_seen: u32,
    pub omitted_non_entity_relations: u32,
    pub rejected_relations_hidden: u32,
}

/// One bounded, deterministically laid-out cluster/neighborhood graph.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerGraph {
    pub metadata: super::ViewMetadata,
    pub mode: ExplorerMode,
    pub center: Option<mneme_core::RecordId>,
    pub nodes: Vec<ExplorerNode>,
    pub edges: Vec<ExplorerEdge>,
    pub clusters: Vec<GroupSummary>,
    pub available_relation_types: Vec<String>,
    pub max_nodes: u32,
    pub max_edges: u32,
    pub max_depth: u32,
    pub coverage: ExplorerCoverage,
}

impl ExplorerGraph {
    /// Human-readable coverage line including epistemic & non-absence disclaimer.
    pub fn coverage_label(&self) -> String {
        let proposed_count = self
            .edges
            .iter()
            .filter(|edge| edge.status == EdgeEpistemicStatus::Proposed)
            .fold(0_u32, |count, _| count.saturating_add(1));
        debug_assert!(usize::try_from(proposed_count).is_ok_and(|count| count <= self.edges.len()));
        format!(
            "{} nodes · {} edges ({} proposed) · {} clusters · caps {}/{} · {} · omitted nodes/edges are not evidence of absence",
            self.nodes.len(),
            self.edges.len(),
            proposed_count,
            self.clusters.len(),
            self.max_nodes,
            self.max_edges,
            CapLabels(&self.coverage)
        )
    }
}

struct CapLabels<'a>(&'a ExplorerCoverage);

impl std::fmt::Display for CapLabels<'_> {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut labels = [
            self.0.node_limit_reached.then_some("node cap reached"),
            self.0.edge_limit_reached.then_some("edge cap reached"),
            self.0.depth_limit_reached.then_some("depth cap reached"),
        ]
        .into_iter()
        .flatten();
        let Some(first) = labels.next() else {
            return out.write_str("within declared caps");
        };
        out.write_str(first)?;
        for label in labels {
            out.write_str(", ")?;
            out.write_str(label)?;
        }
        Ok(())
    }
}

/// A document reference navigable via `mneme-desktop` document open/preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentLink {
    pub record_id: mneme_core::RecordId,
    pub title: String,
    pub path: Option<String>,
    pub source_revision_id: Option<mneme_core::RecordId>,
}

/// Detailed read-only provenance inspector for one selected node.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeInspector {
    pub metadata: super::ViewMetadata,
    pub node: ExplorerNode,
    pub properties: Vec<super::PropertyControl>,
    pub documents: Vec<DocumentLink>,
    pub incident_edges: Vec<ExplorerEdge>,
}

/// Detailed read-only provenance inspector for one selected edge.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeInspector {
    pub metadata: super::ViewMetadata,
    pub edge: ExplorerEdge,
    pub from_label: String,
    pub to_label: String,
    pub recorded: mneme_core::RecordedTime,
    pub scope: mneme_core::ScopeId,
    pub source_revision: Option<mneme_core::RecordId>,
    pub source_document: Option<DocumentLink>,
    pub span: Option<(u64, u64)>,
    pub quote: Option<String>,
    pub cosine: Option<String>,
    pub shared_terms: Vec<String>,
    pub datalog_supports: Vec<String>,
    pub blocker_id: Option<String>,
    pub decision_rationale: Option<String>,
    pub decided_by: Option<String>,
    pub properties: Vec<super::PropertyControl>,
    pub availability_note: String,
}

/// Request to commit an explicit Accept or Reject decision on a `proposed` edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeDecisionRequest {
    pub edge: mneme_core::RecordId,
    pub expected_revision: mneme_core::RevisionId,
    pub base: super::ViewMetadata,
    pub decision: EdgeDecisionKind,
    pub rationale: String,
    pub blocker_id: Option<String>,
}

/// Outcome of committing an edge review decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EdgeDecisionOutcome {
    pub revision: mneme_core::WorkspaceRevisionId,
    pub generation: u64,
    pub status_message: String,
}

impl super::ViewReader {
    /// Open a read-only workspace handle sharing the verified-record cache,
    /// without mutating retention-participant registration on every read.
    fn read_only_workspace(&self) -> Result<mneme_store::Workspace, super::UiError> {
        Ok(mneme_store::Workspace::open_read_only_with_cache(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
            self.cache.clone(),
        )?)
    }

    /// Build one bounded graph/cluster view using SQLite metadata projection
    /// indexes without scanning unrelated record blobs.
    pub fn cluster_graph(&self, query: &ExplorerQuery) -> Result<ExplorerGraph, super::UiError> {
        let workspace = self.read_only_workspace()?;
        build_graph(&workspace, &self.scope, query)
    }

    /// Inspect one node's properties, bound documents, and incident edges.
    pub fn inspect_cluster_node(
        &self,
        graph: &ExplorerGraph,
        node_id: mneme_core::RecordId,
    ) -> Result<NodeInspector, super::UiError> {
        let workspace = self.read_only_workspace()?;
        inspect_node_in(&workspace, &self.scope, graph, node_id)
    }

    /// Inspect one edge's provenance (`source-revision`, verbatim quote,
    /// cosine/shared terms, Datalog `supports`) without promoting proposals.
    pub fn inspect_cluster_edge(
        &self,
        graph: &ExplorerGraph,
        edge_id: mneme_core::RecordId,
    ) -> Result<EdgeInspector, super::UiError> {
        let workspace = self.read_only_workspace()?;
        inspect_edge_in(&workspace, &self.scope, graph, edge_id)
    }
}

impl crate::notes::Vault {
    /// Build one bounded graph/cluster view over this vault's scope.
    pub fn cluster_graph(&self, query: &ExplorerQuery) -> Result<ExplorerGraph, super::UiError> {
        self.view_reader().cluster_graph(query)
    }

    /// Inspect one node in the cluster graph.
    pub fn inspect_cluster_node(
        &self,
        graph: &ExplorerGraph,
        node_id: mneme_core::RecordId,
    ) -> Result<NodeInspector, super::UiError> {
        self.view_reader().inspect_cluster_node(graph, node_id)
    }

    /// Inspect one edge in the cluster graph.
    pub fn inspect_cluster_edge(
        &self,
        graph: &ExplorerGraph,
        edge_id: mneme_core::RecordId,
    ) -> Result<EdgeInspector, super::UiError> {
        self.view_reader().inspect_cluster_edge(graph, edge_id)
    }

    /// Commit an explicit Accept or Reject decision on a `proposed` relation edge.
    pub fn decide_cluster_edge(
        &self,
        request: &EdgeDecisionRequest,
    ) -> Result<EdgeDecisionOutcome, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        decide_edge_in(&mut workspace, self.scope(), self.actor(), request)
    }
}

/// Parsed filter tokens from `ExplorerQuery::filter_text`.
#[derive(Default)]
struct ParsedFilter {
    words: Vec<String>,
    entity_type: Option<String>,
    relation_type: Option<String>,
    cluster: Option<String>,
    status: Option<EdgeEpistemicStatus>,
}

impl ParsedFilter {
    fn parse(query: &ExplorerQuery) -> Self {
        let mut parsed = ParsedFilter {
            relation_type: query.relation_type.as_ref().map(|s| s.to_lowercase()),
            cluster: query.cluster_filter.as_ref().map(|s| s.to_lowercase()),
            ..ParsedFilter::default()
        };
        for raw in query.filter_text.split_whitespace() {
            let mut token = raw.to_lowercase();
            if token.starts_with("type:") {
                token.drain(.."type:".len());
                if !token.is_empty() {
                    parsed.entity_type = Some(token);
                }
            } else if token.starts_with("rel:") {
                token.drain(.."rel:".len());
                if !token.is_empty() {
                    parsed.relation_type = Some(token);
                }
            } else if token.starts_with("cluster:") {
                token.drain(.."cluster:".len());
                if !token.is_empty() {
                    parsed.cluster = Some(token);
                }
            } else if let Some(val) = token.strip_prefix("status:") {
                parsed.status = match val {
                    "proposed" => Some(EdgeEpistemicStatus::Proposed),
                    "accepted" => Some(EdgeEpistemicStatus::Accepted),
                    "rejected" => Some(EdgeEpistemicStatus::Rejected),
                    _ => parsed.status,
                };
            } else {
                parsed.words.push(token);
            }
        }
        // Parsing never duplicates or upper-cases a whitespace token.
        debug_assert!(parsed.words.len() <= query.filter_text.split_whitespace().count());
        debug_assert!(
            parsed
                .words
                .iter()
                .all(|word| !word.chars().any(char::is_uppercase))
        );
        parsed
    }

    fn matches_entity(&self, entity: &mneme_store::EntityMetadata) -> bool {
        if let Some(wanted_type) = &self.entity_type
            && !entity.entity_type.to_lowercase().contains(wanted_type)
        {
            return false;
        }
        if self.words.is_empty() {
            return true;
        }
        let haystack = format!(
            "{} {} {} {}",
            entity.label,
            entity.entity_type,
            entity.external_id.as_deref().unwrap_or(""),
            entity.record_id
        )
        .to_lowercase();
        self.words.iter().all(|word| haystack.contains(word))
    }

    fn matches_relation_type(&self, relation_type: &str) -> bool {
        match &self.relation_type {
            Some(wanted) => relation_type.to_lowercase() == *wanted,
            None => true,
        }
    }

    fn admits_status(&self, status: EdgeEpistemicStatus, epistemic: EpistemicFilter) -> bool {
        if let Some(wanted) = self.status
            && status != wanted
        {
            return false;
        }
        epistemic.admits(status)
    }
}

/// Candidate relation plus its decoded epistemic status and short summary.
struct CandidateEdge {
    meta: mneme_store::RelationMetadata,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    status: EdgeEpistemicStatus,
    summary: String,
}

fn clamp_bounds(query: &ExplorerQuery) -> Result<(u32, u32, u32), super::UiError> {
    if query.max_nodes == 0 {
        return Err(super::UiError::State(
            "graph node cap must be positive".to_owned(),
        ));
    }
    if query.max_edges == 0 {
        return Err(super::UiError::State(
            "graph edge cap must be positive".to_owned(),
        ));
    }
    Ok((
        query.max_nodes.min(CLUSTER_MAX_NODES),
        query.max_edges.min(CLUSTER_MAX_EDGES),
        query.depth.clamp(1, CLUSTER_MAX_DEPTH),
    ))
}

fn is_forgotten(
    suppressions: &[mneme_store::RetentionSuppression],
    record_id: mneme_core::RecordId,
) -> bool {
    suppressions.iter().any(|suppression| {
        suppression.mode == mneme_store::SuppressionMode::Forgotten
            && suppression.target == record_id
    })
}

/// Relation types that are always mined candidates unless an explicit status
/// says otherwise.
fn is_proposal_relation_type(relation_type: &str) -> bool {
    matches!(
        relation_type,
        "lexically_similar"
            | "analogical_bridge"
            | "retest_candidate"
            | "unblocked_retest_candidate"
    )
}

/// Determine epistemic status of a `Relation` from its envelope `properties`
/// and `relation-type`. Never silently promotes `proposed` relations.
pub(crate) fn classify_relation_status(
    relation_type: &str,
    payload: &mneme_core::Payload,
) -> EdgeEpistemicStatus {
    let status_val = payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|dict| {
            dict.get(&mneme_core::Value::symbol("status"))
                .or_else(|| dict.get(&mneme_core::Value::string("status")))
        })
        .and_then(|val| {
            val.as_symbol()
                .map(|sym| sym.as_str().to_owned())
                .or_else(|| val.as_string().map(str::to_owned))
        });

    let status = match status_val.as_deref() {
        Some("proposed") => EdgeEpistemicStatus::Proposed,
        Some("rejected") | Some("retracted") => EdgeEpistemicStatus::Rejected,
        Some("accepted") => EdgeEpistemicStatus::Accepted,
        Some(_) | None => {
            if is_proposal_relation_type(relation_type) {
                EdgeEpistemicStatus::Proposed
            } else {
                EdgeEpistemicStatus::Accepted
            }
        }
    };
    // Non-promotion: an explicitly `proposed` edge stays proposed, and an edge
    // with no recorded status is never rejected.
    if status_val.as_deref() == Some("proposed") {
        debug_assert_eq!(status, EdgeEpistemicStatus::Proposed);
    }
    if status_val.is_none() {
        debug_assert_ne!(status, EdgeEpistemicStatus::Rejected);
    }
    status
}

fn relation_edge_summary(payload: &mneme_core::Payload, status: EdgeEpistemicStatus) -> String {
    let props = payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary);
    if let Some(cosine) = props.and_then(|dict| dict_text(dict, "cosine")) {
        return format!("{} · cos {}", status.label(), cosine);
    }
    if let Some(blocker) = props.and_then(|dict| dict_text(dict, "blocker-id")) {
        return format!("{} · blocker {}", status.label(), blocker);
    }
    if let Some(rule_id) = props.and_then(|dict| dict_text(dict, "rule-id")) {
        return format!("{} · {}", status.label(), rule_id);
    }
    status.label().to_owned()
}

fn dict_text(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    key: &str,
) -> Option<String> {
    let val = dict
        .get(&mneme_core::Value::symbol(key))
        .or_else(|| dict.get(&mneme_core::Value::string(key)))?;
    if let Some(s) = val.as_string() {
        return Some(s.to_owned());
    }
    if let Some(sym) = val.as_symbol() {
        return Some(sym.as_str().to_owned());
    }
    if let Some(int) = val.as_integer() {
        return Some(int.to_string());
    }
    None
}

fn parse_record_id_value(value: &mneme_core::Value) -> Option<mneme_core::RecordId> {
    if let Some(id) = super::reference_target(value) {
        return Some(id);
    }
    value
        .as_string()
        .and_then(|hex| mneme_core::RecordId::from_hex(hex).ok())
}

fn dict_record_id(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    key: &str,
) -> Option<mneme_core::RecordId> {
    let val = dict
        .get(&mneme_core::Value::symbol(key))
        .or_else(|| dict.get(&mneme_core::Value::string(key)))?;
    parse_record_id_value(val)
}

fn dict_u64(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
    key: &str,
) -> Option<u64> {
    let val = dict
        .get(&mneme_core::Value::symbol(key))
        .or_else(|| dict.get(&mneme_core::Value::string(key)))?;
    if let Some(int) = val.as_integer() {
        return int.to_string().parse::<u64>().ok();
    }
    val.as_string().and_then(|s| s.parse::<u64>().ok())
}

/// Bounded entity lookup using SQLite projection (`entities` table).
fn find_matching_entities(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    suppressions: &[mneme_store::RetentionSuppression],
    filter: &ParsedFilter,
    cap: usize,
) -> Result<(Vec<mneme_store::EntityMetadata>, u32), super::UiError> {
    let mut matches = Vec::with_capacity(cap.min(256));
    let mut after = None;
    let mut seen = 0_u32;
    for _ in 0..MAX_ENTITY_SCAN_PAGES {
        let page = workspace.query_entities(&mneme_store::EntityQuery {
            scope: Some(scope.clone()),
            entity_type: None,
            external_id: None,
            after,
            limit: Some(OVERVIEW_RELATION_PAGE),
        })?;
        for entity in page.items {
            seen = seen.saturating_add(1);
            if is_forgotten(suppressions, entity.record_id) {
                continue;
            }
            if filter.matches_entity(&entity) {
                matches.push(entity);
                if matches.len() >= cap {
                    return Ok((matches, seen));
                }
            }
        }
        if !page.has_more {
            break;
        }
        after = page.next_after;
    }
    // The page walk never returns more matches than requested and never scans
    // more rows than the page budget allows.
    debug_assert!(matches.len() <= cap);
    debug_assert!(seen <= MAX_ENTITY_SCAN_PAGES.saturating_mul(OVERVIEW_RELATION_PAGE));
    Ok((matches, seen))
}

/// Load a single entity's `EntityMetadata` safely via `current_record`.
fn load_entity_metadata(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    suppressions: &[mneme_store::RetentionSuppression],
    record_id: mneme_core::RecordId,
) -> Result<Option<mneme_store::EntityMetadata>, super::UiError> {
    if is_forgotten(suppressions, record_id) {
        return Ok(None);
    }
    let Some(envelope) = (match workspace.current_record(record_id) {
        Ok(found) => found,
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    }) else {
        return Ok(None);
    };
    if envelope.scope != *scope || envelope.kind != mneme_core::RecordKind::Entity {
        return Ok(None);
    }
    let entity_type = envelope
        .payload
        .get("entity-type")
        .and_then(mneme_core::Value::as_symbol)
        .map(|sym| sym.as_str().to_owned())
        .unwrap_or_else(|| "entity".to_owned());
    let label = envelope
        .payload
        .get("label")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<unlabelled>")
        .to_owned();
    let external_id = envelope
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .and_then(|dict| dict_text(dict, "external-id"));
    let meta = mneme_store::EntityMetadata {
        record_id: envelope.record_id,
        revision_id: envelope.revision_id,
        scope: envelope.scope,
        entity_type,
        label,
        external_id,
    };
    // A loaded entity belongs to the requested scope and identifies itself.
    debug_assert_eq!(meta.record_id, record_id);
    debug_assert_eq!(meta.scope, *scope);
    Ok(Some(meta))
}

fn load_relation_candidate(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    suppressions: &[mneme_store::RetentionSuppression],
    meta: mneme_store::RelationMetadata,
) -> Result<Option<CandidateEdge>, super::UiError> {
    let (Some(from), Some(to)) = (meta.from_id, meta.to_id) else {
        return Ok(None);
    };
    if is_forgotten(suppressions, meta.record_id)
        || is_forgotten(suppressions, from)
        || is_forgotten(suppressions, to)
    {
        return Ok(None);
    }
    let Some(envelope) = (match workspace.current_record(meta.record_id) {
        Ok(found) => found,
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    }) else {
        return Ok(None);
    };
    if envelope.scope != *scope || envelope.kind != mneme_core::RecordKind::Relation {
        return Ok(None);
    }
    let status = classify_relation_status(&meta.relation_type, &envelope.payload);
    let summary = relation_edge_summary(&envelope.payload, status);
    let candidate = CandidateEdge {
        meta,
        from,
        to,
        status,
        summary,
    };
    // A candidate edge keeps the endpoint ids it was admitted with.
    debug_assert_eq!(candidate.meta.from_id, Some(candidate.from));
    debug_assert_eq!(candidate.meta.to_id, Some(candidate.to));
    Ok(Some(candidate))
}

fn query_incident_relations(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    node: mneme_core::RecordId,
    relation_type: Option<&str>,
    per_dir_cap: u32,
) -> Result<Vec<mneme_store::RelationMetadata>, super::UiError> {
    let mut rows = std::collections::BTreeMap::new();
    let out_page = workspace.query_relations(&mneme_store::RelationQuery {
        scope: Some(scope.clone()),
        relation_type: relation_type.map(str::to_owned),
        from_id: Some(node),
        to_id: None,
        after: None,
        limit: Some(per_dir_cap),
    })?;
    rows.extend(out_page.items.into_iter().map(|rel| (rel.record_id, rel)));
    let in_page = workspace.query_relations(&mneme_store::RelationQuery {
        scope: Some(scope.clone()),
        relation_type: relation_type.map(str::to_owned),
        from_id: None,
        to_id: Some(node),
        after: None,
        limit: Some(per_dir_cap),
    })?;
    rows.extend(in_page.items.into_iter().map(|rel| (rel.record_id, rel)));
    let incident: Vec<mneme_store::RelationMetadata> = rows.into_values().collect();
    // Both directions are capped, and the deduplicated union keeps canonical
    // record ordering.
    debug_assert!(
        u32::try_from(incident.len()).is_ok_and(|count| count <= per_dir_cap.saturating_mul(2))
    );
    debug_assert!(
        incident
            .windows(2)
            .all(|pair| pair[0].record_id < pair[1].record_id)
    );
    Ok(incident)
}

struct WalkSelection {
    nodes: std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    depths: std::collections::BTreeMap<mneme_core::RecordId, u32>,
    edges: Vec<CandidateEdge>,
    available_types: std::collections::BTreeSet<String>,
    center: Option<mneme_core::RecordId>,
    coverage: ExplorerCoverage,
}

/// Traversal caps after `clamp_bounds` validation.
#[derive(Clone, Copy)]
struct GraphBounds {
    max_nodes: u32,
    max_edges: u32,
    max_depth: u32,
}

/// Inputs shared by every bounded graph selection phase.
#[derive(Clone, Copy)]
struct SelectionRequest<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    suppressions: &'a [mneme_store::RetentionSuppression],
    query: &'a ExplorerQuery,
    filter: &'a ParsedFilter,
    bounds: GraphBounds,
}

fn build_graph(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &ExplorerQuery,
) -> Result<ExplorerGraph, super::UiError> {
    let (max_nodes, max_edges, max_depth) = clamp_bounds(query)?;
    let bounds = GraphBounds {
        max_nodes,
        max_edges,
        max_depth,
    };
    let metadata = super::ViewMetadata::capture(workspace, scope)?;
    let suppressions = workspace.active_suppressions()?;
    let filter = ParsedFilter::parse(query);
    let request = SelectionRequest {
        workspace,
        scope,
        suppressions: &suppressions,
        query,
        filter: &filter,
        bounds,
    };

    let mut selection = match query.mode {
        ExplorerMode::Neighborhood => select_neighborhood(&request)?,
        ExplorerMode::Clusters | ExplorerMode::Proposals => select_clusters_or_proposals(&request)?,
    };
    // Every selected node carries one depth, and every admitted edge already
    // references two selected nodes.
    debug_assert_eq!(selection.depths.len(), selection.nodes.len());
    debug_assert!(selection.edges.iter().all(|edge| {
        selection.nodes.contains_key(&edge.from) && selection.nodes.contains_key(&edge.to)
    }));

    // Assign clusters according to grouping, optionally filter to one cluster,
    // and finalize node indices, degrees, summaries, and deterministic layout.
    let cluster_map = assign_clusters(
        &selection.nodes,
        &selection.edges,
        query.grouping,
        query.epistemic,
        query.leiden_resolution,
    );
    if let Some(wanted_cluster) = &filter.cluster {
        selection.nodes.retain(|id, _| {
            cluster_map
                .get(id)
                .is_some_and(|name| name.to_lowercase().contains(wanted_cluster))
        });
        selection.edges.retain(|edge| {
            selection.nodes.contains_key(&edge.from) && selection.nodes.contains_key(&edge.to)
        });
    }

    finalize_graph(metadata, query, bounds, selection, &cluster_map)
}

/// Whether the current relation scan should stop the enclosing BFS loop.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WalkControl {
    Continue,
    Stop,
}

/// Bounded breadth-first neighborhood walk over canonical relation rows.
struct NeighborhoodWalk<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    suppressions: &'a [mneme_store::RetentionSuppression],
    query: &'a ExplorerQuery,
    filter: &'a ParsedFilter,
    max_nodes_usize: usize,
    max_edges_usize: usize,
    max_edges: u32,
    max_depth: u32,
    nodes: std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    depths: std::collections::BTreeMap<mneme_core::RecordId, u32>,
    edges_by_id: std::collections::BTreeMap<mneme_core::RecordId, CandidateEdge>,
    seen_relations: std::collections::BTreeSet<mneme_core::RecordId>,
    available_types: std::collections::BTreeSet<String>,
    queue: std::collections::VecDeque<(mneme_core::RecordId, u32)>,
    coverage: ExplorerCoverage,
}

impl NeighborhoodWalk<'_> {
    fn expand(&mut self) -> Result<(), super::UiError> {
        while let Some((node_id, depth)) = self.queue.pop_front() {
            if self.edges_by_id.len() >= self.max_edges_usize {
                self.coverage.edge_limit_reached = true;
                break;
            }
            let incident = query_incident_relations(
                self.workspace,
                self.scope,
                node_id,
                self.query.relation_type.as_deref(),
                self.max_edges.saturating_mul(2).min(OVERVIEW_RELATION_PAGE),
            )?;
            for rel_meta in incident {
                if self.admit_relation(node_id, depth, rel_meta)? == WalkControl::Stop {
                    break;
                }
            }
        }
        // The walk never exceeds the declared caps.
        debug_assert!(self.nodes.len() <= self.max_nodes_usize);
        debug_assert!(self.edges_by_id.len() <= self.max_edges_usize);
        Ok(())
    }

    fn admit_relation(
        &mut self,
        node_id: mneme_core::RecordId,
        depth: u32,
        rel_meta: mneme_store::RelationMetadata,
    ) -> Result<WalkControl, super::UiError> {
        self.available_types.insert(rel_meta.relation_type.clone());
        if !self.seen_relations.insert(rel_meta.record_id) {
            return Ok(WalkControl::Continue);
        }
        self.coverage.candidate_relations_seen =
            self.coverage.candidate_relations_seen.saturating_add(1);
        // Every newly scanned relation is counted exactly once.
        debug_assert!(
            usize::try_from(self.coverage.candidate_relations_seen)
                .is_ok_and(|count| count == self.seen_relations.len())
        );
        if !self.filter.matches_relation_type(&rel_meta.relation_type) {
            return Ok(WalkControl::Continue);
        }
        let (Some(from_id), Some(to_id)) = (rel_meta.from_id, rel_meta.to_id) else {
            self.coverage.omitted_non_entity_relations =
                self.coverage.omitted_non_entity_relations.saturating_add(1);
            return Ok(WalkControl::Continue);
        };
        if is_forgotten(self.suppressions, rel_meta.record_id)
            || is_forgotten(self.suppressions, from_id)
            || is_forgotten(self.suppressions, to_id)
        {
            return Ok(WalkControl::Continue);
        }
        let other = if from_id == node_id { to_id } else { from_id };
        if !self.nodes.contains_key(&other) {
            if depth >= self.max_depth {
                self.coverage.depth_limit_reached = true;
                return Ok(WalkControl::Continue);
            }
            if self.nodes.len() >= self.max_nodes_usize {
                self.coverage.node_limit_reached = true;
                return Ok(WalkControl::Continue);
            }
        }
        if self.edges_by_id.len() >= self.max_edges_usize {
            self.coverage.edge_limit_reached = true;
            return Ok(WalkControl::Stop);
        }
        debug_assert!(self.edges_by_id.len() < self.max_edges_usize);
        self.admit_candidate(other, depth, rel_meta)
    }

    fn admit_candidate(
        &mut self,
        other: mneme_core::RecordId,
        depth: u32,
        rel_meta: mneme_store::RelationMetadata,
    ) -> Result<WalkControl, super::UiError> {
        let Some(cand) =
            load_relation_candidate(self.workspace, self.scope, self.suppressions, rel_meta)?
        else {
            self.coverage.omitted_non_entity_relations =
                self.coverage.omitted_non_entity_relations.saturating_add(1);
            return Ok(WalkControl::Continue);
        };
        if cand.status == EdgeEpistemicStatus::Rejected
            && self.query.epistemic != EpistemicFilter::IncludeRejected
            && self.filter.status != Some(EdgeEpistemicStatus::Rejected)
        {
            debug_assert_eq!(cand.status, EdgeEpistemicStatus::Rejected);
            self.coverage.rejected_relations_hidden =
                self.coverage.rejected_relations_hidden.saturating_add(1);
        }
        if !self.filter.admits_status(cand.status, self.query.epistemic) {
            return Ok(WalkControl::Continue);
        }
        if let std::collections::btree_map::Entry::Vacant(entry) = self.nodes.entry(other) {
            let Some(other_meta) =
                load_entity_metadata(self.workspace, self.scope, self.suppressions, other)?
            else {
                self.coverage.omitted_non_entity_relations =
                    self.coverage.omitted_non_entity_relations.saturating_add(1);
                return Ok(WalkControl::Continue);
            };
            self.coverage.candidate_entities_seen =
                self.coverage.candidate_entities_seen.saturating_add(1);
            if !self.filter.matches_entity(&other_meta)
                && !self.filter.words.is_empty()
                && self.filter.entity_type.is_some()
            {
                return Ok(WalkControl::Continue);
            }
            debug_assert!(depth < self.max_depth);
            entry.insert(other_meta);
            self.depths.insert(other, depth.saturating_add(1));
            self.queue.push_back((other, depth.saturating_add(1)));
        }
        if self.nodes.contains_key(&cand.from) && self.nodes.contains_key(&cand.to) {
            self.edges_by_id.insert(cand.meta.record_id, cand);
        }
        debug_assert!(self.nodes.len() <= self.max_nodes_usize);
        Ok(WalkControl::Continue)
    }

    fn into_selection(self, center: mneme_core::RecordId) -> WalkSelection {
        // The walk always seeds the requested center node and its depth.
        debug_assert!(self.nodes.contains_key(&center));
        debug_assert!(self.depths.contains_key(&center));
        WalkSelection {
            nodes: self.nodes,
            depths: self.depths,
            edges: self.edges_by_id.into_values().collect(),
            available_types: self.available_types,
            center: Some(center),
            coverage: self.coverage,
        }
    }
}

fn resolve_neighborhood_seed(
    request: &SelectionRequest<'_>,
) -> Result<(Option<mneme_store::EntityMetadata>, u32), super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        ..
    } = *request;
    match query.center {
        Some(center_id) => {
            let seed = load_entity_metadata(workspace, scope, suppressions, center_id)?;
            if let Some(meta) = &seed {
                debug_assert_eq!(meta.record_id, center_id);
            }
            Ok((seed, 0_u32))
        }
        None => {
            let (found, seen) = find_matching_entities(workspace, scope, suppressions, filter, 1)?;
            debug_assert!(found.len() <= 1);
            Ok((found.into_iter().next(), seen))
        }
    }
}

fn empty_neighborhood(candidate_entities_seen: u32) -> WalkSelection {
    WalkSelection {
        nodes: std::collections::BTreeMap::new(),
        depths: std::collections::BTreeMap::new(),
        edges: Vec::new(),
        available_types: std::collections::BTreeSet::new(),
        center: None,
        coverage: ExplorerCoverage {
            node_limit_reached: false,
            edge_limit_reached: false,
            depth_limit_reached: false,
            candidate_entities_seen,
            candidate_relations_seen: 0,
            omitted_non_entity_relations: 0,
            rejected_relations_hidden: 0,
        },
    }
}

fn select_neighborhood(request: &SelectionRequest<'_>) -> Result<WalkSelection, super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        bounds,
    } = *request;
    let GraphBounds {
        max_nodes,
        max_edges,
        max_depth,
    } = bounds;
    let max_nodes_usize = usize::try_from(max_nodes)
        .map_err(|_| super::UiError::State("node cap exceeds addressable range".to_owned()))?;
    let max_edges_usize = usize::try_from(max_edges)
        .map_err(|_| super::UiError::State("edge cap exceeds addressable range".to_owned()))?;

    let (seed, candidate_entities_seen) = resolve_neighborhood_seed(request)?;

    let Some(seed_entity) = seed else {
        return Ok(empty_neighborhood(candidate_entities_seen));
    };

    let center_id = seed_entity.record_id;
    let mut walk = NeighborhoodWalk {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        max_nodes_usize,
        max_edges_usize,
        max_edges,
        max_depth,
        nodes: std::collections::BTreeMap::from([(center_id, seed_entity)]),
        depths: std::collections::BTreeMap::from([(center_id, 0_u32)]),
        edges_by_id: std::collections::BTreeMap::new(),
        seen_relations: std::collections::BTreeSet::new(),
        available_types: std::collections::BTreeSet::new(),
        queue: std::collections::VecDeque::from([(center_id, 0_u32)]),
        coverage: ExplorerCoverage {
            node_limit_reached: false,
            edge_limit_reached: false,
            depth_limit_reached: false,
            candidate_entities_seen: candidate_entities_seen.max(1),
            candidate_relations_seen: 0,
            omitted_non_entity_relations: 0,
            rejected_relations_hidden: 0,
        },
    };
    // The walk starts from exactly the seed node.
    debug_assert_eq!(walk.nodes.len(), 1);
    debug_assert_eq!(walk.queue.len(), 1);
    walk.expand()?;
    Ok(walk.into_selection(center_id))
}

/// Raw candidate relations and filter provenance gathered before ranking.
struct CandidatePool {
    available_types: std::collections::BTreeSet<String>,
    raw_relations: Vec<mneme_store::RelationMetadata>,
    matched_entity_ids: Option<std::collections::BTreeSet<mneme_core::RecordId>>,
    candidate_entities_seen: u32,
}

/// Relations admitted for inspection plus endpoint degree ranking.
struct RankedCandidates {
    valid_meta: Vec<mneme_store::RelationMetadata>,
    degree_map: std::collections::BTreeMap<mneme_core::RecordId, u32>,
    candidate_relations_seen: u32,
    omitted_non_entity_relations: u32,
    rejected_relations_hidden: u32,
}

/// Mutable graph selection accumulated while admitting candidate edges.
struct GraphSelection {
    max_nodes: u32,
    max_nodes_usize: usize,
    max_edges_usize: usize,
    available_types: std::collections::BTreeSet<String>,
    nodes: std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: Vec<CandidateEdge>,
    candidate_entities_seen: u32,
    candidate_relations_seen: u32,
    omitted_non_entity_relations: u32,
    rejected_relations_hidden: u32,
    node_limit_reached: bool,
    edge_limit_reached: bool,
}

/// Read-only inputs shared by every candidate relation admission.
struct CandidateAdmission<'a> {
    workspace: &'a mneme_store::Workspace,
    scope: &'a mneme_core::ScopeId,
    suppressions: &'a [mneme_store::RetentionSuppression],
    filter: &'a ParsedFilter,
    wanted_epistemic: EpistemicFilter,
}

fn collect_candidate_relations(
    request: &SelectionRequest<'_>,
    max_nodes_usize: usize,
    max_edges: u32,
) -> Result<CandidatePool, super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        ..
    } = *request;
    let mut raw_relations = Vec::new();
    let mut matched_entity_ids = None;
    let mut candidate_entities_seen = 0_u32;

    let has_entity_filter = !filter.words.is_empty() || filter.entity_type.is_some();

    if has_entity_filter {
        let (matched, seen) =
            find_matching_entities(workspace, scope, suppressions, filter, max_nodes_usize)?;
        candidate_entities_seen = seen;
        let id_set: std::collections::BTreeSet<mneme_core::RecordId> =
            matched.iter().map(|entity| entity.record_id).collect();
        let mut dedup = std::collections::BTreeMap::new();
        let per_dir_cap = max_edges.min(OVERVIEW_RELATION_PAGE);
        // Filtered overviews retain both directions for every matched entity.
        // The single-page limit applies only to the unfiltered query.
        let per_entity_cap = usize::try_from(per_dir_cap.saturating_mul(2)).map_err(|_| {
            super::UiError::State("incident relation limit exceeds platform range".to_owned())
        })?;
        let candidate_cap = id_set.len().saturating_mul(per_entity_cap);
        for entity_id in &id_set {
            for rel in query_incident_relations(
                workspace,
                scope,
                *entity_id,
                query.relation_type.as_deref(),
                per_dir_cap,
            )? {
                if dedup.len() >= candidate_cap {
                    return Err(super::UiError::State(
                        "incident relation scan exceeded its declared bound".to_owned(),
                    ));
                }
                dedup.insert(rel.record_id, rel);
            }
        }
        raw_relations.extend(dedup.into_values());
        matched_entity_ids = Some(id_set);
    } else {
        let page = workspace.query_relations(&mneme_store::RelationQuery {
            scope: Some(scope.clone()),
            relation_type: query.relation_type.clone(),
            from_id: None,
            to_id: None,
            after: None,
            limit: Some(OVERVIEW_RELATION_PAGE),
        })?;
        raw_relations.extend(page.items);
    }
    let available_types = raw_relations
        .iter()
        .map(|rel| rel.relation_type.clone())
        .collect();
    if let Some(matched) = &matched_entity_ids {
        debug_assert!(matched.len() <= max_nodes_usize);
    } else {
        debug_assert!(
            u32::try_from(raw_relations.len()).is_ok_and(|count| count <= OVERVIEW_RELATION_PAGE)
        );
    }
    Ok(CandidatePool {
        available_types,
        raw_relations,
        matched_entity_ids,
        candidate_entities_seen,
    })
}

fn rank_candidates(
    request: &SelectionRequest<'_>,
    raw_relations: Vec<mneme_store::RelationMetadata>,
) -> RankedCandidates {
    let SelectionRequest {
        suppressions,
        filter,
        ..
    } = *request;
    let mut omitted_non_entity_relations = 0_u32;
    let mut candidate_relations_seen = 0_u32;

    // First rank candidate endpoint entities by incident relation degree in SQLite metadata
    // so we stay bounded before loading individual relation blobs.
    let mut degree_map: std::collections::BTreeMap<mneme_core::RecordId, u32> =
        std::collections::BTreeMap::new();
    let raw_count = raw_relations.len();
    let mut valid_meta = Vec::with_capacity(raw_relations.len());
    for rel in raw_relations {
        candidate_relations_seen = candidate_relations_seen.saturating_add(1);
        if !filter.matches_relation_type(&rel.relation_type) {
            continue;
        }
        let (Some(from), Some(to)) = (rel.from_id, rel.to_id) else {
            omitted_non_entity_relations = omitted_non_entity_relations.saturating_add(1);
            continue;
        };
        if is_forgotten(suppressions, rel.record_id)
            || is_forgotten(suppressions, from)
            || is_forgotten(suppressions, to)
        {
            continue;
        }
        *degree_map.entry(from).or_insert(0) = degree_map
            .get(&from)
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        *degree_map.entry(to).or_insert(0) =
            degree_map.get(&to).copied().unwrap_or(0).saturating_add(1);
        valid_meta.push(rel);
    }
    // Ranking only ever filters candidates, and every admitted relation keeps
    // both endpoints.
    debug_assert!(valid_meta.len() <= raw_count);
    debug_assert!(
        valid_meta
            .iter()
            .all(|rel| rel.from_id.is_some() && rel.to_id.is_some())
    );
    RankedCandidates {
        valid_meta,
        degree_map,
        candidate_relations_seen,
        omitted_non_entity_relations,
        rejected_relations_hidden: 0,
    }
}

/// Combined endpoint degree used to rank one candidate relation.
fn candidate_degree(
    rel: &mneme_store::RelationMetadata,
    degree_map: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> u32 {
    degree_map
        .get(&rel.from_id.unwrap_or(rel.record_id))
        .copied()
        .unwrap_or(0)
        .saturating_add(
            degree_map
                .get(&rel.to_id.unwrap_or(rel.record_id))
                .copied()
                .unwrap_or(0),
        )
}

fn order_candidates(
    query: &ExplorerQuery,
    mut valid_meta: Vec<mneme_store::RelationMetadata>,
    degree_map: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> Vec<mneme_store::RelationMetadata> {
    let candidate_count = valid_meta.len();
    // Prioritize proposal-heavy relation types when in Proposals mode so
    // `lexically_similar` / `analogical_bridge` / `retest_candidate` surface first.
    if query.mode == ExplorerMode::Proposals {
        valid_meta.sort_by(|left, right| {
            proposal_priority(&right.relation_type)
                .cmp(&proposal_priority(&left.relation_type))
                .then_with(|| left.record_id.to_hex().cmp(&right.record_id.to_hex()))
        });
        debug_assert!(valid_meta.windows(2).all(|pair| {
            proposal_priority(&pair[0].relation_type) >= proposal_priority(&pair[1].relation_type)
        }));
    } else {
        valid_meta.sort_by(|left, right| {
            candidate_degree(right, degree_map)
                .cmp(&candidate_degree(left, degree_map))
                .then_with(|| left.record_id.to_hex().cmp(&right.record_id.to_hex()))
        });
        debug_assert!(valid_meta.windows(2).all(|pair| {
            candidate_degree(&pair[0], degree_map) >= candidate_degree(&pair[1], degree_map)
        }));
    }
    // Ordering only permutes candidates; it never drops one.
    debug_assert_eq!(valid_meta.len(), candidate_count);
    valid_meta
}

fn absorb_relations(
    request: &SelectionRequest<'_>,
    state: &mut GraphSelection,
    valid_meta: Vec<mneme_store::RelationMetadata>,
    wanted_epistemic: EpistemicFilter,
) -> Result<(), super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        filter,
        ..
    } = *request;
    let admission = CandidateAdmission {
        workspace,
        scope,
        suppressions,
        filter,
        wanted_epistemic,
    };
    let mut inspected = 0_usize;

    for rel in valid_meta {
        if state.edges.len() >= state.max_edges_usize {
            state.edge_limit_reached = true;
            break;
        }
        if inspected >= MAX_PROPOSAL_INSPECTIONS {
            state.edge_limit_reached = true;
            break;
        }
        inspected = inspected.saturating_add(1);
        absorb_candidate(state, &admission, rel)?;
    }
    // Admission stops at the inspection budget and the edge cap.
    debug_assert!(inspected <= MAX_PROPOSAL_INSPECTIONS);
    debug_assert!(state.edges.len() <= state.max_edges_usize);
    Ok(())
}

fn absorb_candidate(
    state: &mut GraphSelection,
    admission: &CandidateAdmission<'_>,
    rel: mneme_store::RelationMetadata,
) -> Result<(), super::UiError> {
    let Some(cand) = load_relation_candidate(
        admission.workspace,
        admission.scope,
        admission.suppressions,
        rel,
    )?
    else {
        state.omitted_non_entity_relations = state.omitted_non_entity_relations.saturating_add(1);
        return Ok(());
    };
    if cand.status == EdgeEpistemicStatus::Rejected
        && admission.wanted_epistemic != EpistemicFilter::IncludeRejected
        && admission.filter.status != Some(EdgeEpistemicStatus::Rejected)
    {
        state.rejected_relations_hidden = state.rejected_relations_hidden.saturating_add(1);
    }
    if !admission
        .filter
        .admits_status(cand.status, admission.wanted_epistemic)
    {
        return Ok(());
    }

    let need_from = usize::from(!state.nodes.contains_key(&cand.from));
    let need_to = usize::from(cand.to != cand.from && !state.nodes.contains_key(&cand.to));
    if state
        .nodes
        .len()
        .saturating_add(need_from)
        .saturating_add(need_to)
        > state.max_nodes_usize
    {
        state.node_limit_reached = true;
        if !(state.nodes.contains_key(&cand.from) && state.nodes.contains_key(&cand.to)) {
            return Ok(());
        }
    }

    if !absorb_endpoint(state, admission, cand.from)?
        || !absorb_endpoint(state, admission, cand.to)?
    {
        return Ok(());
    }
    // An admitted edge has both endpoints in the node map and respects the cap.
    debug_assert!(state.nodes.contains_key(&cand.from));
    debug_assert!(state.nodes.contains_key(&cand.to));
    debug_assert!(state.nodes.len() <= state.max_nodes_usize);
    state.edges.push(cand);
    Ok(())
}

fn absorb_endpoint(
    state: &mut GraphSelection,
    admission: &CandidateAdmission<'_>,
    entity_id: mneme_core::RecordId,
) -> Result<bool, super::UiError> {
    if let std::collections::btree_map::Entry::Vacant(entry) = state.nodes.entry(entity_id) {
        let Some(meta) = load_entity_metadata(
            admission.workspace,
            admission.scope,
            admission.suppressions,
            entity_id,
        )?
        else {
            state.omitted_non_entity_relations =
                state.omitted_non_entity_relations.saturating_add(1);
            return Ok(false);
        };
        entry.insert(meta);
    }
    Ok(true)
}

fn fill_isolated_entities(
    request: &SelectionRequest<'_>,
    state: &mut GraphSelection,
    matched_entity_ids: Option<std::collections::BTreeSet<mneme_core::RecordId>>,
) -> Result<(), super::UiError> {
    let SelectionRequest {
        workspace,
        scope,
        suppressions,
        query,
        filter,
        ..
    } = *request;

    // If a search filter matched isolated entities with no admitted edges,
    // still surface those entities up to `max_nodes` so search stays useful.
    if let Some(matched) = matched_entity_ids {
        debug_assert!(matched.len() <= state.max_nodes_usize);
        for entity_id in matched {
            if state.nodes.len() >= state.max_nodes_usize {
                state.node_limit_reached = true;
                break;
            }
            if !state.nodes.contains_key(&entity_id)
                && let Some(meta) = load_entity_metadata(workspace, scope, suppressions, entity_id)?
            {
                state.nodes.insert(entity_id, meta);
            }
        }
    } else if state.nodes.is_empty() && query.mode == ExplorerMode::Clusters {
        // Vault has entities but no edges yet: show bounded first page of entities.
        let (found, seen) = find_matching_entities(
            workspace,
            scope,
            suppressions,
            filter,
            state.max_nodes_usize,
        )?;
        state.candidate_entities_seen = seen;
        if seen > state.max_nodes {
            state.node_limit_reached = true;
        }
        debug_assert!(found.len() <= state.max_nodes_usize);
        for meta in found {
            state.nodes.insert(meta.record_id, meta);
        }
    }
    debug_assert!(state.nodes.len() <= state.max_nodes_usize);
    Ok(())
}

impl GraphSelection {
    fn into_selection(mut self, center: Option<mneme_core::RecordId>) -> WalkSelection {
        let depths: std::collections::BTreeMap<mneme_core::RecordId, u32> =
            self.nodes.keys().map(|id| (*id, 0_u32)).collect();
        // Every selected node carries one depth, and an unbounded selection
        // respects the node cap.
        debug_assert_eq!(depths.len(), self.nodes.len());
        if !self.node_limit_reached {
            debug_assert!(self.nodes.len() <= self.max_nodes_usize);
        }
        if self.candidate_entities_seen == 0 {
            self.candidate_entities_seen = self
                .nodes
                .keys()
                .fold(0_u32, |count, _| count.saturating_add(1));
        }
        WalkSelection {
            nodes: self.nodes,
            depths,
            edges: self.edges,
            available_types: self.available_types,
            center,
            coverage: ExplorerCoverage {
                node_limit_reached: self.node_limit_reached,
                edge_limit_reached: self.edge_limit_reached,
                depth_limit_reached: false,
                candidate_entities_seen: self.candidate_entities_seen,
                candidate_relations_seen: self.candidate_relations_seen,
                omitted_non_entity_relations: self.omitted_non_entity_relations,
                rejected_relations_hidden: self.rejected_relations_hidden,
            },
        }
    }
}

fn select_clusters_or_proposals(
    request: &SelectionRequest<'_>,
) -> Result<WalkSelection, super::UiError> {
    let SelectionRequest { query, bounds, .. } = *request;
    let GraphBounds {
        max_nodes,
        max_edges,
        ..
    } = bounds;
    let max_nodes_usize = usize::try_from(max_nodes)
        .map_err(|_| super::UiError::State("node cap exceeds addressable range".to_owned()))?;
    let max_edges_usize = usize::try_from(max_edges)
        .map_err(|_| super::UiError::State("edge cap exceeds addressable range".to_owned()))?;

    let pool = collect_candidate_relations(request, max_nodes_usize, max_edges)?;
    let ranked = rank_candidates(request, pool.raw_relations);
    let valid_meta = order_candidates(query, ranked.valid_meta, &ranked.degree_map);
    let wanted_epistemic = if query.mode == ExplorerMode::Proposals {
        EpistemicFilter::ProposedOnly
    } else {
        query.epistemic
    };

    let mut state = GraphSelection {
        max_nodes,
        max_nodes_usize,
        max_edges_usize,
        available_types: pool.available_types,
        nodes: std::collections::BTreeMap::new(),
        edges: Vec::with_capacity(max_edges_usize),
        candidate_entities_seen: pool.candidate_entities_seen,
        candidate_relations_seen: ranked.candidate_relations_seen,
        omitted_non_entity_relations: ranked.omitted_non_entity_relations,
        rejected_relations_hidden: ranked.rejected_relations_hidden,
        node_limit_reached: false,
        edge_limit_reached: false,
    };
    absorb_relations(request, &mut state, valid_meta, wanted_epistemic)?;
    fill_isolated_entities(request, &mut state, pool.matched_entity_ids)?;
    // The returned selection always respects the clamped caps.
    debug_assert!(state.edges.len() <= state.max_edges_usize);
    debug_assert!(state.nodes.len() <= state.max_nodes_usize);
    Ok(state.into_selection(query.center))
}

fn proposal_priority(relation_type: &str) -> u8 {
    match relation_type {
        "analogical_bridge" | "retest_candidate" | "unblocked_retest_candidate" => 3,
        "lexically_similar" => 2,
        _ => 1,
    }
}

/// Maximum characters taken from an anchor entity label for a cluster name.
const ANCHOR_LABEL_CHARS: usize = 18;
const DENSITY_NUMERATOR_FACTOR: f64 = 2.0;

/// Cluster assignment across grouping modes with deterministic cluster names.
fn assign_clusters(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
    grouping: ExplorerGrouping,
    epistemic: EpistemicFilter,
    leiden_resolution: super::leiden::CpmResolution,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    match grouping {
        ExplorerGrouping::EntityType => assign_by_entity_type(nodes),
        ExplorerGrouping::RelationKind => assign_by_relation_kind(nodes, edges),
        ExplorerGrouping::Community => {
            assign_by_community(nodes, edges, epistemic, leiden_resolution)
        }
        ExplorerGrouping::Component => assign_by_component(nodes, edges),
    }
}

fn assign_by_entity_type(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    nodes
        .iter()
        .map(|(id, meta)| (*id, meta.entity_type.clone()))
        .collect()
}

fn assign_by_relation_kind(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    let mut counts: std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeMap<&str, u32>,
    > = std::collections::BTreeMap::new();
    for edge in edges {
        counts
            .entry(edge.from)
            .or_default()
            .entry(edge.meta.relation_type.as_str())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        counts
            .entry(edge.to)
            .or_default()
            .entry(edge.meta.relation_type.as_str())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
    }
    let assignments: std::collections::BTreeMap<mneme_core::RecordId, String> = nodes
        .keys()
        .map(|id| {
            let dominant = counts
                .get(id)
                .and_then(|map| {
                    map.iter()
                        .max_by(|(k1, v1), (k2, v2)| v1.cmp(v2).then_with(|| k2.cmp(k1)))
                        .map(|(kind, _)| (*kind).to_owned())
                })
                .unwrap_or_else(|| "isolated".to_owned());
            (*id, dominant)
        })
        .collect();
    // Every node is assigned once and every label is an observed relation kind
    // or the explicit isolated bucket.
    debug_assert_eq!(assignments.len(), nodes.len());
    debug_assert!(assignments.values().all(|label| {
        label == "isolated"
            || edges
                .iter()
                .any(|edge| edge.meta.relation_type.as_str() == label.as_str())
    }));
    assignments
}

fn assign_by_community(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
    epistemic: EpistemicFilter,
    leiden_resolution: super::leiden::CpmResolution,
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    let ids: Vec<mneme_core::RecordId> = nodes.keys().copied().collect();
    let mut weighted_degree: std::collections::BTreeMap<mneme_core::RecordId, u32> =
        std::collections::BTreeMap::new();
    let leiden_edges: Vec<super::leiden::WeightedEdge> = edges
        .iter()
        .filter_map(|edge| {
            let weight = super::leiden::epistemic_edge_weight(edge.status, epistemic);
            if weight <= 0.0 {
                return None;
            }
            weighted_degree
                .entry(edge.from)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
            weighted_degree
                .entry(edge.to)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
            Some(super::leiden::WeightedEdge {
                from: edge.from,
                to: edge.to,
                weight,
            })
        })
        .collect();
    let result = super::leiden::detect_communities(&ids, &leiden_edges, leiden_resolution);
    // Communities are non-empty and partition the requested node set.
    debug_assert!(result.communities.iter().all(|members| !members.is_empty()));
    debug_assert_eq!(
        result.communities.iter().map(Vec::len).sum::<usize>(),
        ids.len()
    );
    let assignments: std::collections::BTreeMap<mneme_core::RecordId, String> = result
        .communities
        .into_iter()
        .enumerate()
        .flat_map(|(cluster_idx, members)| {
            let anchor_id = members
                .iter()
                .copied()
                .max_by(|a, b| {
                    let deg_a = weighted_degree.get(a).copied().unwrap_or(0);
                    let deg_b = weighted_degree.get(b).copied().unwrap_or(0);
                    deg_a.cmp(&deg_b).then_with(|| b.cmp(a))
                })
                .unwrap_or(members[0]);
            let anchor_label = nodes
                .get(&anchor_id)
                .map_or("cluster", |m| m.label.as_str());
            let short_anchor: String = anchor_label.chars().take(ANCHOR_LABEL_CHARS).collect();
            let name = format!("C{}: {}", cluster_idx.saturating_add(1), short_anchor);
            members
                .into_iter()
                .map(move |member| (member, name.clone()))
        })
        .collect();
    assignments
}

fn assign_by_component(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    edges: &[CandidateEdge],
) -> std::collections::BTreeMap<mneme_core::RecordId, String> {
    let ids: Vec<mneme_core::RecordId> = nodes.keys().copied().collect();
    let index_of: std::collections::BTreeMap<mneme_core::RecordId, usize> =
        ids.iter().enumerate().map(|(idx, id)| (*id, idx)).collect();
    let mut parent: Vec<usize> = (0..ids.len()).collect();
    let mut degrees: Vec<u32> = vec![0; ids.len()];

    for edge in edges {
        if let (Some(&a), Some(&b)) = (index_of.get(&edge.from), index_of.get(&edge.to)) {
            degrees[a] = degrees[a].saturating_add(1);
            degrees[b] = degrees[b].saturating_add(1);
            union(&mut parent, (a, b));
        }
    }

    let mut groups: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for idx in 0..ids.len() {
        let root = find(&mut parent, idx);
        groups.entry(root).or_default().push(idx);
    }

    let mut ordered_groups: Vec<Vec<usize>> = groups.into_values().collect();
    ordered_groups.sort_by(|a, b| {
        b.len()
            .cmp(&a.len())
            .then_with(|| ids[a[0]].to_hex().cmp(&ids[b[0]].to_hex()))
    });
    // Union-find groups are non-empty and cover every node exactly once.
    debug_assert_eq!(
        ordered_groups.iter().map(Vec::len).sum::<usize>(),
        ids.len()
    );
    debug_assert!(ordered_groups.iter().all(|members| !members.is_empty()));

    let ids_ref = &ids;
    let assignments: std::collections::BTreeMap<mneme_core::RecordId, String> = ordered_groups
        .into_iter()
        .enumerate()
        .flat_map(|(cluster_idx, members)| {
            let anchor_idx = members
                .iter()
                .copied()
                .max_by(|&a, &b| {
                    degrees[a]
                        .cmp(&degrees[b])
                        .then_with(|| ids[b].to_hex().cmp(&ids[a].to_hex()))
                })
                .unwrap_or(members[0]);
            let anchor_label = nodes
                .get(&ids[anchor_idx])
                .map_or("cluster", |m| m.label.as_str());
            let short_anchor: String = anchor_label.chars().take(ANCHOR_LABEL_CHARS).collect();
            let name = format!("C{}: {}", cluster_idx.saturating_add(1), short_anchor);
            members
                .into_iter()
                .map(move |member| (ids_ref[member], name.clone()))
        })
        .collect();
    assignments
}

fn find(parent: &mut [usize], mut x: usize) -> usize {
    while parent[x] != x {
        let p = parent[x];
        parent[x] = parent[p];
        x = p;
    }
    x
}

fn union(parent: &mut [usize], pair: (usize, usize)) {
    let (a, b) = pair;
    let ra = find(parent, a);
    let rb = find(parent, b);
    if ra != rb {
        if ra < rb {
            parent[rb] = ra;
        } else {
            parent[ra] = rb;
        }
    }
}

fn edge_degrees(
    edges: &[CandidateEdge],
) -> (
    std::collections::BTreeMap<mneme_core::RecordId, u32>,
    std::collections::BTreeMap<mneme_core::RecordId, u32>,
) {
    let mut degree = std::collections::BTreeMap::<_, u32>::new();
    let mut proposed_degree = std::collections::BTreeMap::<_, u32>::new();
    for edge in edges {
        degree
            .entry(edge.from)
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        degree
            .entry(edge.to)
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
        if edge.status == EdgeEpistemicStatus::Proposed {
            proposed_degree
                .entry(edge.from)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
            proposed_degree
                .entry(edge.to)
                .and_modify(|count| *count = count.saturating_add(1))
                .or_insert(1);
        }
    }
    // An undirected degree tally counts every edge once at each endpoint.
    debug_assert!(
        usize::try_from(
            degree
                .values()
                .fold(0_u32, |acc, count| acc.saturating_add(*count))
        )
        .is_ok_and(|total| total == edges.len().saturating_mul(2))
    );
    debug_assert!(
        usize::try_from(
            proposed_degree
                .values()
                .fold(0_u32, |acc, count| acc.saturating_add(*count))
        )
        .is_ok_and(|total| {
            total
                == edges
                    .iter()
                    .filter(|edge| edge.status == EdgeEpistemicStatus::Proposed)
                    .count()
                    .saturating_mul(2)
        })
    );
    (degree, proposed_degree)
}

fn order_node_ids(
    nodes: &std::collections::BTreeMap<mneme_core::RecordId, mneme_store::EntityMetadata>,
    center: Option<mneme_core::RecordId>,
    degree: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> Vec<mneme_core::RecordId> {
    // Order nodes deterministically: center first (if any), then highest degree, then RecordId hex.
    let mut ordered_ids: Vec<mneme_core::RecordId> = nodes.keys().copied().collect();
    ordered_ids.sort_by(|a, b| {
        let is_a_center = center == Some(*a);
        let is_b_center = center == Some(*b);
        is_b_center
            .cmp(&is_a_center)
            .then_with(|| {
                degree
                    .get(b)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&degree.get(a).copied().unwrap_or(0))
            })
            .then_with(|| a.to_hex().cmp(&b.to_hex()))
    });
    ordered_ids
}

fn node_index(
    ordered_ids: &[mneme_core::RecordId],
) -> Result<std::collections::BTreeMap<mneme_core::RecordId, u32>, super::UiError> {
    ordered_ids
        .iter()
        .enumerate()
        .map(|(idx, id)| Ok((*id, u32::try_from(idx)?)))
        .collect::<Result<std::collections::BTreeMap<_, _>, std::num::TryFromIntError>>()
        .map_err(|_| super::UiError::State("node index overflow".to_owned()))
}

fn materialize_edges(
    candidates: Vec<CandidateEdge>,
    index_of: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> Vec<ExplorerEdge> {
    let candidate_count = candidates.len();
    let mut edges = Vec::with_capacity(candidates.len());
    for cand in candidates {
        let (Some(&from_index), Some(&to_index)) =
            (index_of.get(&cand.from), index_of.get(&cand.to))
        else {
            continue;
        };
        edges.push(ExplorerEdge {
            projection: super::ProjectionId(format!("edge.{}", cand.meta.record_id)),
            canonical: cand.meta.record_id,
            revision: cand.meta.revision_id,
            from: cand.from,
            to: cand.to,
            from_index,
            to_index,
            relation_type: cand.meta.relation_type,
            status: cand.status,
            summary: cand.summary,
        });
    }
    edges.sort_by_key(|edge| edge.canonical.to_hex());
    // Materialization only drops edges with unmapped endpoints and keeps
    // canonical record ordering.
    debug_assert!(edges.len() <= candidate_count);
    debug_assert!(
        edges
            .windows(2)
            .all(|pair| pair[0].canonical.to_hex() <= pair[1].canonical.to_hex())
    );
    edges
}

fn finalize_graph(
    metadata: super::ViewMetadata,
    query: &ExplorerQuery,
    bounds: GraphBounds,
    selection: WalkSelection,
    cluster_map: &std::collections::BTreeMap<mneme_core::RecordId, String>,
) -> Result<ExplorerGraph, super::UiError> {
    let GraphBounds {
        max_nodes,
        max_edges,
        max_depth,
    } = bounds;
    let (degree, proposed_degree) = edge_degrees(&selection.edges);
    let ordered_ids = order_node_ids(&selection.nodes, selection.center, &degree);
    let index_of = node_index(&ordered_ids)?;
    let edges = materialize_edges(selection.edges, &index_of);

    let node_clusters: Vec<String> = ordered_ids
        .iter()
        .map(|id| {
            cluster_map
                .get(id)
                .cloned()
                .unwrap_or_else(|| "unclustered".to_owned())
        })
        .collect();

    let positions = layout_graph(ordered_ids.len(), &node_clusters, &edges);

    let mut nodes = Vec::with_capacity(ordered_ids.len());
    for ((id, cluster), (x, y)) in ordered_ids.iter().zip(node_clusters.iter()).zip(positions) {
        let meta = &selection.nodes[id];
        nodes.push(ExplorerNode {
            projection: super::ProjectionId(format!("node.{id}")),
            canonical: *id,
            revision: meta.revision_id,
            entity_type: meta.entity_type.clone(),
            label: meta.label.clone(),
            external_id: meta.external_id.clone(),
            cluster: cluster.clone(),
            depth: selection.depths.get(id).copied().unwrap_or(0),
            degree: degree.get(id).copied().unwrap_or(0),
            proposed_degree: proposed_degree.get(id).copied().unwrap_or(0),
            x,
            y,
        });
    }

    // Every ordered node is emitted once and every edge index resolves inside
    // the node list.
    debug_assert_eq!(nodes.len(), ordered_ids.len());
    debug_assert!(edges.iter().all(|edge| {
        usize::try_from(edge.from_index).is_ok_and(|idx| idx < nodes.len())
            && usize::try_from(edge.to_index).is_ok_and(|idx| idx < nodes.len())
    }));
    let clusters = summarize_clusters(&nodes, &edges, query.epistemic);

    Ok(ExplorerGraph {
        metadata,
        mode: query.mode,
        center: selection.center,
        nodes,
        edges,
        clusters,
        available_relation_types: selection.available_types.into_iter().collect(),
        max_nodes,
        max_edges,
        max_depth,
        coverage: selection.coverage,
    })
}

/// Per-cluster edge tallies gathered from one laid-out graph.
struct EdgeCounts<'a> {
    node_counts: std::collections::BTreeMap<&'a str, u32>,
    proposed_counts: std::collections::BTreeMap<&'a str, u32>,
    accepted_counts: std::collections::BTreeMap<&'a str, u32>,
    proposed_bridges: std::collections::BTreeMap<&'a str, u32>,
    internal_pairs: std::collections::BTreeMap<&'a str, std::collections::BTreeSet<(u32, u32)>>,
}

fn count_edges<'a>(
    nodes: &'a [ExplorerNode],
    edges: &[ExplorerEdge],
    epistemic: EpistemicFilter,
) -> EdgeCounts<'a> {
    let node_counts = count_nodes(nodes);
    let mut tally = EdgeTally::new();
    for edge in edges {
        tally.record(nodes, edge, epistemic);
    }
    EdgeCounts {
        node_counts,
        proposed_counts: tally.proposed_counts,
        accepted_counts: tally.accepted_counts,
        proposed_bridges: tally.proposed_bridges,
        internal_pairs: tally.internal_pairs,
    }
}

fn count_nodes(nodes: &[ExplorerNode]) -> std::collections::BTreeMap<&str, u32> {
    let mut node_counts: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    for node in nodes {
        node_counts
            .entry(node.cluster.as_str())
            .and_modify(|count| *count = count.saturating_add(1))
            .or_insert(1);
    }
    node_counts
}

/// Mutable per-cluster edge tallies accumulated from one laid-out graph.
struct EdgeTally<'a> {
    proposed_counts: std::collections::BTreeMap<&'a str, u32>,
    accepted_counts: std::collections::BTreeMap<&'a str, u32>,
    proposed_bridges: std::collections::BTreeMap<&'a str, u32>,
    internal_pairs: std::collections::BTreeMap<&'a str, std::collections::BTreeSet<(u32, u32)>>,
}

impl<'a> EdgeTally<'a> {
    fn new() -> Self {
        Self {
            proposed_counts: std::collections::BTreeMap::new(),
            accepted_counts: std::collections::BTreeMap::new(),
            proposed_bridges: std::collections::BTreeMap::new(),
            internal_pairs: std::collections::BTreeMap::new(),
        }
    }

    fn record(
        &mut self,
        nodes: &'a [ExplorerNode],
        edge: &ExplorerEdge,
        epistemic: EpistemicFilter,
    ) {
        let (Ok(from_idx), Ok(to_idx)) = (
            usize::try_from(edge.from_index),
            usize::try_from(edge.to_index),
        ) else {
            return;
        };
        let (Some(from_node), Some(to_node)) = (nodes.get(from_idx), nodes.get(to_idx)) else {
            return;
        };
        let from_cluster = from_node.cluster.as_str();
        let to_cluster = to_node.cluster.as_str();
        match edge.status {
            EdgeEpistemicStatus::Proposed => {
                self.proposed_counts
                    .entry(from_cluster)
                    .and_modify(|count| *count = count.saturating_add(1))
                    .or_insert(1);
                if from_cluster != to_cluster {
                    self.proposed_bridges
                        .entry(from_cluster)
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                    self.proposed_bridges
                        .entry(to_cluster)
                        .and_modify(|count| *count = count.saturating_add(1))
                        .or_insert(1);
                }
            }
            EdgeEpistemicStatus::Accepted => {
                self.accepted_counts
                    .entry(from_cluster)
                    .and_modify(|count| *count = count.saturating_add(1))
                    .or_insert(1);
            }
            EdgeEpistemicStatus::Rejected => {}
        }
        // A recorded edge lands in exactly the bucket for its epistemic status.
        if edge.status == EdgeEpistemicStatus::Proposed {
            debug_assert!(self.proposed_counts.contains_key(from_cluster));
        } else if edge.status == EdgeEpistemicStatus::Accepted {
            debug_assert!(self.accepted_counts.contains_key(from_cluster));
        }
        if from_cluster == to_cluster
            && edge.from_index != edge.to_index
            && super::leiden::epistemic_edge_weight(edge.status, epistemic) > 0.0
        {
            let pair = if edge.from_index < edge.to_index {
                (edge.from_index, edge.to_index)
            } else {
                (edge.to_index, edge.from_index)
            };
            // Internal pairs are stored in canonical endpoint order.
            debug_assert!(pair.0 < pair.1);
            self.internal_pairs
                .entry(from_cluster)
                .or_default()
                .insert(pair);
        }
    }
}

fn summarize_clusters(
    nodes: &[ExplorerNode],
    edges: &[ExplorerEdge],
    epistemic: EpistemicFilter,
) -> Vec<GroupSummary> {
    let EdgeCounts {
        node_counts,
        proposed_counts,
        accepted_counts,
        proposed_bridges,
        internal_pairs,
    } = count_edges(nodes, edges, epistemic);
    let mut summaries: Vec<GroupSummary> = node_counts
        .into_iter()
        .map(|(name, node_count)| {
            let internal_density = if node_count < 2 {
                0.0
            } else {
                let n = f64::from(node_count);
                let possible = n * (n - 1.0);
                let internal_edges = internal_pairs
                    .get(name)
                    .map_or(0_usize, std::collections::BTreeSet::len);
                (DENSITY_NUMERATOR_FACTOR * (internal_edges as f64) / possible).min(1.0)
            };
            GroupSummary {
                name: name.to_owned(),
                node_count,
                proposed_edges: proposed_counts.get(name).copied().unwrap_or(0),
                accepted_edges: accepted_counts.get(name).copied().unwrap_or(0),
                proposed_bridge_edges: proposed_bridges.get(name).copied().unwrap_or(0),
                internal_density,
            }
        })
        .collect();
    summaries.sort_by(|a, b| {
        b.node_count
            .cmp(&a.node_count)
            .then_with(|| a.name.cmp(&b.name))
    });
    // Density is a bounded ratio and the summaries partition every node.
    debug_assert!(
        summaries
            .iter()
            .all(|summary| (0.0..=1.0).contains(&summary.internal_density))
    );
    debug_assert!(u32::try_from(nodes.len()).is_ok_and(|total| {
        summaries
            .iter()
            .map(|summary| summary.node_count)
            .fold(0_u32, |acc, count| acc.saturating_add(count))
            == total
    }));
    summaries
}

/// Canonical cluster sectors and their ring anchors for the force layout.
struct SectorLayout<'a> {
    clusters: &'a [String],
    index: std::collections::BTreeMap<&'a str, usize>,
    anchors: Vec<(f32, f32)>,
}

impl<'a> SectorLayout<'a> {
    fn new(clusters: &'a [String]) -> Self {
        let mut cluster_names: Vec<&str> = clusters.iter().map(String::as_str).collect();
        cluster_names.sort_unstable();
        cluster_names.dedup();
        let cluster_count = cluster_names.len().max(1);
        let index: std::collections::BTreeMap<&str, usize> = cluster_names
            .iter()
            .enumerate()
            .map(|(idx, name)| (*name, idx))
            .collect();

        let mut anchors = Vec::with_capacity(cluster_count);
        for idx in 0..cluster_count {
            if cluster_count == 1 {
                anchors.push((0.0_f32, 0.0_f32));
            } else {
                let angle = std::f32::consts::TAU * (idx as f32) / (cluster_count as f32);
                let ring_radius = 1.15_f32;
                anchors.push((ring_radius * angle.cos(), ring_radius * angle.sin()));
            }
        }
        // Every sector gets one anchor and every cluster resolves to a sector.
        debug_assert_eq!(anchors.len(), cluster_count);
        debug_assert!(
            clusters
                .iter()
                .all(|name| index.contains_key(name.as_str()))
        );
        Self {
            clusters,
            index,
            anchors,
        }
    }

    fn anchor(&self, idx: usize) -> (f32, f32) {
        let c_idx = self
            .clusters
            .get(idx)
            .and_then(|cluster| self.index.get(cluster.as_str()).copied())
            .unwrap_or(0);
        self.anchors[c_idx]
    }
}

fn seeded_points(count: usize, layout: &SectorLayout<'_>) -> Vec<(f32, f32)> {
    let count_f = count as f32;
    (0..count)
        .map(|pos| {
            let step = pos as f32;
            let radius = 0.55 * ((step + 0.5) / count_f).sqrt();
            let angle = step * GOLDEN_ANGLE_RAD;
            let anchor = layout.anchor(pos);
            (
                anchor.0 + radius * angle.cos(),
                anchor.1 + radius * angle.sin(),
            )
        })
        .collect()
}

fn accumulate_repulsion(points: &[(f32, f32)], pushes: &mut [(f32, f32)], spacing: f32) {
    for first in 0..points.len() {
        for second in (first.saturating_add(1))..points.len() {
            let a = points[first];
            let b = points[second];
            let dx = a.0 - b.0;
            let dy = a.1 - b.1;
            let dist = (dx * dx + dy * dy).sqrt().max(0.02);
            let force = (spacing * spacing) / dist;
            let fx = dx / dist * force;
            let fy = dy / dist * force;
            pushes[first].0 += fx;
            pushes[first].1 += fy;
            pushes[second].0 -= fx;
            pushes[second].1 -= fy;
        }
    }
}

fn accumulate_edge_attraction(
    points: &[(f32, f32)],
    edges: &[ExplorerEdge],
    spacing: f32,
    pushes: &mut [(f32, f32)],
) {
    for edge in edges {
        let (Ok(from), Ok(to)) = (
            usize::try_from(edge.from_index),
            usize::try_from(edge.to_index),
        ) else {
            continue;
        };
        if from >= points.len() || to >= points.len() || from == to {
            continue;
        }
        let a = points[from];
        let b = points[to];
        let dx = a.0 - b.0;
        let dy = a.1 - b.1;
        let dist = (dx * dx + dy * dy).sqrt().max(0.02);
        let weight = edge.status.layout_weight();
        let force = weight * (dist * dist) / spacing;
        let fx = dx / dist * force;
        let fy = dy / dist * force;
        pushes[from].0 -= fx;
        pushes[from].1 -= fy;
        pushes[to].0 += fx;
        pushes[to].1 += fy;
    }
}

fn apply_gravity(
    points: &mut [(f32, f32)],
    pushes: &[(f32, f32)],
    layout: &SectorLayout<'_>,
    heat: f32,
) {
    for idx in 0..points.len() {
        let point = points[idx];
        let push = pushes[idx];
        let anchor = layout.anchor(idx);
        let px = push.0 - point.0 * CENTER_GRAVITY + (anchor.0 - point.0) * CLUSTER_COHESION;
        let py = push.1 - point.1 * CENTER_GRAVITY + (anchor.1 - point.1) * CLUSTER_COHESION;
        let len = (px * px + py * py).sqrt();
        if len > f32::EPSILON {
            let moved = len.min(heat);
            points[idx] = (point.0 + px / len * moved, point.1 + py / len * moved);
        }
    }
}

/// Deterministic seeded force + cluster layout returning normalized `(x, y)` in `[0, 1]^2`.
fn layout_graph(count: usize, clusters: &[String], edges: &[ExplorerEdge]) -> Vec<(f32, f32)> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![(0.5, 0.5)];
    }

    let layout = SectorLayout::new(clusters);
    let count_f = count as f32;
    let mut points = seeded_points(count, &layout);
    let spacing = (2.0 / count_f.sqrt()).max(0.25);
    for step in 0..LAYOUT_STEPS {
        let heat = 0.12 * (1.0 - step as f32 / LAYOUT_STEPS as f32);
        let mut pushes = vec![(0.0_f32, 0.0_f32); count];
        accumulate_repulsion(&points, &mut pushes, spacing);
        accumulate_edge_attraction(&points, edges, spacing, &mut pushes);
        apply_gravity(&mut points, &pushes, &layout, heat);
    }

    let normalized = normalize_unit_square(points);
    // The layout emits exactly one normalized point per node.
    debug_assert_eq!(normalized.len(), count);
    debug_assert!(
        normalized
            .iter()
            .all(|(x, y)| (0.0_f32..=1.0_f32).contains(x) && (0.0_f32..=1.0_f32).contains(y))
    );
    normalized
}

fn normalize_unit_square(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let count = points.len();
    let (min_x, max_x, min_y, max_y) = points.iter().fold(
        (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
        |(min_x, max_x, min_y, max_y), (x, y)| {
            (min_x.min(*x), max_x.max(*x), min_y.min(*y), max_y.max(*y))
        },
    );
    let span = (max_x - min_x).max(max_y - min_y);
    if span.is_nan() || span <= f32::EPSILON {
        return points.iter().map(|_| (0.5, 0.5)).collect();
    }
    let pad_x = (span - (max_x - min_x)) / 2.0;
    let pad_y = (span - (max_y - min_y)) / 2.0;
    let margin = 0.06_f32;
    let scale = 1.0 - 2.0 * margin;
    let normalized: Vec<(f32, f32)> = points
        .into_iter()
        .map(|(x, y)| {
            (
                margin + ((x - min_x + pad_x) / span) * scale,
                margin + ((y - min_y + pad_y) / span) * scale,
            )
        })
        .collect();
    // Normalization preserves the point count and keeps every coordinate in
    // the unit square.
    debug_assert_eq!(normalized.len(), count);
    debug_assert!(
        normalized
            .iter()
            .all(|(x, y)| (0.0_f32..=1.0_f32).contains(x) && (0.0_f32..=1.0_f32).contains(y))
    );
    normalized
}

fn referenced_document_id(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    record_id: mneme_core::RecordId,
) -> Option<mneme_core::RecordId> {
    let Ok(Some(rel_env)) = workspace.current_record(record_id) else {
        return None;
    };
    if rel_env.scope != *scope {
        return None;
    }
    let dict = rel_env
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)?;
    dict_record_id(dict, "source-document")
}

fn inspect_node_in(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    graph: &ExplorerGraph,
    node_id: mneme_core::RecordId,
) -> Result<NodeInspector, super::UiError> {
    let metadata = super::ViewMetadata::capture(workspace, scope)?;
    let node = graph
        .nodes
        .iter()
        .find(|n| n.canonical == node_id)
        .cloned()
        .ok_or(mneme_doc::DocumentError::Missing(node_id))?;
    debug_assert_eq!(node.canonical, node_id);

    let envelope = workspace
        .current_record(node_id)?
        .ok_or(mneme_doc::DocumentError::Missing(node_id))?;
    if envelope.scope != *scope {
        return Err(super::UiError::Denied);
    }
    let properties = super::entity_property_controls(&envelope);

    let incident_edges: Vec<ExplorerEdge> = graph
        .edges
        .iter()
        .filter(|edge| edge.from == node_id || edge.to == node_id)
        .cloned()
        .collect();
    debug_assert!(
        incident_edges
            .iter()
            .all(|edge| edge.from == node_id || edge.to == node_id)
    );

    // Resolve bound / referenced documents from incident relations without scanning
    // all blobs in the workspace.
    let mut doc_ids = std::collections::BTreeSet::new();
    for edge in &incident_edges {
        if let Some(doc_id) = referenced_document_id(workspace, scope, edge.canonical) {
            doc_ids.insert(doc_id);
        }
    }

    let mut documents = Vec::with_capacity(doc_ids.len());
    for doc_id in doc_ids {
        if let Some(link) = load_document_link(workspace, scope, doc_id)? {
            documents.push(link);
        }
    }

    Ok(NodeInspector {
        metadata,
        node,
        properties,
        documents,
        incident_edges,
    })
}

fn load_document_link(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    doc_id: mneme_core::RecordId,
) -> Result<Option<DocumentLink>, super::UiError> {
    let Some(doc_env) = (match workspace.current_record(doc_id) {
        Ok(found) => found,
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => return Ok(None),
        Err(error) => return Err(error.into()),
    }) else {
        return Ok(None);
    };
    if doc_env.scope != *scope || doc_env.kind != mneme_core::RecordKind::Document {
        return Ok(None);
    }
    let title = doc_env
        .payload
        .get("title")
        .and_then(mneme_core::Value::as_string)
        .unwrap_or("<untitled document>")
        .to_owned();
    let path = doc_env
        .payload
        .get("path")
        .and_then(mneme_core::Value::as_string)
        .map(str::to_owned);
    let source_revision_id = doc_env
        .payload
        .get("source-revision")
        .and_then(super::reference_target);
    let link = DocumentLink {
        record_id: doc_env.record_id,
        title,
        path,
        source_revision_id,
    };
    // A document link identifies the record it was loaded from and always has
    // a display title.
    debug_assert_eq!(link.record_id, doc_id);
    debug_assert!(!link.title.is_empty());
    Ok(Some(link))
}

fn inspect_edge_in(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    graph: &ExplorerGraph,
    edge_id: mneme_core::RecordId,
) -> Result<EdgeInspector, super::UiError> {
    let metadata = super::ViewMetadata::capture(workspace, scope)?;
    let edge = graph
        .edges
        .iter()
        .find(|e| e.canonical == edge_id)
        .cloned()
        .ok_or(mneme_doc::DocumentError::Missing(edge_id))?;

    let envelope = workspace
        .current_record(edge_id)?
        .ok_or(mneme_doc::DocumentError::Missing(edge_id))?;
    if envelope.scope != *scope || envelope.kind != mneme_core::RecordKind::Relation {
        return Err(super::UiError::Denied);
    }

    let props_dict = envelope
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary);
    let properties = super::entity_property_controls(&envelope);
    let (from_label, to_label) = edge_labels(graph, &edge);
    let provenance = read_edge_provenance(workspace, scope, props_dict)?;
    // The inspected edge keeps its canonical identity and any recorded span
    // stays ordered.
    debug_assert_eq!(edge.canonical, edge_id);
    if let Some((start, end)) = provenance.span {
        debug_assert!(start <= end);
    }

    Ok(EdgeInspector {
        metadata,
        edge,
        from_label,
        to_label,
        recorded: envelope.recorded,
        scope: envelope.scope,
        source_revision: provenance.source_revision,
        source_document: provenance.source_document,
        span: provenance.span,
        quote: provenance.quote,
        cosine: provenance.cosine,
        shared_terms: provenance.shared_terms,
        datalog_supports: provenance.datalog_supports,
        blocker_id: provenance.blocker_id,
        decision_rationale: provenance.decision_rationale,
        decided_by: provenance.decided_by,
        properties,
        availability_note: provenance.availability_note,
    })
}

fn edge_labels(graph: &ExplorerGraph, edge: &ExplorerEdge) -> (String, String) {
    let from_label = graph
        .nodes
        .iter()
        .find(|n| n.canonical == edge.from)
        .map_or_else(|| edge.from.to_string(), |n| n.label.clone());
    let to_label = graph
        .nodes
        .iter()
        .find(|n| n.canonical == edge.to)
        .map_or_else(|| edge.to.to_string(), |n| n.label.clone());
    (from_label, to_label)
}

/// Decoded provenance fields shown for one relation edge.
struct EdgeProvenance {
    source_revision: Option<mneme_core::RecordId>,
    source_document: Option<DocumentLink>,
    span: Option<(u64, u64)>,
    quote: Option<String>,
    cosine: Option<String>,
    shared_terms: Vec<String>,
    datalog_supports: Vec<String>,
    blocker_id: Option<String>,
    decision_rationale: Option<String>,
    decided_by: Option<String>,
    availability_note: String,
}

fn read_edge_provenance(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    props_dict: Option<&std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>>,
) -> Result<EdgeProvenance, super::UiError> {
    let source_doc_id = props_dict.and_then(|d| dict_record_id(d, "source-document"));
    let source_document = match source_doc_id {
        Some(doc_id) => load_document_link(workspace, scope, doc_id)?,
        None => None,
    };

    let source_revision = props_dict
        .and_then(|d| dict_record_id(d, "source-revision"))
        .or_else(|| {
            source_document
                .as_ref()
                .and_then(|doc| doc.source_revision_id)
        });

    let span = props_dict.and_then(|d| {
        let start = dict_u64(d, "span-start")?;
        let end = dict_u64(d, "span-end")?;
        (start <= end).then_some((start, end))
    });

    let direct_quote =
        props_dict.and_then(|d| dict_text(d, "quote").or_else(|| dict_text(d, "excerpt")));
    let (quote, availability_note) = match (direct_quote, source_revision, span) {
        (Some(quote), _, _) => (Some(quote), "recorded verbatim excerpt".to_owned()),
        (None, Some(src_rev), Some((start, end))) => {
            read_retained_span_excerpt(workspace, scope, src_rev, start..end)?
        }
        (None, Some(_), None) => (
            None,
            "source revision recorded; no byte span on relation".to_owned(),
        ),
        (None, None, _) => (
            None,
            "no source revision or span recorded on this relation".to_owned(),
        ),
    };
    // Any decoded span is ordered, and every provenance answer states its
    // availability.
    if let Some((start, end)) = span {
        debug_assert!(start <= end);
    }
    debug_assert!(!availability_note.is_empty());

    let cosine = props_dict.and_then(|d| dict_text(d, "cosine"));
    let shared_terms = props_dict.map(extract_shared_terms).unwrap_or_default();
    let datalog_supports = props_dict.map(extract_datalog_supports).unwrap_or_default();
    let blocker_id = props_dict.and_then(|d| dict_text(d, "blocker-id"));
    let decision_rationale = props_dict.and_then(|d| dict_text(d, "decision-rationale"));
    let decided_by = props_dict.and_then(|d| dict_text(d, "decided-by"));

    Ok(EdgeProvenance {
        source_revision,
        source_document,
        span,
        quote,
        cosine,
        shared_terms,
        datalog_supports,
        blocker_id,
        decision_rationale,
        decided_by,
        availability_note,
    })
}

fn extract_shared_terms(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> Vec<String> {
    let Some(val) = dict
        .get(&mneme_core::Value::symbol("shared-terms"))
        .or_else(|| dict.get(&mneme_core::Value::string("shared-terms")))
    else {
        return Vec::new();
    };
    if let Some(seq) = val.as_sequence() {
        let terms: Vec<String> = seq
            .iter()
            .filter_map(|item| item.as_string().map(str::to_owned))
            .collect();
        debug_assert!(terms.len() <= seq.len());
        return terms;
    }
    if let Some(text) = val.as_string() {
        let terms: Vec<String> = text
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        debug_assert!(terms.iter().all(|term| !term.is_empty()));
        return terms;
    }
    Vec::new()
}

fn extract_datalog_supports(
    dict: &std::collections::BTreeMap<mneme_core::Value, mneme_core::Value>,
) -> Vec<String> {
    let mut supports = Vec::new();
    if let Some(rule_id) = dict_text(dict, "rule-id").or_else(|| dict_text(dict, "rule")) {
        supports.push(format!("rule: {rule_id}"));
        debug_assert!(
            supports
                .first()
                .is_some_and(|line| line.starts_with("rule: "))
        );
    }
    if let Some(val) = dict
        .get(&mneme_core::Value::symbol("supports"))
        .or_else(|| dict.get(&mneme_core::Value::string("supports")))
    {
        if let Some(seq) = val.as_sequence() {
            supports.extend(seq.iter().map(|item| {
                item.as_string()
                    .map(str::to_owned)
                    .unwrap_or_else(|| mneme_core::text::render(item))
            }));
        } else if let Some(s) = val.as_string() {
            supports.extend(
                s.split(';')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_owned),
            );
            debug_assert!(supports.iter().all(|line| !line.trim().is_empty()));
        } else {
            supports.push(mneme_core::text::render(val));
        }
    }
    supports
}

fn read_retained_span_excerpt(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    source_rev_id: mneme_core::RecordId,
    span: std::ops::Range<u64>,
) -> Result<(Option<String>, String), super::UiError> {
    let start = span.start;
    let end = span.end;
    let source_env = match workspace.current_record(source_rev_id) {
        Ok(Some(env)) => env,
        Ok(None) => return Ok((None, "source revision record is missing".to_owned())),
        Err(mneme_store::Failure::RetentionSuppressed { .. }) => {
            return Ok((
                None,
                "source revision was forgotten by retention".to_owned(),
            ));
        }
        Err(error) => return Err(error.into()),
    };
    if source_env.scope != *scope || source_env.kind != mneme_core::RecordKind::SourceRevision {
        return Err(super::UiError::Denied);
    }
    let source = mneme_memory::SourceView::parse(source_env)?;
    let (digest, byte_length) = match &source.content {
        mneme_core::SourceContent::Retained(retained)
            if source.availability == mneme_memory::SourceAvailability::Retained =>
        {
            (retained.digest(), retained.byte_length())
        }
        mneme_core::SourceContent::Retained(_) | mneme_core::SourceContent::Unavailable { .. } => {
            return Ok((
                None,
                format!("source availability: {:?}", source.availability),
            ));
        }
    };
    let clamped_end = end.min(byte_length);
    if start >= clamped_end || start >= byte_length {
        return Ok((None, "recorded byte span is out of bounds".to_owned()));
    }
    let slice_end = clamped_end.min(start.saturating_add(MAX_QUOTE_BYTES as u64));
    // The clamped span stays non-empty and never exceeds the retained bytes.
    debug_assert!(start < clamped_end);
    debug_assert!(slice_end <= clamped_end);
    let slice = workspace.verify_span_range(digest, start..slice_end)?;
    let text = String::from_utf8_lossy(&slice).into_owned();
    let note = if slice_end < clamped_end {
        "verbatim excerpt from retained source (truncated to 1024 bytes)".to_owned()
    } else {
        "verbatim excerpt from retained source".to_owned()
    };
    Ok((Some(text), note))
}

/// Validated decision intent shared by relation and proposal draft construction.
#[derive(Clone, Copy)]
struct DecisionStamp<'a> {
    actor: &'a str,
    action_name: &'a str,
    status_symbol: &'a str,
}

fn validate_edge_decision(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    request: &EdgeDecisionRequest,
) -> Result<(mneme_core::RecordEnvelope, String), super::UiError> {
    let current_meta = super::ViewMetadata::capture(workspace, scope)?;
    if current_meta.revision != request.base.revision
        || current_meta.generation != request.base.generation
    {
        return Err(super::UiError::Conflict(
            "graph revision or erasure generation changed; refresh before deciding".to_owned(),
        ));
    }

    let current = workspace
        .current_record(request.edge)?
        .ok_or(mneme_doc::DocumentError::Missing(request.edge))?;
    if current.scope != *scope || current.kind != mneme_core::RecordKind::Relation {
        return Err(super::UiError::Denied);
    }
    if current.revision_id != request.expected_revision {
        return Err(super::UiError::Conflict(
            "relation revision changed; inspect the latest edge before deciding".to_owned(),
        ));
    }
    let relation_type = current
        .payload
        .get("relation-type")
        .and_then(mneme_core::Value::as_symbol)
        .map(|sym| sym.as_str().to_owned())
        .unwrap_or_default();
    if classify_relation_status(&relation_type, &current.payload) != EdgeEpistemicStatus::Proposed {
        return Err(super::UiError::Conflict(
            "relation edge is no longer proposed".to_owned(),
        ));
    }
    // The validated decision targets the expected revision of a proposed edge.
    debug_assert_eq!(current.revision_id, request.expected_revision);
    debug_assert_eq!(
        classify_relation_status(&relation_type, &current.payload),
        EdgeEpistemicStatus::Proposed
    );
    Ok((current, relation_type))
}

fn decision_stamp<'a>(request: &EdgeDecisionRequest, actor: &'a str) -> DecisionStamp<'a> {
    let (action_name, status_symbol) = request.decision.stamp();
    DecisionStamp {
        actor,
        action_name,
        status_symbol,
    }
}

fn decision_payload(
    current: &mneme_core::RecordEnvelope,
    request: &EdgeDecisionRequest,
    stamp: &DecisionStamp<'_>,
) -> mneme_core::Payload {
    let mut props = current
        .payload
        .get("properties")
        .and_then(mneme_core::Value::as_dictionary)
        .cloned()
        .unwrap_or_default();
    props.remove(&mneme_core::Value::string("status"));
    props.insert(
        mneme_core::Value::symbol("status"),
        mneme_core::Value::symbol(stamp.status_symbol),
    );
    props.insert(
        mneme_core::Value::symbol("decided-by"),
        mneme_core::Value::string(stamp.actor.to_owned()),
    );
    if !request.rationale.trim().is_empty() {
        props.insert(
            mneme_core::Value::symbol("decision-rationale"),
            mneme_core::Value::string(request.rationale.trim().to_owned()),
        );
    }
    if request.decision == EdgeDecisionKind::Reject
        && let Some(blocker) = request
            .blocker_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        props.insert(
            mneme_core::Value::symbol("blocker-id"),
            mneme_core::Value::string(blocker.to_owned()),
        );
    }

    let mut next_payload = current.payload.clone();
    next_payload.insert(
        mneme_core::Symbol::from("properties"),
        mneme_core::Value::dictionary(props),
    );
    debug_assert_ne!(stamp.status_symbol, "proposed");
    // The next payload records the decision status on its properties.
    debug_assert!(
        next_payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .is_some_and(|inserted| {
                inserted
                    .get(&mneme_core::Value::symbol("status"))
                    .and_then(mneme_core::Value::as_symbol)
                    .is_some_and(|status| status.as_str() == stamp.status_symbol)
            })
    );
    next_payload
}

fn decision_draft(
    current: &mneme_core::RecordEnvelope,
    scope: &mneme_core::ScopeId,
    request: &EdgeDecisionRequest,
    stamp: &DecisionStamp<'_>,
    payload: mneme_core::Payload,
) -> Result<mneme_store::RecordDraft, super::UiError> {
    let seed = format!(
        "edge-decision:{}:{}:{}:{}",
        stamp.action_name, request.edge, request.base.revision, stamp.actor
    );
    let next_revision = super::derived_revision_id(&seed)?;
    let draft = mneme_store::RecordDraft {
        schema_version: current.schema_version,
        kind: mneme_core::RecordKind::Relation,
        record_id: current.record_id,
        revision_id: next_revision,
        predecessor: Some(current.revision_id),
        scope: scope.clone(),
        payload,
    };
    Ok(draft)
}

fn companion_proposal_drafts(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    request: &EdgeDecisionRequest,
    stamp: &DecisionStamp<'_>,
) -> Result<Vec<mneme_store::RecordDraft>, super::UiError> {
    let companion_proposals = collect_companion_proposals(workspace, scope, request.edge)?;
    let proposal_count = companion_proposals.len();
    let mut drafts = Vec::with_capacity(proposal_count);
    let decided_by_value = mneme_core::Value::string(stamp.actor.to_owned());
    let rationale_value = (!request.rationale.trim().is_empty())
        .then(|| mneme_core::Value::string(request.rationale.trim().to_owned()));
    let blocker_value = request
        .blocker_id
        .as_deref()
        .map(str::trim)
        .filter(|blocker| !blocker.is_empty())
        .map(|blocker| mneme_core::Value::string(blocker.to_owned()));
    for proposal in companion_proposals {
        let mut proposal_payload = proposal.payload.clone();
        proposal_payload.insert(
            mneme_core::Symbol::from("status"),
            mneme_core::Value::symbol(stamp.status_symbol),
        );
        proposal_payload.insert(
            mneme_core::Symbol::from("decided-by"),
            decided_by_value.clone(),
        );
        if let Some(rationale) = rationale_value.as_ref() {
            proposal_payload.insert(
                mneme_core::Symbol::from("decision-rationale"),
                rationale.clone(),
            );
        }
        if request.decision == EdgeDecisionKind::Reject
            && let Some(blocker) = blocker_value.as_ref()
        {
            proposal_payload.insert(mneme_core::Symbol::from("blocker-id"), blocker.clone());
        }
        let proposal_seed = format!(
            "proposal-decision:{}:{}:{}:{}",
            stamp.action_name, proposal.record_id, request.base.revision, stamp.actor
        );
        let proposal_next_rev = super::derived_revision_id(&proposal_seed)?;
        drafts.push(mneme_store::RecordDraft {
            schema_version: proposal.schema_version,
            kind: mneme_core::RecordKind::Proposal,
            record_id: proposal.record_id,
            revision_id: proposal_next_rev,
            predecessor: Some(proposal.revision_id),
            scope: scope.clone(),
            payload: proposal_payload,
        });
    }
    // Every companion proposal contributes exactly one successor draft.
    debug_assert_eq!(drafts.len(), proposal_count);
    debug_assert!(
        drafts
            .iter()
            .all(|draft| draft.kind == mneme_core::RecordKind::Proposal)
    );
    Ok(drafts)
}

fn decision_status_message(request: &EdgeDecisionRequest, relation_type: &str) -> String {
    match request.decision {
        EdgeDecisionKind::Accept => format!("Accepted relation {relation_type} ({})", request.edge),
        EdgeDecisionKind::Reject => match request
            .blocker_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(blocker) => {
                format!(
                    "Rejected relation {relation_type} ({}) with blocker {blocker}",
                    request.edge
                )
            }
            None => format!("Rejected relation {relation_type} ({})", request.edge),
        },
    }
}

fn decide_edge_in(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    actor: &str,
    request: &EdgeDecisionRequest,
) -> Result<EdgeDecisionOutcome, super::UiError> {
    let (current, relation_type) = validate_edge_decision(workspace, scope, request)?;
    let stamp = decision_stamp(request, actor);
    let payload = decision_payload(&current, request, &stamp);
    let mut drafts = vec![decision_draft(&current, scope, request, &stamp, payload)?];
    drafts.extend(companion_proposal_drafts(
        workspace, scope, request, &stamp,
    )?);
    // The batch starts with the relation revision being decided and contains
    // only relation/proposal successors.
    debug_assert!(
        drafts
            .first()
            .is_some_and(|draft| draft.record_id == request.edge)
    );
    debug_assert!(drafts.iter().all(|draft| {
        draft.kind == mneme_core::RecordKind::Relation
            || draft.kind == mneme_core::RecordKind::Proposal
    }));

    let outcome = workspace.commit(mneme_store::CommitCommand {
        base: request.base.revision,
        actor: actor.to_owned(),
        scope: scope.clone(),
        idempotency_key: format!(
            "ui-edge-{}-{}-{}",
            stamp.action_name, request.edge, request.base.revision
        ),
        records: drafts,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })?;

    Ok(EdgeDecisionOutcome {
        revision: outcome.revision,
        generation: outcome.eligibility_generation,
        status_message: decision_status_message(request, &relation_type),
    })
}

fn is_proposed_proposal(record: &mneme_core::RecordEnvelope, scope: &mneme_core::ScopeId) -> bool {
    if record.scope != *scope || record.kind != mneme_core::RecordKind::Proposal {
        return false;
    }
    let status = record
        .payload
        .get("status")
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str);
    status == Some("proposed")
}

fn proposal_targets_relation(
    record: &mneme_core::RecordEnvelope,
    relation_id: mneme_core::RecordId,
) -> bool {
    let Some(candidate) = record.payload.get("candidate") else {
        return false;
    };
    match mneme_core::Reference::from_value(candidate, &mneme_core::Path::root()) {
        Ok(mneme_core::Reference::Local { target, .. }) => target == relation_id,
        Ok(_) | Err(_) => mneme_core::RecordId::from_value(candidate, &mneme_core::Path::root())
            .ok()
            .is_some_and(|target| target == relation_id),
    }
}

fn collect_companion_proposals(
    workspace: &mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    relation_id: mneme_core::RecordId,
) -> Result<Vec<mneme_core::RecordEnvelope>, super::UiError> {
    let snapshot = workspace.snapshot()?;
    Ok(snapshot
        .records
        .into_iter()
        .filter(|record| {
            is_proposed_proposal(record, scope) && proposal_targets_relation(record, relation_id)
        })
        .collect())
}
