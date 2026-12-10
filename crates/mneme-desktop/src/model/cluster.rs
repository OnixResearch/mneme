//! Interactive graph and cluster explorer model backed by the SQLite metadata
//! projection (`entities`, `relations`, `documents`) and targeted single-record
//! lookups.
//!
//! Every view is bounded and read-only over one committed revision and erasure
//! generation. Viewing a `proposed` edge never promotes it; acceptance or
//! rejection commits a new relation revision only on explicit user action.

mod coverage;
pub mod review;
mod select;
pub mod surface;
use select::*;
mod layout;
use layout::*;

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

/// How nodes are grouped and colored into clusters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
// Every graph grouping computes an explicit group key.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
// Each rendered filter decides which status it includes.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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

/// Declares each epistemic status together with its label and layout weight, so
/// a new status cannot be added without the presentation metadata it needs.
macro_rules! define_epistemic_status {
    (
        $(
            $(#[$variant_doc:meta])*
            $variant:ident => ($label:literal, $layout_weight:expr)
        ),+ $(,)?
    ) => {
        /// Epistemic status of one canonical relation edge.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        // Each epistemic variant has an explicit presentation and retention treatment.
        #[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
        pub enum EdgeEpistemicStatus {
            $(
                $(#[$variant_doc])*
                $variant,
            )+
        }

        #[derive(Clone, Copy)]
        struct EdgePresentation {
            label: &'static str,
            layout_weight: f32,
        }

        const EDGE_STATUS_COUNT: usize = [$(stringify!($variant)),+].len();
        const EDGE_PRESENTATIONS: [EdgePresentation; EDGE_STATUS_COUNT] = [
            $(
                EdgePresentation {
                    label: $label,
                    layout_weight: $layout_weight,
                },
            )+
        ];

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
                EDGE_PRESENTATIONS[self as usize]
            }
        }
    };
}

define_epistemic_status! {
    /// Accepted or deterministic relation (rendered as a solid line).
    Accepted => ("accepted", ACCEPTED_EDGE_WEIGHT),
    /// Proposed / mined / derived candidate relation (rendered as a dashed line).
    Proposed => ("proposed", PROPOSED_EDGE_WEIGHT),
    /// Explicitly rejected relation (hidden by default; rendered dotted when shown).
    Rejected => ("rejected", REJECTED_EDGE_WEIGHT),
}

impl super::views::runtime::ViewReader {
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
    pub fn cluster_graph(
        &self,
        query: &surface::ExplorerQuery,
    ) -> Result<surface::ExplorerGraph, super::UiError> {
        let mut workspace = self.read_only_workspace()?;
        build_graph(&mut workspace, &self.scope, query)
    }

    /// Inspect one node's properties, bound documents, and incident edges.
    pub fn inspect_cluster_node(
        &self,
        graph: &surface::ExplorerGraph,
        node_id: mneme_core::RecordId,
    ) -> Result<review::NodeInspector, super::UiError> {
        let workspace = self.read_only_workspace()?;
        inspect_node_in(&workspace, &self.scope, graph, node_id)
    }

    /// Inspect one edge's provenance (`source-revision`, verbatim quote,
    /// cosine/shared terms, Datalog `supports`) without promoting proposals.
    pub fn inspect_cluster_edge(
        &self,
        graph: &surface::ExplorerGraph,
        edge_id: mneme_core::RecordId,
    ) -> Result<review::EdgeInspector, super::UiError> {
        let workspace = self.read_only_workspace()?;
        inspect_edge_in(&workspace, &self.scope, graph, edge_id)
    }
}

impl crate::notes::Vault {
    /// Build one bounded graph/cluster view over this vault's scope.
    pub fn cluster_graph(
        &self,
        query: &surface::ExplorerQuery,
    ) -> Result<surface::ExplorerGraph, super::UiError> {
        self.view_reader().cluster_graph(query)
    }

    /// Inspect one node in the cluster graph.
    pub fn inspect_cluster_node(
        &self,
        graph: &surface::ExplorerGraph,
        node_id: mneme_core::RecordId,
    ) -> Result<review::NodeInspector, super::UiError> {
        self.view_reader().inspect_cluster_node(graph, node_id)
    }

    /// Inspect one edge in the cluster graph.
    pub fn inspect_cluster_edge(
        &self,
        graph: &surface::ExplorerGraph,
        edge_id: mneme_core::RecordId,
    ) -> Result<review::EdgeInspector, super::UiError> {
        self.view_reader().inspect_cluster_edge(graph, edge_id)
    }

    /// Commit an explicit Accept or Reject decision on a `proposed` relation edge.
    pub fn decide_cluster_edge(
        &self,
        request: &review::EdgeDecisionRequest,
    ) -> Result<review::EdgeDecisionOutcome, super::UiError> {
        let mut workspace = self.open_workspace_handle()?;
        decide_edge_in(&mut workspace, self.scope(), self.actor(), request)
    }
}

/// Parsed filter tokens from `surface::ExplorerQuery::filter_text`.
#[derive(Default)]
struct ParsedFilter {
    words: Vec<String>,
    entity_type: Option<String>,
    relation_type: Option<String>,
    cluster: Option<String>,
    status: Option<EdgeEpistemicStatus>,
}

impl ParsedFilter {
    fn parse(query: &surface::ExplorerQuery) -> Self {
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

fn clamp_bounds(query: &surface::ExplorerQuery) -> Result<(u32, u32, u32), super::UiError> {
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
    coverage: surface::ExplorerCoverage,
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
    query: &'a surface::ExplorerQuery,
    filter: &'a ParsedFilter,
    bounds: GraphBounds,
}

fn build_graph(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    query: &surface::ExplorerQuery,
) -> Result<surface::ExplorerGraph, super::UiError> {
    let (max_nodes, max_edges, max_depth) = clamp_bounds(query)?;
    let bounds = GraphBounds {
        max_nodes,
        max_edges,
        max_depth,
    };
    let metadata = super::views::ViewMetadata::capture(workspace, scope)?;
    let suppressions = workspace.active_suppressions()?;
    let filter = ParsedFilter::parse(query);
    let mut selection = {
        let request = SelectionRequest {
            workspace,
            scope,
            suppressions: &suppressions,
            query,
            filter: &filter,
            bounds,
        };
        match query.mode {
            surface::ExplorerMode::Neighborhood => select_neighborhood(&request)?,
            surface::ExplorerMode::Clusters | surface::ExplorerMode::Proposals => {
                select_clusters_or_proposals(&request)?
            }
        }
    };

    let overlay = if query.show_coverage_overlay {
        let overlay = coverage::OverlayIndex::evaluate(workspace, metadata.revision, scope)?;
        if query.mode == surface::ExplorerMode::Clusters
            && query.epistemic != EpistemicFilter::ProposedOnly
            && filter.relation_type.is_none()
            && filter.status.is_none()
        {
            let request = SelectionRequest {
                workspace,
                scope,
                suppressions: &suppressions,
                query,
                filter: &filter,
                bounds,
            };
            include_overlay_entities(&request, &overlay, &mut selection)?;
        }
        Some(overlay)
    } else {
        None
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

    finalize_graph(metadata, query, bounds, selection, &cluster_map, overlay)
}

fn include_overlay_entities(
    request: &SelectionRequest<'_>,
    overlay: &coverage::OverlayIndex,
    selection: &mut WalkSelection,
) -> Result<(), super::UiError> {
    let max_nodes_usize = usize::try_from(request.bounds.max_nodes)
        .map_err(|_| super::UiError::State("node cap exceeds addressable range".to_owned()))?;
    for entity_id in overlay.live_dual_graph_ids() {
        if selection.nodes.contains_key(&entity_id) {
            continue;
        }
        if selection.nodes.len() >= max_nodes_usize {
            selection.coverage.node_limit_reached = true;
            break;
        }
        if let Some(meta) = load_entity_metadata(
            request.workspace,
            request.scope,
            request.suppressions,
            entity_id,
        )? && request.filter.matches_entity(&meta)
        {
            selection.nodes.insert(entity_id, meta);
            selection.depths.insert(entity_id, 0);
            selection.coverage.candidate_entities_seen =
                selection.coverage.candidate_entities_seen.saturating_add(1);
        }
    }
    debug_assert!(selection.nodes.len() <= max_nodes_usize);
    debug_assert_eq!(selection.depths.len(), selection.nodes.len());
    Ok(())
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
    query: &'a surface::ExplorerQuery,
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
    coverage: surface::ExplorerCoverage,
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
        coverage: surface::ExplorerCoverage {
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
        coverage: surface::ExplorerCoverage {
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
