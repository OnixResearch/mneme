//! Bitemporal timeline stepping and support-graph retraction semantics.

use mneme_notes::direction::epistemics::support::*;
use mneme_notes::direction::epistemics::timeline::*;

fn stop(ordinal: u32) -> Stop {
    Stop {
        revision: format!("rev-{ordinal:03}"),
        ordinal: u64::from(ordinal),
        recorded_at: i64::from(ordinal).saturating_mul(1_000),
        counts: None,
    }
}

fn five() -> Cursor {
    Cursor::new((0..5).rev().map(stop).collect())
}

#[test]
fn a_new_timeline_is_ordered_deduplicated_and_live() {
    let mut stops: Vec<Stop> = [3, 1, 2, 1].into_iter().map(stop).collect();
    stops[0].counts = Some(Counts {
        sources: 0,
        claims: 2,
        decisions: 0,
        summaries: 0,
    });
    let timeline = Cursor::new(stops);
    let ordinals: Vec<u64> = timeline.stops().iter().map(|stop| stop.ordinal).collect();
    assert_eq!(ordinals, vec![1, 2, 3]);
    assert!(timeline.is_live());
    assert_eq!(timeline.selected(), None);
    assert_eq!(timeline.newest().map(|stop| stop.ordinal), Some(3));
    assert_eq!(timeline.recorded_revision(), None);
}

#[test]
fn live_is_not_the_newest_stop_and_earlier_from_live_reads_it() {
    let newest = five().step_earlier();
    assert_eq!(newest.recorded_index(), Some(4));
    assert_eq!(newest.recorded_revision(), Some("rev-004"));
    assert!(!newest.is_live());
    let exact = five().jump_to_index(4);
    assert_eq!(exact.recorded_revision(), Some("rev-004"));
    assert!(exact.clone().step_later().is_live());
    assert_eq!(exact.step_earlier().recorded_index(), Some(3));
}

#[test]
fn stepping_earlier_clamps_at_the_oldest_stop_and_later_returns_live() {
    let oldest = (0..10).fold(five(), |timeline, _| timeline.step_earlier());
    assert_eq!(oldest.recorded_index(), Some(0));
    let back = (0..4).fold(oldest, |timeline, _| timeline.step_later());
    assert_eq!(back.recorded_index(), Some(4));
    let live = back.step_later();
    assert!(live.is_live());
    assert!(live.clone().step_later().is_live());
    assert_eq!(live.selected(), None);
}

#[test]
fn jumping_clamps_to_the_newest_exact_stop() {
    assert_eq!(five().jump_to_index(2).recorded_index(), Some(2));
    assert_eq!(five().jump_to_index(u32::MAX).recorded_index(), Some(4));
    assert!(five().jump_to_index(1).jump_to_live().is_live());
}

#[test]
fn jumping_to_a_revision_finds_its_exact_stop_or_returns_live() {
    let found = five().jump_to_revision("rev-001");
    assert_eq!(found.recorded_index(), Some(1));
    assert_eq!(found.recorded_revision(), Some("rev-001"));
    let newest = found.clone().jump_to_revision("rev-004");
    assert_eq!(newest.recorded_index(), Some(4));
    assert!(found.jump_to_revision("rev-999").is_live());
}

#[test]
fn an_empty_timeline_never_leaves_live_and_a_single_stop_is_exact() {
    let empty = Cursor::new(Vec::new())
        .step_earlier()
        .jump_to_index(0)
        .step_later();
    assert!(empty.is_live());
    assert_eq!(empty.selected(), None);
    let single = Cursor::new(vec![stop(7)]).step_earlier();
    assert_eq!(single.selected().map(|stop| stop.ordinal), Some(7));
    assert!(single.step_later().is_live());
}

#[test]
fn the_valid_time_cursor_is_independent_and_clear_scrub_resets_both() {
    let filtered = five().step_earlier().set_valid_time_filter(Some(42));
    assert_eq!(filtered.valid_time(), Some(42));
    assert_eq!(filtered.recorded_index(), Some(4));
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
    let now_newest = scrubbed.reload((0..2).map(stop).collect());
    assert_eq!(now_newest.recorded_revision(), Some("rev-001"));
}

#[test]
fn a_timeline_keeps_only_the_newest_stops() {
    let total = MAX_STOPS.saturating_add(10);
    let timeline = Cursor::new((0..total).map(stop).collect());
    assert_eq!(timeline.stop_count(), MAX_STOPS);
    assert_eq!(timeline.stops().first().map(|stop| stop.ordinal), Some(10));
    assert_eq!(
        timeline.newest().map(|stop| stop.ordinal),
        Some(u64::from(total.saturating_sub(1)))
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
        self.0.wrapping_shr(33)
    }

    /// A value in `0..bound`, or zero for an empty bound.
    fn below(&mut self, bound: u32) -> u32 {
        self.next()
            .checked_rem(u64::from(bound))
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or_default()
    }
}

#[test]
fn random_scrubbing_keeps_the_cursor_inside_the_timeline() {
    let mut random = Lcg(17);
    for _ in 0..300 {
        let count = random.below(8);
        let mut timeline = Cursor::new((0..count).map(stop).collect());
        for _ in 0..20 {
            timeline = match random.below(5) {
                0 => timeline.step_earlier(),
                1 => timeline.step_later(),
                2 => timeline.jump_to_index(random.below(12)),
                3 => timeline.jump_to_live(),
                _ => timeline.clear_scrub(),
            };
            if let Some(index) = timeline.recorded_index() {
                assert!(index < timeline.stop_count());
                let round_trip = timeline.clone().step_later().step_earlier();
                assert_eq!(round_trip.recorded_index(), Some(index));
            }
            assert_eq!(timeline.selected().is_some(), !timeline.is_live());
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
        observation: None,
    }
}

fn root(id: &str) -> Node {
    node(id, NodeKind::Source, Grounding::Root)
}

/// A root that observes the content both `p` and `q` hold.
fn pin(id: &str) -> Node {
    Node {
        observation: Some("content:same".to_owned()),
        ..root(id)
    }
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

fn support(premises: &[&str], conclusion: &str, kind: EdgeKind) -> Justification {
    Justification {
        premises: names(premises),
        requires: Vec::new(),
        conclusion: conclusion.to_owned(),
        kind,
    }
}

fn derive(premises: &[&str], conclusion: &str) -> Justification {
    support(premises, conclusion, EdgeKind::DerivedFrom)
}

fn names(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn survivor(id: &str, roots: &[&str]) -> Survivor {
    Survivor {
        id: id.to_owned(),
        roots: names(roots),
        observations: names(roots),
    }
}

fn graph(nodes: Vec<Node>, justifications: Vec<Justification>) -> Graph {
    Graph::new(nodes, justifications, Limits::STANDARD)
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

fn roots_of(graph: &Graph, id: &str) -> Option<Vec<String>> {
    graph.upstream(id).map(|upstream| upstream.roots)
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
fn an_incomplete_conjunction_credits_none_of_its_premises() {
    let broken = graph(
        vec![root("a"), ineligible(root("b")), claim("c")],
        vec![derive(&["a", "b"], "c")],
    );
    assert_eq!(roots_of(&broken, "c"), Some(Vec::new()));
    let structural = broken
        .upstream("c")
        .map(|upstream| upstream.nodes.into_iter().map(|(id, _)| id).collect());
    assert_eq!(structural, Some(names(&["a", "b", "c"])));
    assert_eq!(broken.standing("c"), Some(Standing::Unsupported));
    let whole = graph(
        vec![root("a"), root("b"), claim("c")],
        vec![derive(&["a", "b"], "c")],
    );
    assert_eq!(roots_of(&whole, "c"), Some(names(&["a", "b"])));
}

/// An excerpt `e` cut from source `s` that restates ancestor `a`, cited by
/// claim `c`.
fn restating_excerpt() -> Graph {
    let observed = |id: &str| Node {
        observation: Some(format!("content:{id}")),
        ..root(id)
    };
    let excerpt = graph(
        vec![
            observed("a"),
            observed("s"),
            node("e", NodeKind::Evidence, Grounding::Supported),
            claim("c"),
        ],
        vec![
            Justification {
                premises: names(&["a"]),
                requires: names(&["s"]),
                conclusion: "e".to_owned(),
                kind: EdgeKind::DerivedFrom,
            },
            support(&["e"], "c", EdgeKind::CorroboratedBy),
        ],
    );
    assert_eq!(excerpt.node_count(), 4);
    assert_eq!(excerpt.justifications().len(), 2);
    excerpt
}

#[test]
fn an_excerpt_needs_its_own_source_but_is_credited_only_with_its_ancestry() {
    let graph = restating_excerpt();
    assert_eq!(roots_of(&graph, "c"), Some(names(&["a"])));
    let observations = graph.upstream("c").map(|upstream| upstream.observations);
    assert_eq!(observations, Some(names(&["content:a"])));
    assert_eq!(preview(&graph, "s").collapsing, names(&["c", "e"]));
    assert_eq!(preview(&graph, "a").collapsing, names(&["c", "e"]));
}

/// Two pins `p` and `q` of one content, each cited by its own excerpt of
/// claim `c`, given in `order`; `withdrawn` is the pin that is withdrawn.
fn equal_content_pins(withdrawn: &str, order: [&str; 2]) -> Graph {
    let pinned = |id: &str| {
        if id == withdrawn {
            ineligible(pin(id))
        } else {
            pin(id)
        }
    };
    let mut nodes: Vec<Node> = order.into_iter().map(pinned).collect();
    nodes.extend([
        node("ep", NodeKind::Evidence, Grounding::Supported),
        node("eq", NodeKind::Evidence, Grounding::Supported),
        claim("c"),
    ]);
    let justifications = vec![
        support(&["p"], "ep", EdgeKind::IndependentRoot),
        support(&["q"], "eq", EdgeKind::IndependentRoot),
        support(&["ep"], "c", EdgeKind::CorroboratedBy),
        support(&["eq"], "c", EdgeKind::CorroboratedBy),
    ];
    let pins = graph(nodes, justifications);
    assert_eq!(pins.node_count(), 5);
    assert_eq!(pins.justifications().len(), 4);
    pins
}

#[test]
fn equal_content_pins_keep_their_own_eligibility_in_either_order() {
    for (withdrawn, kept) in [("p", "q"), ("q", "p")] {
        for order in [["p", "q"], ["q", "p"]] {
            let graph = equal_content_pins(withdrawn, order);
            assert_eq!(graph.standing(withdrawn), Some(Standing::Ineligible));
            assert_eq!(graph.standing(kept), Some(Standing::IndependentRoot));
            assert_eq!(roots_of(&graph, "c"), Some(names(&[kept])));
            let retraction = preview(&graph, withdrawn);
            assert_eq!(retraction.collapsing, Vec::<String>::new());
            let kept_excerpt = format!("e{kept}");
            assert_eq!(
                preview(&graph, kept).collapsing,
                vec!["c".to_owned(), kept_excerpt]
            );
        }
    }
}

#[test]
fn equal_content_roots_are_one_credited_observation() {
    let graph = equal_content_pins("none", ["p", "q"]);
    let upstream = graph.upstream("c");
    assert_eq!(
        upstream.as_ref().map(|up| up.roots.clone()),
        Some(names(&["p", "q"]))
    );
    assert_eq!(
        upstream.map(|up| up.observations),
        Some(names(&["content:same"]))
    );
    let retraction = preview(&graph, "p");
    let kept = retraction
        .surviving
        .iter()
        .find(|survivor| survivor.id == "c");
    assert_eq!(kept.map(|survivor| survivor.observations.len()), Some(1));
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
    assert_eq!(roots_of(&graph, "later"), Some(Vec::new()));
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
fn a_node_that_does_not_stand_is_credited_with_no_root() {
    let graph = graph(
        vec![
            root("a"),
            ineligible(node("e", NodeKind::Evidence, Grounding::Supported)),
            claim("c"),
        ],
        vec![
            support(&["a"], "e", EdgeKind::IndependentRoot),
            support(&["e"], "c", EdgeKind::CorroboratedBy),
        ],
    );
    assert_eq!(graph.standing("e"), Some(Standing::Ineligible));
    assert_eq!(roots_of(&graph, "e"), Some(Vec::new()));
    assert_eq!(roots_of(&graph, "c"), Some(Vec::new()));
    let ancestry: Vec<String> = graph
        .upstream("e")
        .map(|upstream| upstream.nodes.into_iter().map(|(id, _)| id).collect())
        .unwrap_or_default();
    assert_eq!(ancestry, names(&["a", "e"]), "the structural walk is kept");
}

#[test]
fn an_observation_needs_its_requirements_and_is_credited_as_its_own_root() {
    let required = Justification {
        premises: Vec::new(),
        requires: names(&["related"]),
        conclusion: "episode".to_owned(),
        kind: EdgeKind::CorroboratedBy,
    };
    let nodes = vec![
        root("related"),
        node("episode", NodeKind::Episode, Grounding::Observation),
        claim("c"),
    ];
    let justifications = vec![required, support(&["episode"], "c", EdgeKind::DerivedFrom)];
    let standing = graph(nodes.clone(), justifications.clone());
    assert_eq!(
        standing.standing("episode"),
        Some(Standing::IndependentRoot)
    );
    assert_eq!(roots_of(&standing, "c"), Some(names(&["episode"])));
    assert_eq!(roots_of(&standing, "episode"), Some(Vec::new()));
    let without: Vec<Node> = nodes
        .into_iter()
        .map(|node| match node.id.as_str() {
            "related" => ineligible(node),
            _ => node,
        })
        .collect();
    let fallen = graph(without, justifications);
    assert_eq!(fallen.standing("episode"), Some(Standing::Unsupported));
    assert_eq!(roots_of(&fallen, "c"), Some(Vec::new()));
}

#[test]
fn upstream_lists_the_ancestors_their_roots_and_only_their_justifications() {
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
    assert_eq!(upstream.map(|u| u.justifications.len()), Some(2));
    assert_eq!(graph.upstream("absent"), None);
    assert_eq!(graph.retract_preview("absent"), None);
}

#[test]
fn self_support_is_dropped_and_bounds_leave_conclusions_unknown() {
    let looped = graph(vec![root("s"), claim("c")], vec![derive(&["c", "s"], "c")]);
    assert!(looped.justifications().is_empty());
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
            ..Limits::STANDARD
        },
    );
    assert_eq!(nodes_cut.node_count(), 2);
    assert_eq!(nodes_cut.node("a").map(|n| n.kind), Some(NodeKind::Source));
    assert!(nodes_cut.is_truncated());
    let cut = Graph::new(
        vec![root("s1"), root("s2"), claim("c")],
        vec![derive(&["s1"], "c"), derive(&["s2"], "c")],
        Limits {
            justifications: 1,
            ..Limits::STANDARD
        },
    );
    assert_eq!(cut.justifications().len(), 1);
    assert!(cut.is_truncated());
    let retraction = preview(&cut, "s1");
    assert_eq!(retraction.unknown, names(&["c"]));
    assert_eq!(retraction.collapsing, Vec::<String>::new());
}

#[test]
fn a_justification_wider_than_the_dependency_bound_is_cut_not_expanded() {
    let wide = Graph::new(
        vec![root("a"), root("b"), root("d"), claim("c")],
        vec![derive(&["a", "b", "d"], "c"), derive(&["a"], "c")],
        Limits {
            dependencies: 2,
            ..Limits::STANDARD
        },
    );
    assert!(wide.is_truncated());
    assert_eq!(wide.justifications().len(), 1);
    assert_eq!(preview(&wide, "a").unknown, names(&["c"]));
    assert_eq!(
        wide.node("c").map(|n| n.grounding),
        Some(Grounding::Partial)
    );
}

fn random_kind(random: &mut Lcg) -> NodeKind {
    match random.below(6) {
        0 => NodeKind::Source,
        1 => NodeKind::Evidence,
        2 => NodeKind::Claim,
        3 => NodeKind::Decision,
        4 => NodeKind::Episode,
        _ => NodeKind::Summary,
    }
}

fn random_grounding(random: &mut Lcg) -> Grounding {
    match random.below(6) {
        0 => Grounding::Root,
        1 | 2 => Grounding::Supported,
        3 => Grounding::Partial,
        4 => Grounding::Observation,
        _ => Grounding::Detached,
    }
}

fn random_node(random: &mut Lcg, index: u32) -> Node {
    let kind = random_kind(random);
    let grounding = random_grounding(random);
    Node {
        eligible: random.below(8) != 0,
        observation: Some(format!("o{}", random.below(4))),
        ..node(&format!("n{index}"), kind, grounding)
    }
}

fn random_ids(random: &mut Lcg, nodes: u32, widths: std::ops::Range<u32>) -> Vec<String> {
    (0..random.below(widths.end))
        .map(|_| format!("n{}", random.below(nodes.saturating_add(1))))
        .collect()
}

fn random_edge_kind(random: &mut Lcg) -> EdgeKind {
    match random.below(3) {
        0 => EdgeKind::IndependentRoot,
        1 => EdgeKind::DerivedFrom,
        _ => EdgeKind::CorroboratedBy,
    }
}

fn random_graph(random: &mut Lcg) -> Graph {
    let nodes = random.below(9).saturating_add(1);
    let members = (0..nodes).map(|index| random_node(random, index)).collect();
    let edges = random.below(nodes.saturating_mul(2).saturating_add(1));
    let justifications = (0..edges)
        .map(|_| Justification {
            premises: random_ids(random, nodes, 0..4),
            requires: random_ids(random, nodes, 0..2),
            conclusion: format!("n{}", random.below(nodes)),
            kind: random_edge_kind(random),
        })
        .collect();
    Graph::new(members, justifications, Limits::STANDARD)
}

/// Every dependency of a kept justification.
fn needs(justification: &Justification) -> Vec<String> {
    justification
        .premises
        .iter()
        .chain(&justification.requires)
        .cloned()
        .collect()
}

/// Which groundings a fixed point starts from.
#[derive(Clone, Copy)]
enum Seed {
    Shown,
    Possible,
}

/// The eligible nodes, other than `removed`, a fixed point starts from.
fn oracle_seeds(graph: &Graph, removed: &str, seed: Seed) -> Vec<String> {
    let seeds = |grounding: Grounding| match grounding {
        Grounding::Root | Grounding::Detached => true,
        Grounding::Partial => matches!(seed, Seed::Possible),
        Grounding::Observation | Grounding::Supported => false,
    };
    graph
        .nodes()
        .filter(|node| node.id != removed && node.eligible && seeds(node.grounding))
        .map(|node| node.id.clone())
        .collect()
}

/// Least fixed point by repeated relaxation over the kept justifications.
fn oracle_stands(graph: &Graph, removed: &str, seed: Seed) -> Vec<String> {
    let alive = |id: &str| id != removed && graph.node(id).is_some_and(|node| node.eligible);
    let mut stood = oracle_seeds(graph, removed, seed);
    loop {
        let grown: Vec<String> = graph
            .justifications()
            .iter()
            .filter(|j| needs(j).iter().all(|p| stood.contains(p)))
            .map(|j| j.conclusion.clone())
            .filter(|id| alive(id) && !stood.contains(id))
            .collect();
        if grown.is_empty() {
            return stood;
        }
        stood.extend(grown);
    }
}

/// Every conclusion reached forward from `from`.
fn oracle_downstream(graph: &Graph, from: &str) -> Vec<String> {
    let mut reached = vec![from.to_owned()];
    loop {
        let grown: Vec<String> = graph
            .justifications()
            .iter()
            .filter(|j| needs(j).iter().any(|p| reached.contains(p)))
            .map(|j| j.conclusion.clone())
            .filter(|id| !reached.contains(id))
            .collect();
        if grown.is_empty() {
            reached.retain(|id| id != from);
            reached.sort();
            reached.dedup();
            return reached;
        }
        reached.extend(grown);
    }
}

/// Roots credited to `id` through premises of justifications complete in
/// `stands` whose conclusion stands too.
fn oracle_roots(graph: &Graph, id: &str, stands: &[String]) -> Vec<String> {
    let mut reached = vec![id.to_owned()];
    loop {
        let grown: Vec<String> = graph
            .justifications()
            .iter()
            .filter(|j| reached.contains(&j.conclusion))
            .filter(|j| stands.contains(&j.conclusion))
            .filter(|j| needs(j).iter().all(|p| stands.contains(p)))
            .flat_map(|j| j.premises.clone())
            .filter(|p| !reached.contains(p))
            .collect();
        if grown.is_empty() {
            return standing_roots(graph, reached, id, stands);
        }
        reached.extend(grown);
    }
}

/// The standing roots among `reached`, other than `id`, ordered.
fn standing_roots(graph: &Graph, reached: Vec<String>, id: &str, stands: &[String]) -> Vec<String> {
    let is_root = |member: &String| {
        graph
            .node(member)
            .is_some_and(|n| matches!(n.grounding, Grounding::Root | Grounding::Observation))
    };
    let mut roots: Vec<String> = reached
        .into_iter()
        .filter(|member| member != id && stands.contains(member))
        .filter(is_root)
        .collect();
    roots.sort();
    roots.dedup();
    roots
}

/// Standing before and after one retraction, by brute force.
struct Fates {
    stood: Vec<String>,
    may_have: Vec<String>,
    stands: Vec<String>,
    may_stand: Vec<String>,
}

impl Fates {
    fn of(graph: &Graph, target: &str) -> Self {
        Fates {
            stood: oracle_stands(graph, "", Seed::Shown),
            may_have: oracle_stands(graph, "", Seed::Possible),
            stands: oracle_stands(graph, target, Seed::Shown),
            may_stand: oracle_stands(graph, target, Seed::Possible),
        }
    }

    /// The list the oracle files `id` under.
    fn expected(&self, id: &str) -> &'static str {
        let is_in = |list: &[String]| list.iter().any(|member| member == id);
        if !is_in(&self.may_have) {
            "ungrounded"
        } else if is_in(&self.stands) {
            "surviving"
        } else if is_in(&self.stood) && !is_in(&self.may_stand) {
            "collapsing"
        } else {
            "unknown"
        }
    }
}

/// The list a retraction files `id` under.
fn listed_as(retraction: &Retraction, id: &str) -> Option<&'static str> {
    let is_in = |list: &[String]| list.iter().any(|member| member == id);
    [
        ("ungrounded", is_in(&retraction.ungrounded)),
        ("collapsing", is_in(&retraction.collapsing)),
        ("unknown", is_in(&retraction.unknown)),
        (
            "surviving",
            retraction
                .surviving
                .iter()
                .any(|survivor| survivor.id == id),
        ),
    ]
    .into_iter()
    .find(|(_, is_listed)| *is_listed)
    .map(|(fate, _)| fate)
}

fn check_against_oracle(graph: &Graph, target: &str) {
    let retraction = preview(graph, target);
    let downstream = oracle_downstream(graph, target);
    let fates = Fates::of(graph, target);
    for id in &downstream {
        assert_eq!(
            listed_as(&retraction, id),
            Some(fates.expected(id)),
            "{id} after retracting {target}"
        );
    }
    let listed = [
        retraction.collapsing.len(),
        retraction.surviving.len(),
        retraction.unknown.len(),
        retraction.ungrounded.len(),
    ];
    assert_eq!(listed.iter().sum::<usize>(), downstream.len());
    for survivor in &retraction.surviving {
        assert_eq!(
            survivor.roots,
            oracle_roots(graph, &survivor.id, &fates.stands)
        );
    }
}

#[test]
fn random_retractions_match_a_brute_force_fixed_point_oracle() {
    let mut random = Lcg(2026);
    for _ in 0..400 {
        let graph = random_graph(&mut random);
        let before = graph.clone();
        let ids: Vec<String> = graph.nodes().map(|node| node.id.clone()).collect();
        let stood = oracle_stands(&graph, "", Seed::Shown);
        for target in &ids {
            assert_eq!(graph.retract_preview(target), graph.retract_preview(target));
            check_against_oracle(&graph, target);
            let is_standing = stood.contains(target);
            assert_eq!(
                graph.standing(target).map(Standing::is_standing),
                Some(is_standing),
                "{target}"
            );
            let roots = graph.upstream(target).map(|upstream| upstream.roots);
            assert_eq!(
                roots,
                Some(oracle_roots(&graph, target, &stood)),
                "{target}"
            );
        }
        assert_eq!(graph, before);
    }
}
