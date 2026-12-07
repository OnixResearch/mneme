//! Bitemporal timeline stepping and support-graph retraction semantics.

use mneme_notes::direction::epistemics::support::{
    Edge, EdgeKind, Graph, Limits, Node, NodeKind, Standing, Survivor,
};
use mneme_notes::direction::epistemics::timeline::{Counts, MAX_STOPS, Stop, Timeline};

fn stop(sequence: u32) -> Stop {
    Stop {
        revision: format!("rev-{sequence:03}"),
        sequence: u64::from(sequence),
        recorded_at: i64::from(sequence) * 1_000,
        counts: None,
    }
}

fn five() -> Timeline {
    Timeline::new((0..5).rev().map(stop).collect())
}

#[test]
fn a_new_timeline_is_ordered_deduplicated_and_live() {
    let mut stops: Vec<Stop> = [3, 1, 2, 1].into_iter().map(stop).collect();
    stops[0].counts = Some(Counts {
        claims: 2,
        ..Counts::default()
    });
    let timeline = Timeline::new(stops);
    let sequences: Vec<u64> = timeline.stops().iter().map(|stop| stop.sequence).collect();
    assert_eq!(sequences, vec![1, 2, 3]);
    assert!(timeline.is_live());
    assert_eq!(timeline.selected().map(|stop| stop.sequence), Some(3));
    assert_eq!(timeline.selected_index(), Some(2));
    assert_eq!(timeline.recorded_revision(), None);
}

#[test]
fn stepping_earlier_clamps_at_the_oldest_stop_and_later_returns_live() {
    let timeline = five().step_earlier();
    assert_eq!(timeline.recorded_index(), Some(3));
    assert_eq!(timeline.recorded_revision(), Some("rev-003"));
    let oldest = (0..10).fold(timeline, |timeline, _| timeline.step_earlier());
    assert_eq!(oldest.recorded_index(), Some(0));
    let back = (0..3).fold(oldest, |timeline, _| timeline.step_later());
    assert_eq!(back.recorded_index(), Some(3));
    let live = back.step_later();
    assert!(live.is_live());
    assert!(live.clone().step_later().is_live());
    assert_eq!(live.selected().map(|stop| stop.sequence), Some(4));
}

#[test]
fn jumping_clamps_and_the_head_index_is_live() {
    assert_eq!(five().jump_to_index(2).recorded_index(), Some(2));
    assert!(five().jump_to_index(4).is_live());
    assert!(five().jump_to_index(u32::MAX).is_live());
    assert!(five().jump_to_index(1).jump_to_live().is_live());
}

#[test]
fn an_empty_or_single_stop_timeline_never_leaves_live() {
    let empty = Timeline::new(Vec::new())
        .step_earlier()
        .jump_to_index(0)
        .step_later();
    assert!(empty.is_live());
    assert_eq!(empty.selected(), None);
    let single = Timeline::new(vec![stop(7)]).step_earlier();
    assert!(single.is_live());
    assert_eq!(single.selected().map(|stop| stop.sequence), Some(7));
}

#[test]
fn the_valid_time_cursor_is_independent_and_clear_scrub_resets_both() {
    let filtered = five().step_earlier().set_valid_time_filter(Some(42));
    assert_eq!(filtered.valid_time(), Some(42));
    assert_eq!(filtered.recorded_index(), Some(3));
    assert!(filtered.is_scrubbed());
    let only_valid = five().set_valid_time_filter(Some(42));
    assert!(only_valid.is_live());
    assert!(only_valid.is_scrubbed());
    let cleared = filtered.clear_scrub();
    assert!(cleared.is_live());
    assert_eq!(cleared.valid_time(), None);
    assert!(!cleared.is_scrubbed());
}

#[test]
fn reloading_keeps_the_scrubbed_revision_or_returns_to_live() {
    let scrubbed = five().jump_to_index(1).set_valid_time_filter(Some(9));
    let grown = scrubbed.clone().reload((0..7).map(stop).collect());
    assert_eq!(grown.recorded_revision(), Some("rev-001"));
    assert_eq!(grown.valid_time(), Some(9));
    let dropped = scrubbed.clone().reload((2..7).map(stop).collect());
    assert!(dropped.is_live());
    assert_eq!(dropped.valid_time(), Some(9));
    let now_head = scrubbed.reload((0..2).map(stop).collect());
    assert!(now_head.is_live());
}

#[test]
fn a_timeline_keeps_only_the_newest_stops() {
    let total = MAX_STOPS + 10;
    let timeline = Timeline::new((0..total).map(stop).collect());
    assert_eq!(timeline.stop_count(), MAX_STOPS);
    assert_eq!(timeline.stops().first().map(|stop| stop.sequence), Some(10));
    assert_eq!(
        timeline.selected().map(|stop| stop.sequence),
        Some(u64::from(total - 1))
    );
}

/// Deterministic generator for the property tests.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    /// A value in `0..bound`; the remainder always fits the bound's type.
    fn below(&mut self, bound: u32) -> u32 {
        (self.next() % u64::from(bound.max(1))) as u32
    }

    fn index(&mut self, bound: usize) -> usize {
        (self.next() as usize) % bound.max(1)
    }
}

#[test]
fn random_scrubbing_keeps_the_cursor_inside_the_timeline() {
    let mut random = Lcg(17);
    for _ in 0..300 {
        let count = random.below(8);
        let mut timeline = Timeline::new((0..count).map(stop).collect());
        for _ in 0..20 {
            timeline = match random.below(5) {
                0 => timeline.step_earlier(),
                1 => timeline.step_later(),
                2 => timeline.jump_to_index(random.below(12)),
                3 => timeline.jump_to_live(),
                _ => timeline.clear_scrub(),
            };
            if let Some(index) = timeline.recorded_index() {
                assert!(index + 1 < timeline.stop_count());
                let round_trip = timeline.clone().step_later().step_earlier();
                assert_eq!(round_trip.recorded_index(), Some(index));
            }
            assert_eq!(timeline.selected().is_some(), count > 0);
        }
    }
}

fn node(id: &str, kind: NodeKind) -> Node {
    Node {
        id: id.to_owned(),
        kind,
        label: format!("{id} label"),
    }
}

fn edge(from: &str, to: &str, kind: EdgeKind) -> Edge {
    Edge {
        from: from.to_owned(),
        to: to.to_owned(),
        kind,
    }
}

fn names(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn survivor(id: &str, roots: &[&str]) -> Survivor {
    Survivor {
        id: id.to_owned(),
        roots: names(roots),
    }
}

#[test]
fn standing_separates_independent_roots_from_derived_summaries() {
    let graph = Graph::new(
        vec![
            node("s1", NodeKind::Source),
            node("s2", NodeKind::Source),
            node("witness", NodeKind::Decision),
            node("claim", NodeKind::Claim),
            node("summary", NodeKind::Summary),
            node("orphan", NodeKind::Claim),
            node("decision", NodeKind::Decision),
        ],
        vec![
            edge("s1", "claim", EdgeKind::IndependentRoot),
            edge("s1", "s2", EdgeKind::DerivedFrom),
            edge("witness", "decision", EdgeKind::IndependentRoot),
            edge("claim", "summary", EdgeKind::CorroboratedBy),
        ],
        Limits::default(),
    );
    let standing = |id: &str| graph.standing(id);
    assert_eq!(standing("s1"), Some(Standing::IndependentRoot));
    assert_eq!(standing("witness"), Some(Standing::IndependentRoot));
    assert_eq!(standing("s2"), Some(Standing::DerivedSummary));
    assert_eq!(standing("summary"), Some(Standing::DerivedSummary));
    assert_eq!(standing("claim"), Some(Standing::Corroborated));
    assert_eq!(standing("decision"), Some(Standing::Corroborated));
    assert_eq!(standing("orphan"), Some(Standing::Unsupported));
    assert_eq!(standing("absent"), None);
}

#[test]
fn a_single_root_diamond_survives_losing_one_branch_but_not_its_root() {
    let graph = Graph::new(
        vec![
            node("s", NodeKind::Source),
            node("left", NodeKind::Claim),
            node("right", NodeKind::Claim),
            node("summary", NodeKind::Summary),
        ],
        vec![
            edge("s", "left", EdgeKind::IndependentRoot),
            edge("s", "right", EdgeKind::IndependentRoot),
            edge("left", "summary", EdgeKind::DerivedFrom),
            edge("right", "summary", EdgeKind::DerivedFrom),
        ],
        Limits::default(),
    );
    let branch = graph.retract_preview("left");
    assert_eq!(branch.as_ref().map(|r| r.collapsing.clone()), Some(vec![]));
    assert_eq!(
        branch.map(|r| r.surviving),
        Some(vec![survivor("summary", &["s"])])
    );
    let root = graph.retract_preview("s");
    assert_eq!(
        root.as_ref().map(|r| r.collapsing.clone()),
        Some(names(&["left", "right", "summary"]))
    );
    assert_eq!(root.map(|r| r.surviving), Some(vec![]));
}

#[test]
fn a_two_root_diamond_keeps_the_summary_on_the_untouched_root() {
    let graph = Graph::new(
        vec![
            node("s1", NodeKind::Source),
            node("s2", NodeKind::Source),
            node("c1", NodeKind::Claim),
            node("c2", NodeKind::Claim),
            node("summary", NodeKind::Summary),
            node("verdict", NodeKind::Decision),
        ],
        vec![
            edge("s1", "c1", EdgeKind::IndependentRoot),
            edge("s2", "c2", EdgeKind::IndependentRoot),
            edge("c1", "summary", EdgeKind::DerivedFrom),
            edge("c2", "summary", EdgeKind::DerivedFrom),
            edge("c1", "verdict", EdgeKind::DerivedFrom),
        ],
        Limits::default(),
    );
    let retraction = graph.retract_preview("s1");
    assert_eq!(
        retraction.as_ref().map(|r| r.collapsing.clone()),
        Some(names(&["c1", "verdict"]))
    );
    assert_eq!(
        retraction.map(|r| r.surviving),
        Some(vec![survivor("summary", &["s2"])])
    );
}

#[test]
fn circular_support_never_props_a_node_up() {
    let graph = Graph::new(
        vec![
            node("s", NodeKind::Source),
            node("a", NodeKind::Claim),
            node("b", NodeKind::Claim),
            node("x", NodeKind::Claim),
            node("y", NodeKind::Claim),
        ],
        vec![
            edge("s", "a", EdgeKind::IndependentRoot),
            edge("a", "b", EdgeKind::CorroboratedBy),
            edge("b", "a", EdgeKind::CorroboratedBy),
            edge("x", "y", EdgeKind::CorroboratedBy),
            edge("y", "x", EdgeKind::CorroboratedBy),
        ],
        Limits::default(),
    );
    let retraction = graph.retract_preview("a");
    assert_eq!(
        retraction.as_ref().map(|r| r.collapsing.clone()),
        Some(names(&["b"]))
    );
    assert_eq!(retraction.map(|r| r.surviving), Some(vec![]));
    assert_eq!(
        graph.retract_preview("x").map(|r| r.collapsing),
        Some(names(&["y"]))
    );
    assert_eq!(graph.standing("x"), Some(Standing::Corroborated));
}

#[test]
fn upstream_lists_the_ancestors_their_roots_and_only_their_edges() {
    let graph = Graph::new(
        vec![
            node("s1", NodeKind::Source),
            node("s2", NodeKind::Source),
            node("c1", NodeKind::Claim),
            node("summary", NodeKind::Summary),
            node("after", NodeKind::Decision),
        ],
        vec![
            edge("s1", "c1", EdgeKind::IndependentRoot),
            edge("c1", "summary", EdgeKind::DerivedFrom),
            edge("s2", "summary", EdgeKind::CorroboratedBy),
            edge("summary", "after", EdgeKind::DerivedFrom),
        ],
        Limits::default(),
    );
    let upstream = graph.upstream("summary");
    assert_eq!(
        upstream.as_ref().map(|u| u.roots.clone()),
        Some(names(&["s1", "s2"]))
    );
    assert_eq!(
        upstream.as_ref().map(|u| u.nodes.clone()),
        Some(vec![
            ("c1".to_owned(), Standing::Corroborated),
            ("s1".to_owned(), Standing::IndependentRoot),
            ("s2".to_owned(), Standing::IndependentRoot),
            ("summary".to_owned(), Standing::DerivedSummary),
        ])
    );
    let edge_count = upstream.map(|u| u.edges.len());
    assert_eq!(edge_count, Some(3));
    assert_eq!(graph.upstream("absent"), None);
    assert_eq!(graph.retract_preview("absent"), None);
}

#[test]
fn withheld_endpoints_and_self_loops_are_dropped_and_bounds_truncate() {
    let graph = Graph::new(
        vec![node("s", NodeKind::Source), node("c", NodeKind::Claim)],
        vec![
            edge("forgotten", "c", EdgeKind::IndependentRoot),
            edge("c", "c", EdgeKind::CorroboratedBy),
        ],
        Limits::default(),
    );
    assert!(graph.edges().is_empty());
    assert_eq!(graph.standing("c"), Some(Standing::Unsupported));
    assert!(!graph.is_truncated());
    let nodes_cut = Graph::new(
        vec![
            node("a", NodeKind::Source),
            node("b", NodeKind::Source),
            node("a", NodeKind::Claim),
            node("c", NodeKind::Claim),
        ],
        Vec::new(),
        Limits { nodes: 2, edges: 8 },
    );
    assert_eq!(nodes_cut.node_count(), 2);
    assert_eq!(nodes_cut.node("a").map(|n| n.kind), Some(NodeKind::Source));
    assert!(nodes_cut.is_truncated());
    let edges_cut = Graph::new(
        vec![node("s", NodeKind::Source), node("c", NodeKind::Claim)],
        vec![
            edge("s", "c", EdgeKind::IndependentRoot),
            edge("s", "c", EdgeKind::CorroboratedBy),
        ],
        Limits { nodes: 8, edges: 1 },
    );
    assert_eq!(edges_cut.edges().len(), 1);
    assert!(edges_cut.is_truncated());
}

fn random_graph(random: &mut Lcg) -> Graph {
    let size = 1 + random.below(9);
    let kinds = [
        NodeKind::Source,
        NodeKind::Claim,
        NodeKind::Decision,
        NodeKind::Summary,
    ];
    let edge_kinds = [
        EdgeKind::IndependentRoot,
        EdgeKind::DerivedFrom,
        EdgeKind::CorroboratedBy,
    ];
    let nodes = (0..size)
        .map(|index| {
            let kind = kinds[random.index(kinds.len())];
            node(&format!("n{index}"), kind)
        })
        .collect();
    let edges = (0..random.below(size * 2 + 1))
        .map(|_| {
            let kind = edge_kinds[random.index(edge_kinds.len())];
            edge(
                &format!("n{}", random.below(size)),
                &format!("n{}", random.below(size)),
                kind,
            )
        })
        .collect();
    Graph::new(nodes, edges, Limits::default())
}

/// Reachability by repeated relaxation over the edge list, skipping `removed`.
fn oracle_reach(graph: &Graph, from: &str, removed: &str) -> Vec<String> {
    let edges = graph.edges();
    let mut reached = vec![from.to_owned()];
    loop {
        let before = reached.len();
        for edge in &edges {
            if edge.to != removed && reached.contains(&edge.from) && !reached.contains(&edge.to) {
                reached.push(edge.to.clone());
            }
        }
        if reached.len() == before {
            return reached;
        }
    }
}

#[test]
fn random_retractions_match_a_brute_force_reachability_oracle() {
    let mut random = Lcg(2026);
    for _ in 0..400 {
        let graph = random_graph(&mut random);
        let before = graph.clone();
        let ids: Vec<String> = graph.nodes().map(|node| node.id.clone()).collect();
        let roots: Vec<&String> = ids
            .iter()
            .filter(|id| graph.standing(id) == Some(Standing::IndependentRoot))
            .collect();
        for target in &ids {
            let preview = graph.retract_preview(target);
            assert!(preview.is_some(), "a present node has a preview");
            let Some(preview) = preview else {
                continue;
            };
            assert_eq!(graph.retract_preview(target), Some(preview.clone()));
            let downstream: Vec<String> = oracle_reach(&graph, target, "")
                .into_iter()
                .filter(|id| id != target)
                .collect();
            let mut partition: Vec<String> = preview.collapsing.clone();
            partition.extend(preview.surviving.iter().map(|s| s.id.clone()));
            partition.sort();
            let mut expected = downstream.clone();
            expected.sort();
            assert_eq!(partition, expected);
            for id in &downstream {
                let supporting: Vec<String> = roots
                    .iter()
                    .filter(|root| **root != target)
                    .filter(|root| oracle_reach(&graph, root, target).contains(id))
                    .map(|root| (*root).clone())
                    .collect();
                let survived = preview.surviving.iter().find(|s| &s.id == id);
                assert_eq!(survived.map(|s| s.roots.clone()), {
                    (!supporting.is_empty()).then_some(supporting)
                });
            }
        }
        assert_eq!(graph, before);
    }
}
