//! Graph view data returned by one bounded cluster/neighborhood query.

/// Exploration mode for the interactive graph & cluster pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
// Each explorer mode chooses an explicit rendering path.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum ExplorerMode {
    /// Ego neighborhood within `depth` hops of a center entity.
    Neighborhood,
    /// Connected-component / topic-cluster overview of the active scope.
    #[default]
    Clusters,
    /// Focus on `proposed` relations awaiting human review.
    Proposals,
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
    pub grouping: super::ExplorerGrouping,
    pub epistemic: super::EpistemicFilter,
    /// Constant-Potts-Model resolution `gamma in {0.1, 0.25, 0.5}` used when
    /// `grouping == ExplorerGrouping::Community`.
    pub leiden_resolution: super::super::leiden::types::CpmResolution,
}

impl Default for ExplorerQuery {
    fn default() -> Self {
        Self {
            mode: ExplorerMode::Clusters,
            center: None,
            depth: super::CLUSTER_DEFAULT_DEPTH,
            max_nodes: super::CLUSTER_DEFAULT_NODES,
            max_edges: super::CLUSTER_DEFAULT_EDGES,
            filter_text: String::new(),
            relation_type: None,
            cluster_filter: None,
            grouping: super::ExplorerGrouping::Component,
            epistemic: super::EpistemicFilter::AllActive,
            leiden_resolution: super::super::leiden::types::CpmResolution::Balanced,
        }
    }
}

/// One laid-out entity node in the bounded cluster graph.
#[derive(Clone, Debug, PartialEq)]
pub struct ExplorerNode {
    pub projection: super::super::views::entities::ProjectionId,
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
    pub projection: super::super::views::entities::ProjectionId,
    pub canonical: mneme_core::RecordId,
    pub revision: mneme_core::RevisionId,
    pub from: mneme_core::RecordId,
    pub to: mneme_core::RecordId,
    pub from_index: u32,
    pub to_index: u32,
    pub relation_type: String,
    pub status: super::EdgeEpistemicStatus,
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
    pub metadata: super::super::views::ViewMetadata,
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
            .filter(|edge| edge.status == super::EdgeEpistemicStatus::Proposed)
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
