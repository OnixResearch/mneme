//! Bitemporal timeline stepping and support-graph retraction semantics.

use mneme_notes::direction::epistemics::support::{
    EdgeKind, Graph, Grounding, Limits, Node, NodeKind, Retraction, Standing, Support, Survivor,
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
fn jumping_to_a_revision_finds_its_stop_or_returns_live() {
    let found = five().jump_to_revision("rev-001");
    assert_eq!(found.recorded_index(), Some(1));
    assert_eq!(found.recorded_revision(), Some("rev-001"));
    assert!(found.clone().jump_to_revision("rev-004").is_live());
    assert!(found.jump_to_revision("rev-999").is_live());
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

fn node(id: &str, kind: NodeKind, grounding: Grounding) -> Node {
    Node {
        id: id.to_owned(),
        kind,
        label: format!("{id} label"),
        grounding,
        eligible: true,
    }
}

fn root(id: &str) -> Node {
    node(id, NodeKind::Source, Grounding::Root)
}

fn claim(id: &str) -> Node {
    node(id, NodeKind::Claim, Grounding::Supported)
}

fn ineligible(node: Node) -> Node {
    Node {
        eligible: false,
        ..node
    }
}

fn support(premises: &[&str], conclusion: &str, kind: EdgeKind) -> Support {
    Support {
        premises: names(premises),
        conclusion: conclusion.to_owned(),
        kind,
    }
}

fn derive(premises: &[&str], conclusion: &str) -> Support {
    support(premises, conclusion, EdgeKind::DerivedFrom)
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

fn graph(nodes: Vec<Node>, supports: Vec<Support>) -> Graph {
    Graph::new(nodes, supports, Limits::default())
}

/// The preview of `target`; an absent target previews as a sentinel no
/// assertion below accepts.
fn preview(graph: &Graph, target: &str) -> Retraction {
    graph.retract_preview(target).unwrap_or_else(|| Retraction {
        target: format!("absent {target}"),
        collapsing: names(&["absent"]),
        surviving: Vec::new(),
        unknown: Vec::new(),
        ungrounded: Vec::new(),
    })
}

#[test]
fn standing_separates_roots_derivations_records_and_unknowns() {
    let graph = graph(
        vec![
            root("s1"),
            node("s2", NodeKind::Source, Grounding::Supported),
            claim("claim"),
            node("summary", NodeKind::Summary, Grounding::Supported),
            claim("orphan"),
            node("decision", NodeKind::Decision, Grounding::Detached),
            ineligible(root("withdrawn")),
            node("hidden", NodeKind::Claim, Grounding::Partial),
        ],
        vec![
            derive(&["s1"], "s2"),
            support(&["s1"], "claim", EdgeKind::IndependentRoot),
            support(&["claim"], "summary", EdgeKind::CorroboratedBy),
        ],
    );
    let standing = |id: &str| graph.standing(id);
    assert_eq!(standing("s1"), Some(Standing::IndependentRoot));
    assert_eq!(standing("s2"), Some(Standing::DerivedSummary));
    assert_eq!(standing("summary"), Some(Standing::DerivedSummary));
    assert_eq!(standing("claim"), Some(Standing::Corroborated));
    assert_eq!(standing("orphan"), Some(Standing::Unsupported));
    assert_eq!(standing("decision"), Some(Standing::Recorded));
    assert_eq!(standing("withdrawn"), Some(Standing::Ineligible));
    assert_eq!(standing("hidden"), Some(Standing::Indeterminate));
    assert_eq!(standing("absent"), None);
    assert!(Standing::Recorded.is_standing());
    assert!(!Standing::Indeterminate.is_standing());
}

#[test]
fn a_derivation_needs_every_premise_and_only_a_complete_alternative_saves_it() {
    let both = graph(
        vec![root("a"), root("b"), claim("c")],
        vec![derive(&["a", "b"], "c")],
    );
    assert_eq!(preview(&both, "a").collapsing, names(&["c"]));
    assert_eq!(preview(&both, "a").surviving, Vec::new());
    assert_eq!(preview(&both, "b").collapsing, names(&["c"]));
    let alternative = graph(
        vec![root("a"), root("b"), root("e"), claim("c")],
        vec![derive(&["a", "b"], "c"), derive(&["e"], "c")],
    );
    let retraction = preview(&alternative, "a");
    assert_eq!(retraction.collapsing, Vec::<String>::new());
    assert_eq!(retraction.surviving, vec![survivor("c", &["e"])]);
    let sharing = graph(
        vec![root("a"), root("b"), root("d"), claim("c")],
        vec![derive(&["a", "b"], "c"), derive(&["b", "d"], "c")],
    );
    assert_eq!(
        preview(&sharing, "a").surviving,
        vec![survivor("c", &["b", "d"])]
    );
    assert_eq!(preview(&sharing, "b").collapsing, names(&["c"]));
}

#[test]
fn a_diamond_survives_losing_one_alternative_but_not_a_required_branch() {
    let alternatives = graph(
        vec![
            root("s"),
            claim("left"),
            claim("right"),
            node("summary", NodeKind::Summary, Grounding::Supported),
        ],
        vec![
            derive(&["s"], "left"),
            derive(&["s"], "right"),
            derive(&["left"], "summary"),
            derive(&["right"], "summary"),
        ],
    );
    let branch = preview(&alternatives, "left");
    assert_eq!(branch.collapsing, Vec::<String>::new());
    assert_eq!(branch.surviving, vec![survivor("summary", &["s"])]);
    assert_eq!(
        preview(&alternatives, "s").collapsing,
        names(&["left", "right", "summary"])
    );
    let required = graph(
        vec![
            root("s"),
            claim("left"),
            claim("right"),
            node("summary", NodeKind::Summary, Grounding::Supported),
        ],
        vec![
            derive(&["s"], "left"),
            derive(&["s"], "right"),
            derive(&["left", "right"], "summary"),
        ],
    );
    assert_eq!(preview(&required, "left").collapsing, names(&["summary"]));
}

#[test]
fn a_rootless_cycle_never_stands_and_so_never_collapses() {
    let graph = graph(
        vec![root("s"), claim("a"), claim("b"), claim("x"), claim("y")],
        vec![
            derive(&["s"], "a"),
            support(&["b"], "a", EdgeKind::CorroboratedBy),
            support(&["a"], "b", EdgeKind::CorroboratedBy),
            support(&["y"], "x", EdgeKind::CorroboratedBy),
            support(&["x"], "y", EdgeKind::CorroboratedBy),
        ],
    );
    let grounded = preview(&graph, "a");
    assert_eq!(grounded.collapsing, names(&["b"]));
    assert_eq!(grounded.surviving, Vec::new());
    let rootless = preview(&graph, "x");
    assert_eq!(rootless.collapsing, Vec::<String>::new());
    assert_eq!(rootless.ungrounded, names(&["y"]));
    assert_eq!(graph.standing("x"), Some(Standing::Unsupported));
    assert_eq!(graph.standing("b"), Some(Standing::Corroborated));
}

#[test]
fn undisclosed_support_is_unknown_never_a_collapse_or_a_root() {
    let graph = graph(
        vec![
            root("s"),
            node("partial", NodeKind::Claim, Grounding::Partial),
            node("derived", NodeKind::Source, Grounding::Supported),
            claim("later"),
        ],
        vec![
            derive(&["s"], "partial"),
            derive(&["withheld parent"], "derived"),
            derive(&["derived"], "later"),
        ],
    );
    let retraction = preview(&graph, "s");
    assert_eq!(retraction.unknown, names(&["partial"]));
    assert_eq!(retraction.collapsing, Vec::<String>::new());
    assert_eq!(graph.standing("derived"), Some(Standing::Indeterminate));
    assert_eq!(graph.standing("later"), Some(Standing::Indeterminate));
    let upstream = graph.upstream("later").map(|up| up.roots);
    assert_eq!(upstream, Some(Vec::new()));
    assert!(!graph.is_truncated());
}

#[test]
fn ineligible_nodes_neither_stand_nor_transmit_support() {
    let graph = graph(
        vec![
            root("s"),
            ineligible(claim("withdrawn")),
            node("summary", NodeKind::Summary, Grounding::Supported),
            ineligible(root("retired")),
            claim("on retired"),
        ],
        vec![
            derive(&["s"], "withdrawn"),
            derive(&["withdrawn"], "summary"),
            derive(&["retired"], "on retired"),
        ],
    );
    assert_eq!(graph.standing("withdrawn"), Some(Standing::Ineligible));
    assert_eq!(graph.standing("retired"), Some(Standing::Ineligible));
    assert_eq!(graph.standing("summary"), Some(Standing::Unsupported));
    let retraction = preview(&graph, "s");
    assert_eq!(retraction.collapsing, Vec::<String>::new());
    assert_eq!(retraction.ungrounded, names(&["summary", "withdrawn"]));
}

#[test]
fn upstream_lists_the_ancestors_their_roots_and_only_their_supports() {
    let graph = graph(
        vec![
            root("s1"),
            root("s2"),
            claim("c1"),
            node("summary", NodeKind::Summary, Grounding::Supported),
            node("after", NodeKind::Claim, Grounding::Supported),
        ],
        vec![
            support(&["s1"], "c1", EdgeKind::IndependentRoot),
            derive(&["c1", "s2"], "summary"),
            derive(&["summary"], "after"),
        ],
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
    assert_eq!(upstream.map(|u| u.supports.len()), Some(2));
    assert_eq!(graph.upstream("absent"), None);
    assert_eq!(graph.retract_preview("absent"), None);
}

#[test]
fn self_support_is_dropped_and_bounds_leave_conclusions_unknown() {
    let looped = graph(vec![root("s"), claim("c")], vec![derive(&["c", "s"], "c")]);
    assert!(looped.supports().is_empty());
    assert_eq!(looped.standing("c"), Some(Standing::Unsupported));
    let nodes_cut = Graph::new(
        vec![
            root("a"),
            root("b"),
            node("a", NodeKind::Claim, Grounding::Supported),
            claim("c"),
        ],
        Vec::new(),
        Limits {
            nodes: 2,
            supports: 8,
        },
    );
    assert_eq!(nodes_cut.node_count(), 2);
    assert_eq!(nodes_cut.node("a").map(|n| n.kind), Some(NodeKind::Source));
    assert!(nodes_cut.is_truncated());
    let supports_cut = Graph::new(
        vec![root("s1"), root("s2"), claim("c")],
        vec![derive(&["s1"], "c"), derive(&["s2"], "c")],
        Limits {
            nodes: 8,
            supports: 1,
        },
    );
    assert_eq!(supports_cut.supports().len(), 1);
    assert!(supports_cut.is_truncated());
    let retraction = preview(&supports_cut, "s1");
    assert_eq!(retraction.unknown, names(&["c"]));
    assert_eq!(retraction.collapsing, Vec::<String>::new());
}

fn random_node(random: &mut Lcg, index: u32) -> Node {
    let kinds = [
        NodeKind::Source,
        NodeKind::Evidence,
        NodeKind::Claim,
        NodeKind::Decision,
        NodeKind::Summary,
    ];
    let groundings = [
        Grounding::Root,
        Grounding::Supported,
        Grounding::Supported,
        Grounding::Partial,
        Grounding::Detached,
    ];
    let mut node = node(
        &format!("n{index}"),
        kinds[random.index(kinds.len())],
        groundings[random.index(groundings.len())],
    );
    node.eligible = random.below(8) != 0;
    node
}

fn random_graph(random: &mut Lcg) -> Graph {
    let size = 1 + random.below(9);
    let edge_kinds = [
        EdgeKind::IndependentRoot,
        EdgeKind::DerivedFrom,
        EdgeKind::CorroboratedBy,
    ];
    let nodes = (0..size).map(|index| random_node(random, index)).collect();
    let supports = (0..random.below(size * 2 + 1))
        .map(|_| {
            let premises = (0..1 + random.below(3))
                .map(|_| format!("n{}", random.below(size + 1)))
                .collect();
            Support {
                premises,
                conclusion: format!("n{}", random.below(size)),
                kind: edge_kinds[random.index(edge_kinds.len())],
            }
        })
        .collect();
    Graph::new(nodes, supports, Limits::default())
}

/// Least fixed point by repeated relaxation over the kept supports.
fn oracle_stands(graph: &Graph, removed: &str, is_possible: bool) -> Vec<String> {
    let alive = |id: &str| id != removed && graph.node(id).is_some_and(|node| node.eligible);
    let mut stood: Vec<String> = graph
        .nodes()
        .filter(|node| alive(&node.id))
        .filter(|node| match node.grounding {
            Grounding::Root | Grounding::Detached => true,
            Grounding::Partial => is_possible,
            Grounding::Supported => false,
        })
        .map(|node| node.id.clone())
        .collect();
    loop {
        let before = stood.len();
        for support in graph.supports() {
            let is_complete = support.premises.iter().all(|p| stood.contains(p));
            if is_complete && alive(&support.conclusion) && !stood.contains(&support.conclusion) {
                stood.push(support.conclusion.clone());
            }
        }
        if stood.len() == before {
            return stood;
        }
    }
}

/// Nodes reached from `from` through supports, following `through`.
fn oracle_reach(graph: &Graph, from: &str, forward: bool, through: &[String]) -> Vec<String> {
    let mut reached = vec![from.to_owned()];
    loop {
        let before = reached.len();
        for support in graph.supports() {
            if forward {
                if support.premises.iter().any(|p| reached.contains(p))
                    && !reached.contains(&support.conclusion)
                {
                    reached.push(support.conclusion.clone());
                }
            } else if reached.contains(&support.conclusion)
                && support.premises.iter().all(|p| through.contains(p))
            {
                for premise in &support.premises {
                    if !reached.contains(premise) {
                        reached.push(premise.clone());
                    }
                }
            }
        }
        if reached.len() == before {
            return reached;
        }
    }
}

fn check_against_oracle(graph: &Graph, target: &str) {
    let retraction = preview(graph, target);
    let stood = oracle_stands(graph, "", false);
    let may_have = oracle_stands(graph, "", true);
    let stands = oracle_stands(graph, target, false);
    let may_stand = oracle_stands(graph, target, true);
    let mut downstream = oracle_reach(graph, target, true, &[]);
    downstream.retain(|id| id != target);
    downstream.sort();
    for id in &downstream {
        let fate = if !may_have.contains(id) {
            "ungrounded"
        } else if stands.contains(id) {
            "surviving"
        } else if stood.contains(id) && !may_stand.contains(id) {
            "collapsing"
        } else {
            "unknown"
        };
        let listed = match fate {
            "ungrounded" => retraction.ungrounded.contains(id),
            "collapsing" => retraction.collapsing.contains(id),
            "unknown" => retraction.unknown.contains(id),
            _ => retraction.surviving.iter().any(|s| &s.id == id),
        };
        assert!(listed, "{id} should be {fate} after retracting {target}");
    }
    let listed = retraction.collapsing.len()
        + retraction.surviving.len()
        + retraction.unknown.len()
        + retraction.ungrounded.len();
    assert_eq!(listed, downstream.len());
    for survivor in &retraction.surviving {
        let mut roots: Vec<String> = oracle_reach(graph, &survivor.id, false, &stands)
            .into_iter()
            .filter(|id| id != &survivor.id && stands.contains(id))
            .filter(|id| graph.node(id).map(|n| n.grounding) == Some(Grounding::Root))
            .collect();
        roots.sort();
        assert_eq!(survivor.roots, roots);
    }
}

#[test]
fn random_retractions_match_a_brute_force_fixed_point_oracle() {
    let mut random = Lcg(2026);
    for _ in 0..400 {
        let graph = random_graph(&mut random);
        let before = graph.clone();
        let ids: Vec<String> = graph.nodes().map(|node| node.id.clone()).collect();
        for target in &ids {
            assert_eq!(graph.retract_preview(target), graph.retract_preview(target));
            check_against_oracle(&graph, target);
        }
        for id in &ids {
            let stands = oracle_stands(&graph, "", false).contains(id);
            let standing = graph.standing(id).map(Standing::is_standing);
            assert_eq!(standing, Some(stands), "{id}");
        }
        assert_eq!(graph, before);
    }
}
