//! End-to-end integration tests for the Desktop Graph Explorer Dual-Graph
//! Coverage Overlay (`OnixResearch/mneme#139`).
#![forbid(unsafe_code)]
#![allow(clippy::expect_used)]

use mneme_desktop::model::cluster::surface::{
    CoverageNodeRole, CoverageOverlaySummary, ExplorerGraph, ExplorerMode, ExplorerQuery,
};
use mneme_desktop::model::cluster::{EdgeEpistemicStatus, EpistemicFilter};
use mneme_desktop::shell::accessibility::{
    FocusControl, GraphScopeKey, HeadlessShell, NodeId, Role, validate_tree,
};

const PRIMARY_SCOPE_NAME: &str = "cedar";
const PRIMARY_SCOPE_SPEC: &str = "project:cedar";
const FOREIGN_SCOPE_NAME: &str = "other";
const TEST_ACTOR: &str = "dual-graph-overlay-test";

fn primary_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, PRIMARY_SCOPE_NAME).expect("scope")
}

fn foreign_scope() -> mneme_core::ScopeId {
    mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, FOREIGN_SCOPE_NAME).expect("scope")
}

fn rid(tag: u8, slot: u8) -> mneme_core::RecordId {
    let mut bytes = [0_u8; 16];
    bytes[0] = tag;
    bytes[15] = slot;
    mneme_core::RecordId::from_bytes(bytes)
}

fn rev(tag: u8, slot: u8, version: u8) -> mneme_core::RevisionId {
    let mut bytes = [0_u8; 16];
    bytes[0] = tag;
    bytes[1] = version;
    bytes[15] = slot;
    mneme_core::RevisionId::from_bytes(bytes)
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    )
}

fn entity_draft(
    id: mneme_core::RecordId,
    rev_id: mneme_core::RevisionId,
    entity_type: &str,
    label: &str,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Entity,
        record_id: id,
        revision_id: rev_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(entity_type),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    }
}

fn relation_draft(
    id: mneme_core::RecordId,
    rev_id: mneme_core::RevisionId,
    relation_type: &str,
    endpoints: (mneme_core::RecordId, mneme_core::RecordId),
    status: Option<&str>,
    scope: &mneme_core::ScopeId,
) -> mneme_store::RecordDraft {
    let (from, to) = endpoints;
    let properties = match status {
        Some(status_name) => mneme_core::Value::symbol_dictionary([(
            mneme_core::Symbol::from("status"),
            mneme_core::Value::symbol(status_name),
        )]),
        None => mneme_core::Value::dictionary([]),
    };
    mneme_store::RecordDraft {
        schema_version: 1,
        kind: mneme_core::RecordKind::Relation,
        record_id: id,
        revision_id: rev_id,
        predecessor: None,
        scope: scope.clone(),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("relation-type"),
                mneme_core::Value::symbol(relation_type),
            ),
            (
                mneme_core::Symbol::from("from"),
                mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("to"),
                mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value(),
            ),
            (mneme_core::Symbol::from("properties"), properties),
        ]),
    }
}

struct DualGraphFixture {
    dir: tempfile::TempDir,
    vault: mneme_desktop::notes::Vault,
    repo_covered: mneme_core::RecordId,
    module_old: mneme_core::RecordId,
    module_new: mneme_core::RecordId,
    module_uncovered: mneme_core::RecordId,
    goal_proven: mneme_core::RecordId,
    goal_unproven: mneme_core::RecordId,
    intent_main: mneme_core::RecordId,
    finding_stale: mneme_core::RecordId,
    fact_note: mneme_core::RecordId,
    person_reviewer: mneme_core::RecordId,
    anchor_intent_repo: mneme_core::RecordId,
    anchor_finding_old: mneme_core::RecordId,
    anchor_proposed_uncovered: mneme_core::RecordId,
    anchor_rejected_uncovered: mneme_core::RecordId,
    anchor_non_asset: mneme_core::RecordId,
    rel_spawns: mneme_core::RecordId,
    rel_proves: mneme_core::RecordId,
    rel_supersedes: mneme_core::RecordId,
    foreign_intent: mneme_core::RecordId,
}

impl DualGraphFixture {
    fn seed() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let scope = primary_scope();
        let other_scope = foreign_scope();

        let vault = mneme_desktop::notes::Vault::ensure(dir.path(), TEST_ACTOR, scope.clone())
            .expect("vault");
        let _note = vault
            .create_note("Dual-Graph Audit", mneme_notes::Format::Markdown)
            .expect("create seed note");

        let repo_covered = rid(0x10, 1);
        let module_old = rid(0x10, 2);
        let module_new = rid(0x10, 3);
        let module_uncovered = rid(0x10, 4);

        let goal_proven = rid(0x20, 1);
        let goal_unproven = rid(0x20, 2);
        let intent_main = rid(0x20, 3);
        let finding_stale = rid(0x20, 4);
        let fact_note = rid(0x20, 5);
        let person_reviewer = rid(0x20, 6);

        let rel_spawns = rid(0x30, 1);
        let rel_proves = rid(0x30, 2);
        let rel_yields = rid(0x30, 3);
        let anchor_intent_repo = rid(0x30, 4);
        let anchor_finding_old = rid(0x30, 5);
        let rel_supersedes = rid(0x30, 6);
        let anchor_proposed_uncovered = rid(0x30, 7);
        let rel_authored = rid(0x30, 8);
        let anchor_rejected_uncovered = rid(0x30, 9);
        let anchor_non_asset = rid(0x30, 10);

        let foreign_intent = rid(0x40, 1);
        let foreign_asset = rid(0x40, 2);
        let foreign_anchor_local = rid(0x40, 3);
        let foreign_anchor_cross = rid(0x40, 4);

        let mut workspace =
            mneme_store::Workspace::open(dir.path(), workspace_config()).expect("open workspace");
        let base = workspace.current_revision().expect("base revision");

        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: TEST_ACTOR.to_owned(),
                scope: scope.clone(),
                idempotency_key: "seed-dual-graph-primary".to_owned(),
                records: vec![
                    // Shared Asset Graph nodes (`repo`, `module`)
                    entity_draft(repo_covered, rev(0x10, 1, 1), "repo", "mneme-core", &scope),
                    entity_draft(
                        module_old,
                        rev(0x10, 2, 1),
                        "module",
                        "legacy-parser",
                        &scope,
                    ),
                    entity_draft(module_new, rev(0x10, 3, 1), "module", "v2-parser", &scope),
                    entity_draft(
                        module_uncovered,
                        rev(0x10, 4, 1),
                        "module",
                        "untested-sync",
                        &scope,
                    ),
                    // Per-task Exploration Graph (`goal -> spawns -> intent -> proves -> finding`)
                    entity_draft(
                        goal_proven,
                        rev(0x20, 1, 1),
                        "goal",
                        "Verify parser soundness",
                        &scope,
                    ),
                    entity_draft(
                        goal_unproven,
                        rev(0x20, 2, 1),
                        "goal",
                        "Audit sync protocol",
                        &scope,
                    ),
                    entity_draft(
                        intent_main,
                        rev(0x20, 3, 1),
                        "intent",
                        "Inspect parser and core",
                        &scope,
                    ),
                    entity_draft(
                        finding_stale,
                        rev(0x20, 4, 1),
                        "finding",
                        "Legacy parser edge case",
                        &scope,
                    ),
                    entity_draft(
                        fact_note,
                        rev(0x20, 5, 1),
                        "fact",
                        "Token table invariant",
                        &scope,
                    ),
                    // Non-dual-graph entity (`Other` role)
                    entity_draft(
                        person_reviewer,
                        rev(0x20, 6, 1),
                        "person",
                        "Reviewer",
                        &scope,
                    ),
                    // Exploration relations
                    relation_draft(
                        rel_spawns,
                        rev(0x30, 1, 1),
                        mneme_datalog::SPAWNS_RELATION,
                        (goal_proven, intent_main),
                        None,
                        &scope,
                    ),
                    relation_draft(
                        rel_proves,
                        rev(0x30, 2, 1),
                        mneme_datalog::PROVES_RELATION,
                        (intent_main, finding_stale),
                        None,
                        &scope,
                    ),
                    relation_draft(
                        rel_yields,
                        rev(0x30, 3, 1),
                        mneme_datalog::YIELDS_RELATION,
                        (intent_main, fact_note),
                        None,
                        &scope,
                    ),
                    // Accepted `anchored_to` edges
                    relation_draft(
                        anchor_intent_repo,
                        rev(0x30, 4, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (intent_main, repo_covered),
                        None,
                        &scope,
                    ),
                    relation_draft(
                        anchor_finding_old,
                        rev(0x30, 5, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (finding_stale, module_old),
                        None,
                        &scope,
                    ),
                    // Superseded asset making `finding_stale` stale
                    relation_draft(
                        rel_supersedes,
                        rev(0x30, 6, 1),
                        mneme_datalog::SUPERSEDES_ASSET_RELATION,
                        (module_new, module_old),
                        None,
                        &scope,
                    ),
                    // `Proposed` (unaccepted) anchor on `module_uncovered` — must NEVER cover!
                    relation_draft(
                        anchor_proposed_uncovered,
                        rev(0x30, 7, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (intent_main, module_uncovered),
                        Some("proposed"),
                        &scope,
                    ),
                    // `Rejected` anchor on `module_uncovered` — must NEVER cover or mark `is_anchor_edge`!
                    relation_draft(
                        anchor_rejected_uncovered,
                        rev(0x30, 9, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (intent_main, module_uncovered),
                        Some("rejected"),
                        &scope,
                    ),
                    // Accepted `anchored_to` targeting a non-asset (`person`) — must NEVER mark `is_anchor_edge`!
                    relation_draft(
                        anchor_non_asset,
                        rev(0x30, 10, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (intent_main, person_reviewer),
                        None,
                        &scope,
                    ),
                    // Non-dual-graph accepted relation
                    relation_draft(
                        rel_authored,
                        rev(0x30, 8, 1),
                        "authored_by",
                        (repo_covered, person_reviewer),
                        None,
                        &scope,
                    ),
                ],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit primary dual-graph records");

        // Seed foreign-scope intent and anchors to test strict cross-scope isolation.
        let base_other = workspace.current_revision().expect("base for foreign");
        workspace
            .commit(mneme_store::CommitCommand {
                base: base_other,
                actor: TEST_ACTOR.to_owned(),
                scope: other_scope.clone(),
                idempotency_key: "seed-dual-graph-foreign".to_owned(),
                records: vec![
                    entity_draft(
                        foreign_intent,
                        rev(0x40, 1, 1),
                        "intent",
                        "Foreign scope intent",
                        &other_scope,
                    ),
                    entity_draft(
                        foreign_asset,
                        rev(0x40, 2, 1),
                        "module",
                        "foreign-module",
                        &other_scope,
                    ),
                    relation_draft(
                        foreign_anchor_local,
                        rev(0x40, 3, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (foreign_intent, foreign_asset),
                        None,
                        &other_scope,
                    ),
                    relation_draft(
                        foreign_anchor_cross,
                        rev(0x40, 4, 1),
                        mneme_datalog::ANCHORED_TO_RELATION,
                        (foreign_intent, module_uncovered),
                        None,
                        &other_scope,
                    ),
                ],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit foreign scope records");

        Self {
            dir,
            vault,
            repo_covered,
            module_old,
            module_new,
            module_uncovered,
            goal_proven,
            goal_unproven,
            intent_main,
            finding_stale,
            fact_note,
            person_reviewer,
            anchor_intent_repo,
            anchor_finding_old,
            anchor_proposed_uncovered,
            anchor_rejected_uncovered,
            anchor_non_asset,
            rel_spawns,
            rel_proves,
            rel_supersedes,
            foreign_intent,
        }
    }

    fn root(&self) -> &std::path::Path {
        self.dir.path()
    }

    fn forget_entity(&self, target: mneme_core::RecordId, key: &str) {
        let mut workspace =
            mneme_store::Workspace::open(self.root(), workspace_config()).expect("open workspace");
        let base = workspace.current_revision().expect("current revision");
        let next_generation = workspace
            .eligibility_generation()
            .expect("eligibility generation")
            .saturating_add(1);
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: TEST_ACTOR.to_owned(),
                scope: primary_scope(),
                idempotency_key: key.to_owned(),
                records: Vec::new(),
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: Some(mneme_store::RetentionCommit {
                    operation_id: format!("op-{key}"),
                    operation_kind: "forget".to_owned(),
                    policy_version: "mneme-retention-policy/v1".to_owned(),
                    selectors: vec![mneme_store::RetentionSelector {
                        ordinal: 0,
                        kind: "entity".to_owned(),
                        target: Some(target),
                        revision: None,
                        digest: None,
                    }],
                    suppressions: vec![mneme_store::RetentionSuppression {
                        operation_id: format!("op-{key}"),
                        target,
                        revision: None,
                        target_kind: "entity".to_owned(),
                        mode: mneme_store::SuppressionMode::Forgotten,
                        content_digest: None,
                        generation: next_generation,
                    }],
                    locations: Vec::new(),
                    retained_metadata: Vec::new(),
                }),
            })
            .expect("forget entity");
    }
}

fn node_role(graph: &ExplorerGraph, id: mneme_core::RecordId) -> Option<CoverageNodeRole> {
    graph
        .nodes
        .iter()
        .find(|node| node.canonical == id)
        .expect("expected node in graph")
        .coverage_role
}

fn find_edge(
    graph: &ExplorerGraph,
    id: mneme_core::RecordId,
) -> &mneme_desktop::model::cluster::surface::ExplorerEdge {
    graph
        .edges
        .iter()
        .find(|edge| edge.canonical == id)
        .expect("expected edge in graph")
}

#[test]
fn overlay_disabled_preserves_default_graph_behavior() {
    let fixture = DualGraphFixture::seed();
    let query = ExplorerQuery::default();
    assert!(!query.show_coverage_overlay);

    let graph = fixture.vault.cluster_graph(&query).expect("cluster graph");
    assert_eq!(graph.coverage_overlay, None);
    assert!(!graph.nodes.is_empty());
    assert!(graph.nodes.iter().all(|node| node.coverage_role.is_none()));
    assert!(graph.edges.iter().all(|edge| !edge.is_anchor_edge));
}

#[test]
fn overlay_classifies_assets_stale_findings_goals_and_accepted_anchors() {
    let fixture = DualGraphFixture::seed();
    let query = ExplorerQuery {
        show_coverage_overlay: true,
        ..ExplorerQuery::default()
    };
    let graph = fixture.vault.cluster_graph(&query).expect("cluster graph");

    let summary = graph
        .coverage_overlay
        .as_ref()
        .expect("coverage overlay summary");
    assert_eq!(
        summary,
        &CoverageOverlaySummary {
            covered_assets: 2,
            uncovered_assets: 2,
            stale_findings: 1,
            proven_goals: 1,
            unproven_goals: 1,
            anchor_edges: 2,
            is_complete: true,
        }
    );
    assert_eq!(
        summary.summary_line(),
        "Coverage: 2 covered · 2 uncovered · 1 stale findings · 2 anchors"
    );

    // Assets: covered vs uncovered (Proposed anchor NEVER covers `module_uncovered`)
    assert_eq!(
        node_role(&graph, fixture.repo_covered),
        Some(CoverageNodeRole::CoveredAsset)
    );
    assert_eq!(
        node_role(&graph, fixture.module_old),
        Some(CoverageNodeRole::CoveredAsset)
    );
    assert_eq!(
        node_role(&graph, fixture.module_new),
        Some(CoverageNodeRole::UncoveredAsset)
    );
    assert_eq!(
        node_role(&graph, fixture.module_uncovered),
        Some(CoverageNodeRole::UncoveredAsset)
    );

    // Exploration plane: stale finding, goals, non-goal exploration nodes, other
    assert_eq!(
        node_role(&graph, fixture.finding_stale),
        Some(CoverageNodeRole::StaleFinding)
    );
    assert_eq!(
        node_role(&graph, fixture.goal_proven),
        Some(CoverageNodeRole::ExplorationGoal)
    );
    assert_eq!(
        node_role(&graph, fixture.goal_unproven),
        Some(CoverageNodeRole::ExplorationGoal)
    );
    assert_eq!(
        node_role(&graph, fixture.intent_main),
        Some(CoverageNodeRole::ExplorationNode)
    );
    assert_eq!(
        node_role(&graph, fixture.fact_note),
        Some(CoverageNodeRole::ExplorationNode)
    );
    assert_eq!(
        node_role(&graph, fixture.person_reviewer),
        Some(CoverageNodeRole::Other)
    );

    // Accepted anchor edges are marked; proposed anchor and ordinary edges are NOT.
    let intent_repo = find_edge(&graph, fixture.anchor_intent_repo);
    assert_eq!(intent_repo.status, EdgeEpistemicStatus::Accepted);
    assert!(intent_repo.is_anchor_edge);

    let finding_old = find_edge(&graph, fixture.anchor_finding_old);
    assert_eq!(finding_old.status, EdgeEpistemicStatus::Accepted);
    assert!(finding_old.is_anchor_edge);

    let proposed_anchor = find_edge(&graph, fixture.anchor_proposed_uncovered);
    assert_eq!(proposed_anchor.status, EdgeEpistemicStatus::Proposed);
    assert!(!proposed_anchor.is_anchor_edge);

    assert!(!find_edge(&graph, fixture.rel_spawns).is_anchor_edge);
    assert!(!find_edge(&graph, fixture.rel_proves).is_anchor_edge);
    assert!(!find_edge(&graph, fixture.rel_supersedes).is_anchor_edge);

    // Accepted `anchored_to` targeting a non-asset (`person`) MUST NOT mark `is_anchor_edge`.
    let non_asset_anchor = find_edge(&graph, fixture.anchor_non_asset);
    assert_eq!(non_asset_anchor.status, EdgeEpistemicStatus::Accepted);
    assert!(!non_asset_anchor.is_anchor_edge);

    // Foreign-scope intent never leaks into the primary scope graph.
    assert!(
        !graph
            .nodes
            .iter()
            .any(|node| node.canonical == fixture.foreign_intent)
    );
}

#[test]
fn rejected_and_non_asset_anchors_and_proposed_only_filter_honor_epistemic_bounds() {
    let fixture = DualGraphFixture::seed();

    // 1. `IncludeRejected` surfaces the rejected `anchored_to` edge with `is_anchor_edge == false`,
    //    and accepted `anchored_to` targeting a non-asset (`person`) also keeps `is_anchor_edge == false`.
    let with_rejected = fixture
        .vault
        .cluster_graph(&ExplorerQuery {
            mode: ExplorerMode::Clusters,
            epistemic: EpistemicFilter::IncludeRejected,
            show_coverage_overlay: true,
            ..ExplorerQuery::default()
        })
        .expect("include rejected graph");
    let rejected_anchor = find_edge(&with_rejected, fixture.anchor_rejected_uncovered);
    assert_eq!(rejected_anchor.status, EdgeEpistemicStatus::Rejected);
    assert!(!rejected_anchor.is_anchor_edge);

    let non_asset_anchor = find_edge(&with_rejected, fixture.anchor_non_asset);
    assert_eq!(non_asset_anchor.status, EdgeEpistemicStatus::Accepted);
    assert!(!non_asset_anchor.is_anchor_edge);

    assert_eq!(
        node_role(&with_rejected, fixture.module_uncovered),
        Some(CoverageNodeRole::UncoveredAsset)
    );
    let summary = with_rejected
        .coverage_overlay
        .as_ref()
        .expect("overlay summary with rejected");
    assert_eq!(summary.anchor_edges, 2);
    assert_eq!(summary.covered_assets, 2);
    assert_eq!(summary.uncovered_assets, 2);

    // 2. `Clusters` + `ProposedOnly` + overlay MUST NOT inject accepted-only Dual-Graph nodes.
    let proposed_only = fixture
        .vault
        .cluster_graph(&ExplorerQuery {
            mode: ExplorerMode::Clusters,
            epistemic: EpistemicFilter::ProposedOnly,
            show_coverage_overlay: true,
            ..ExplorerQuery::default()
        })
        .expect("proposed only graph");
    let node_ids: std::collections::BTreeSet<mneme_core::RecordId> = proposed_only
        .nodes
        .iter()
        .map(|node| node.canonical)
        .collect();
    assert_eq!(node_ids.len(), 2);
    assert!(node_ids.contains(&fixture.intent_main));
    assert!(node_ids.contains(&fixture.module_uncovered));
    assert!(!node_ids.contains(&fixture.repo_covered));
    assert!(!node_ids.contains(&fixture.module_old));
    assert!(!node_ids.contains(&fixture.module_new));
    assert!(!node_ids.contains(&fixture.goal_proven));
    assert!(!node_ids.contains(&fixture.goal_unproven));
    assert!(!node_ids.contains(&fixture.finding_stale));

    assert_eq!(proposed_only.edges.len(), 1);
    let proposed_edge = find_edge(&proposed_only, fixture.anchor_proposed_uncovered);
    assert_eq!(proposed_edge.status, EdgeEpistemicStatus::Proposed);
    assert!(!proposed_edge.is_anchor_edge);
    assert_eq!(
        node_role(&proposed_only, fixture.module_uncovered),
        Some(CoverageNodeRole::UncoveredAsset)
    );
    assert_eq!(
        node_role(&proposed_only, fixture.intent_main),
        Some(CoverageNodeRole::ExplorationNode)
    );
    assert!(proposed_only.coverage_overlay.is_some());
}

#[test]
fn keyboard_focus_and_activation_toggles_coverage_overlay() {
    let fixture = DualGraphFixture::seed();
    let mut shell =
        HeadlessShell::open(fixture.root(), PRIMARY_SCOPE_SPEC).expect("open headless shell");

    shell.open_graph(GraphScopeKey::Cluster);
    assert!(!shell.is_coverage_overlay_enabled());
    assert!(
        shell
            .focus_order()
            .contains(&FocusControl::ClusterCoverageToggle)
    );

    shell.focus_control(FocusControl::ClusterCoverageToggle);
    assert_eq!(
        shell.active_focus(),
        Some(FocusControl::ClusterCoverageToggle)
    );
    let focused_tree = shell.accessibility_tree();
    assert!(validate_tree(&focused_tree).is_empty());
    assert_eq!(
        focused_tree.focused_node_id,
        Some(NodeId::from_key(
            &FocusControl::ClusterCoverageToggle.semantic_key()
        ))
    );

    // Enter activates the focused toggle button to turn the overlay ON.
    shell.press_enter();
    assert!(shell.is_coverage_overlay_enabled());
    let tree_on = shell.accessibility_tree();
    assert!(validate_tree(&tree_on).is_empty());
    assert!(
        tree_on
            .find_by_key("mneme.cluster.coverage.summary")
            .is_some()
    );

    // Space activates the focused toggle button to turn the overlay OFF.
    shell.press_space();
    assert!(!shell.is_coverage_overlay_enabled());
    let tree_off = shell.accessibility_tree();
    assert!(validate_tree(&tree_off).is_empty());
    assert!(tree_off.find_by_key("mneme.cluster.coverage").is_none());
}

#[test]
fn cross_scope_and_forgotten_intent_isolation_reverts_asset_to_uncovered() {
    let fixture = DualGraphFixture::seed();
    let query = ExplorerQuery {
        show_coverage_overlay: true,
        ..ExplorerQuery::default()
    };

    let before = fixture.vault.cluster_graph(&query).expect("before forget");
    assert_eq!(
        node_role(&before, fixture.repo_covered),
        Some(CoverageNodeRole::CoveredAsset)
    );
    assert_eq!(
        node_role(&before, fixture.module_uncovered),
        Some(CoverageNodeRole::UncoveredAsset)
    );

    // Forgetting `intent_main` revokes both its direct coverage of `repo_covered`
    // and its proof of `finding_stale` (which covered `module_old` and proved `goal_proven`).
    fixture.forget_entity(fixture.intent_main, "forget-intent-main");

    let after = fixture.vault.cluster_graph(&query).expect("after forget");
    assert!(
        !after
            .nodes
            .iter()
            .any(|node| node.canonical == fixture.intent_main)
    );
    assert_eq!(
        node_role(&after, fixture.repo_covered),
        Some(CoverageNodeRole::UncoveredAsset)
    );
    assert_eq!(
        node_role(&after, fixture.module_old),
        Some(CoverageNodeRole::UncoveredAsset)
    );
    assert_eq!(
        node_role(&after, fixture.module_uncovered),
        Some(CoverageNodeRole::UncoveredAsset)
    );
    assert_eq!(
        node_role(&after, fixture.finding_stale),
        Some(CoverageNodeRole::StaleFinding)
    );

    let summary = after
        .coverage_overlay
        .as_ref()
        .expect("coverage summary after forget");
    assert_eq!(summary.covered_assets, 0);
    assert_eq!(summary.uncovered_assets, 4);
    assert_eq!(summary.stale_findings, 1);
    assert_eq!(summary.proven_goals, 0);
    assert_eq!(summary.unproven_goals, 2);
    assert_eq!(summary.anchor_edges, 1);
    assert!(summary.is_complete);
}

#[test]
fn command_palette_toggles_overlay_renders_headless_and_projects_valid_accesskit_tree() {
    let fixture = DualGraphFixture::seed();
    let mut shell =
        HeadlessShell::open(fixture.root(), PRIMARY_SCOPE_SPEC).expect("open headless shell");

    assert!(!shell.is_coverage_overlay_enabled());
    assert_eq!(shell.cluster_coverage_overlay(), None);

    // Toggle overlay ON via Command Palette.
    let chosen = shell
        .run_palette_command("Toggle Dual-Graph Coverage Overlay")
        .expect("run coverage overlay palette command");
    assert_eq!(chosen, "Toggle Dual-Graph Coverage Overlay");
    assert!(shell.is_coverage_overlay_enabled());

    let overlay = shell
        .cluster_coverage_overlay()
        .expect("overlay summary loaded in shell");
    assert_eq!(overlay.covered_assets, 2);
    assert_eq!(overlay.uncovered_assets, 2);
    assert_eq!(overlay.stale_findings, 1);
    assert_eq!(overlay.proven_goals, 1);
    assert_eq!(overlay.unproven_goals, 1);
    assert_eq!(overlay.anchor_edges, 2);
    assert!(overlay.is_complete);

    // Headless software render succeeds cleanly with overlay enabled.
    let digest_on = shell
        .render_headless()
        .expect("render headless shell with coverage overlay");
    assert!(!digest_on.is_empty());

    // AccessKit tree validates with zero violations and exposes coverage summary & toggle state.
    let tree_on = shell.accessibility_tree();
    let violations_on = validate_tree(&tree_on);
    assert!(
        violations_on.is_empty(),
        "expected zero AccessKit violations with overlay on, got {violations_on:?}"
    );
    assert!(shell.audit().is_clean());

    let region = tree_on
        .find_by_key("mneme.cluster.coverage")
        .expect("coverage overlay region node");
    assert_eq!(region.role, Role::Region);

    let summary_node = tree_on
        .find_by_key("mneme.cluster.coverage.summary")
        .expect("coverage summary label node");
    assert_eq!(summary_node.role, Role::Label);
    assert_eq!(
        summary_node.name,
        "Coverage: 2 covered · 2 uncovered · 1 stale findings · 2 anchors"
    );

    let toggle_node = tree_on
        .find_by_key("mneme.cluster.coverage-toggle")
        .expect("coverage toggle button node");
    assert_eq!(toggle_node.role, Role::Button);
    assert_eq!(toggle_node.name, "Coverage: On");
    assert_eq!(toggle_node.state.is_selected, Some(true));

    // Toggle overlay OFF via Command Palette.
    let chosen_off = shell
        .run_palette_command("Toggle Dual-Graph Coverage Overlay")
        .expect("toggle coverage overlay off");
    assert_eq!(chosen_off, "Toggle Dual-Graph Coverage Overlay");
    assert!(!shell.is_coverage_overlay_enabled());
    assert_eq!(shell.cluster_coverage_overlay(), None);

    let digest_off = shell
        .render_headless()
        .expect("render headless shell with coverage overlay off");
    assert!(!digest_off.is_empty());
    assert_ne!(digest_on, digest_off);

    let tree_off = shell.accessibility_tree();
    let violations_off = validate_tree(&tree_off);
    assert!(
        violations_off.is_empty(),
        "expected zero AccessKit violations with overlay off, got {violations_off:?}"
    );
    assert!(tree_off.find_by_key("mneme.cluster.coverage").is_none());
    let toggle_off = tree_off
        .find_by_key("mneme.cluster.coverage-toggle")
        .expect("coverage toggle button node when off");
    assert_eq!(toggle_off.name, "Coverage overlay");
    assert_eq!(toggle_off.state.is_selected, Some(false));
}

#[test]
fn coverage_summary_reports_partial_badge_when_incomplete() {
    let partial = CoverageOverlaySummary {
        covered_assets: 3,
        uncovered_assets: 1,
        stale_findings: 0,
        proven_goals: 1,
        unproven_goals: 0,
        anchor_edges: 3,
        is_complete: false,
    };
    assert_eq!(
        partial.summary_line(),
        "Coverage: 3 covered · 1 uncovered · 0 stale findings · 3 anchors (partial)"
    );

    let complete = CoverageOverlaySummary {
        is_complete: true,
        ..partial
    };
    assert_eq!(
        complete.summary_line(),
        "Coverage: 3 covered · 1 uncovered · 0 stale findings · 3 anchors"
    );
}
