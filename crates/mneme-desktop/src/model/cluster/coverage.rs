//! Read-only Dual-Graph coverage overlay projection backed by standing Datalog queries.

use super::EdgeEpistemicStatus;
use super::surface::{CoverageNodeRole, CoverageOverlaySummary};

/// Indexed Dual-Graph coverage report evaluated at one pinned revision and scope.
pub(super) struct OverlayIndex {
    summary: CoverageOverlaySummary,
    assets: Vec<mneme_core::RecordId>,
    exploration_nodes_ordered: Vec<mneme_core::RecordId>,
    covered_assets: std::collections::BTreeSet<mneme_core::RecordId>,
    uncovered_assets: std::collections::BTreeSet<mneme_core::RecordId>,
    stale_findings: std::collections::BTreeSet<mneme_core::RecordId>,
    goals: std::collections::BTreeSet<mneme_core::RecordId>,
    exploration_nodes: std::collections::BTreeSet<mneme_core::RecordId>,
    anchors: std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)>,
}

impl OverlayIndex {
    /// Evaluate standing Dual-Graph coverage at the exact `revision` and `scope`
    /// with bounded Datalog limits and strict scope isolation.
    pub(super) fn evaluate(
        workspace: &mut mneme_store::Workspace,
        revision: mneme_core::WorkspaceRevisionId,
        scope: &mneme_core::ScopeId,
    ) -> Result<Self, crate::model::UiError> {
        let access = mneme_memory::Access::scopes([scope.clone()]);
        let report = mneme_datalog::dualgraph::evaluate_dual_graph_coverage_at(
            workspace,
            revision,
            scope,
            &access,
            mneme_datalog::Limits::default(),
        )
        .map_err(|error| {
            crate::model::UiError::State(format!("dual-graph coverage evaluation failed: {error}"))
        })?;
        Ok(Self::from_report(report))
    }

    /// Build lookup indices and summary counts from one Datalog coverage report.
    pub(super) fn from_report(report: mneme_datalog::dualgraph::DualGraphCoverageReport) -> Self {
        let covered_assets: std::collections::BTreeSet<mneme_core::RecordId> =
            report.covered_assets.iter().copied().collect();
        let uncovered_assets: std::collections::BTreeSet<mneme_core::RecordId> =
            report.uncovered_assets.iter().copied().collect();
        let stale_findings: std::collections::BTreeSet<mneme_core::RecordId> = report
            .stale_findings
            .iter()
            .map(|(finding, _)| *finding)
            .collect();
        let goals: std::collections::BTreeSet<mneme_core::RecordId> = report
            .proven_goals
            .iter()
            .chain(&report.unproven_goals)
            .copied()
            .collect();
        let exploration_nodes: std::collections::BTreeSet<mneme_core::RecordId> =
            report.exploration_nodes.iter().copied().collect();
        let anchors: std::collections::BTreeSet<(mneme_core::RecordId, mneme_core::RecordId)> =
            report.anchors.iter().copied().collect();

        // Covered and uncovered asset sets come from stratified negation over accepted assets.
        debug_assert!(covered_assets.is_disjoint(&uncovered_assets));
        debug_assert!(stale_findings.len() <= report.stale_findings.len());

        let summary = CoverageOverlaySummary {
            covered_assets: count_u32(covered_assets.iter()),
            uncovered_assets: count_u32(uncovered_assets.iter()),
            stale_findings: count_u32(stale_findings.iter()),
            proven_goals: count_u32(report.proven_goals.iter()),
            unproven_goals: count_u32(report.unproven_goals.iter()),
            anchor_edges: count_u32(anchors.iter()),
            is_complete: report.is_complete,
        };

        Self {
            summary,
            assets: report.assets,
            exploration_nodes_ordered: report.exploration_nodes,
            covered_assets,
            uncovered_assets,
            stale_findings,
            goals,
            exploration_nodes,
            anchors,
        }
    }

    /// Classify one entity record strictly from the Datalog coverage derivations.
    pub(super) fn classify_node(&self, id: mneme_core::RecordId) -> CoverageNodeRole {
        if self.stale_findings.contains(&id) {
            CoverageNodeRole::StaleFinding
        } else if self.covered_assets.contains(&id) {
            CoverageNodeRole::CoveredAsset
        } else if self.uncovered_assets.contains(&id) {
            CoverageNodeRole::UncoveredAsset
        } else if self.goals.contains(&id) {
            CoverageNodeRole::ExplorationGoal
        } else if self.exploration_nodes.contains(&id) {
            CoverageNodeRole::ExplorationNode
        } else {
            CoverageNodeRole::Other
        }
    }

    /// Whether one graph edge is an accepted exploration-to-asset `anchored_to` link.
    pub(super) fn is_anchor_edge(
        &self,
        from: mneme_core::RecordId,
        to: mneme_core::RecordId,
        relation_type: &str,
        status: EdgeEpistemicStatus,
    ) -> bool {
        status == EdgeEpistemicStatus::Accepted
            && relation_type == mneme_datalog::dualgraph::ANCHORED_TO_RELATION
            && self.anchors.contains(&(from, to))
    }

    /// Live accepted Dual-Graph entities (assets followed by exploration nodes)
    /// in deterministic canonical order.
    pub(super) fn live_dual_graph_ids(&self) -> impl Iterator<Item = mneme_core::RecordId> + '_ {
        self.assets
            .iter()
            .chain(&self.exploration_nodes_ordered)
            .copied()
    }

    /// Consume the index and return its public summary payload.
    pub(super) fn into_summary(self) -> CoverageOverlaySummary {
        self.summary
    }
}

fn count_u32<T>(iter: impl Iterator<Item = T>) -> u32 {
    iter.fold(0_u32, |count, _| count.saturating_add(1))
}
