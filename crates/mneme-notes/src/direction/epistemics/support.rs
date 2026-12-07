//! Bounded support hypergraph with upstream corroboration and counterfactual
//! retraction.
//!
//! A [`Support`] is one conjunctive justification: its conclusion stands
//! through it only while **every** premise stands, the way a derivation holds
//! only on all of its premises. A conclusion with several supports stands
//! while at least one of them is complete. This is the retention engine's
//! grounding model (`mneme-retention` registers each premise set as one
//! hyperedge): another premise of the same derivation never saves a
//! conclusion, an alternative complete derivation does.
//!
//! Grounding is declared by the caller, never inferred from what is left of
//! the graph: a node is an independent root only when the caller says it is
//! an original observation ([`Grounding::Root`]). A node whose support could
//! not be disclosed, or was cut by a bound, is [`Grounding::Partial`]: it may
//! stand on support the graph cannot show, so the graph never reports that
//! it collapses. An ineligible node (withdrawn, unaccepted, incomplete) is
//! shown but neither stands nor supports anything.
//!
//! Standing is the least fixed point from the roots, so circular support never
//! props a node up: a cycle no root reaches stands on nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Default bound on nodes one graph holds.
const MAX_NODES: u32 = 512;
/// Default bound on supports one graph holds.
const MAX_SUPPORTS: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeKind {
    Source,
    Evidence,
    Claim,
    Decision,
    Summary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKind {
    /// The premise is an original observation of the conclusion.
    IndependentRoot,
    /// The conclusion was produced from the premises.
    DerivedFrom,
    /// The premise corroborates the conclusion without being original.
    CorroboratedBy,
}

/// How a node may stand, as the caller declared it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grounding {
    /// An original observation: it attests on its own.
    Root,
    /// It stands only through a complete listed support.
    Supported,
    /// Some of its support was not disclosed or was cut by a bound: it may
    /// stand on support this graph cannot show.
    Partial,
    /// Recorded outside support (a decision): retraction never collapses it.
    Detached,
}

/// How a node stands in the graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    IndependentRoot,
    DerivedSummary,
    Corroborated,
    /// A record that stands outside support, such as a decision.
    Recorded,
    /// No complete support reaches it.
    Unsupported,
    /// Whether it stands depends on support the graph cannot show.
    Indeterminate,
    /// Withdrawn, unaccepted or incomplete: shown, never supporting.
    Ineligible,
}

impl Standing {
    /// Whether the node stands on what the graph shows.
    pub fn is_standing(self) -> bool {
        matches!(
            self,
            Standing::IndependentRoot
                | Standing::DerivedSummary
                | Standing::Corroborated
                | Standing::Recorded
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
    pub grounding: Grounding,
    /// Whether the node may stand and support others at all.
    pub eligible: bool,
}

/// One conjunctive support: `conclusion` stands through it only while every
/// premise stands.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Support {
    pub premises: Vec<String>,
    pub conclusion: String,
    pub kind: EdgeKind,
}

/// Bounds a graph is built under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub nodes: u32,
    pub supports: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            nodes: MAX_NODES,
            supports: MAX_SUPPORTS,
        }
    }
}

/// The upstream corroboration of one node: every node one of its supports
/// rests on, transitively, with the supports among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub target: String,
    /// The target and its ancestors, ordered by id, with their standing.
    pub nodes: Vec<(String, Standing)>,
    pub supports: Vec<Support>,
    /// Ancestors that stand as independent roots, ordered by id.
    pub roots: Vec<String>,
}

/// A downstream conclusion that keeps standing, and the roots it keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survivor {
    pub id: String,
    pub roots: Vec<String>,
}

/// The counterfactual effect of retracting one node, without retracting it.
/// Every downstream node is in exactly one list, each ordered by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retraction {
    pub target: String,
    /// Stood before, and provably no complete support is left.
    pub collapsing: Vec<String>,
    /// Still stands on a complete support, with the roots it keeps.
    pub surviving: Vec<Survivor>,
    /// Whether it still stands depends on support the graph cannot show.
    pub unknown: Vec<String>,
    /// Did not stand before the retraction, so it cannot collapse.
    pub ungrounded: Vec<String>,
}

/// A bounded, validated support graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    nodes: BTreeMap<String, Node>,
    /// Kept supports, ordered.
    supports: Vec<Support>,
    /// Indices into `supports` concluding each node.
    into: BTreeMap<String, Vec<usize>>,
    /// Indices into `supports` each node is a premise of.
    from: BTreeMap<String, Vec<usize>>,
    /// Nodes standing on what the graph shows.
    stands: BTreeSet<String>,
    /// Nodes that may stand once undisclosed support is counted.
    may_stand: BTreeSet<String>,
    truncated: bool,
}

impl Graph {
    /// Build a graph from caller-disclosed nodes and supports.
    ///
    /// The first node of each id is kept, in input order, up to the node
    /// bound. Supports are taken in input order up to the support bound, with
    /// no pass over the whole input first. A support naming an absent
    /// conclusion is dropped; one naming an absent premise, or cut by the
    /// bound, is dropped and leaves its conclusion [`Grounding::Partial`],
    /// since a missing path is not proof that none exists. A support that
    /// rests on its own conclusion can never be complete and is dropped.
    pub fn new(nodes: Vec<Node>, supports: Vec<Support>, limits: Limits) -> Self {
        let (mut nodes, nodes_cut) = bounded_nodes(nodes, limits.nodes);
        let mut kept = BTreeSet::new();
        let mut count = 0_u32;
        let mut supports_cut = false;
        for support in supports {
            let support = normalized(support);
            if !nodes.contains_key(&support.conclusion)
                || support.premises.contains(&support.conclusion)
                || kept.contains(&support)
            {
                continue;
            }
            let is_complete = support.premises.iter().all(|id| nodes.contains_key(id));
            if !is_complete || count >= limits.supports {
                supports_cut |= is_complete;
                mark_partial(&mut nodes, &support.conclusion);
                continue;
            }
            count = count.saturating_add(1);
            kept.insert(support);
        }
        let mut graph = Graph {
            nodes,
            supports: kept.into_iter().collect(),
            truncated: nodes_cut || supports_cut,
            ..Graph::default()
        };
        graph.index();
        graph.stands = graph.fixpoint(None, Bound::Shown);
        graph.may_stand = graph.fixpoint(None, Bound::Possible);
        graph
    }

    /// Nodes ordered by id.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(id)
    }

    pub fn node_count(&self) -> u32 {
        self.nodes
            .values()
            .fold(0_u32, |count, _| count.saturating_add(1))
    }

    /// Whether a bound cut nodes or supports from the input.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// Supports ordered by premises, conclusion and kind.
    pub fn supports(&self) -> &[Support] {
        &self.supports
    }

    pub fn standing(&self, id: &str) -> Option<Standing> {
        let node = self.nodes.get(id)?;
        if !node.eligible {
            return Some(Standing::Ineligible);
        }
        if !self.stands.contains(id) {
            return Some(if self.may_stand.contains(id) {
                Standing::Indeterminate
            } else {
                Standing::Unsupported
            });
        }
        Some(match node.grounding {
            Grounding::Root => Standing::IndependentRoot,
            Grounding::Detached => Standing::Recorded,
            Grounding::Supported | Grounding::Partial if self.is_derived(node) => {
                Standing::DerivedSummary
            }
            Grounding::Supported | Grounding::Partial => Standing::Corroborated,
        })
    }

    /// The target and every node its supports rest on, with their supports.
    pub fn upstream(&self, target: &str) -> Option<Upstream> {
        self.nodes.get(target)?;
        let members = self.ancestry(target, |_| true);
        let nodes = members
            .iter()
            .filter_map(|id| Some((id.clone(), self.standing(id)?)))
            .collect::<Vec<_>>();
        let roots = members
            .iter()
            .filter(|id| id.as_str() != target)
            .filter(|id| self.standing(id) == Some(Standing::IndependentRoot))
            .cloned()
            .collect();
        let supports = self
            .supports
            .iter()
            .filter(|support| members.contains(&support.conclusion))
            .cloned()
            .collect();
        Some(Upstream {
            target: target.to_owned(),
            nodes,
            supports,
            roots,
        })
    }

    /// Partition everything downstream of `target` by whether it would still
    /// stand if `target` were retracted. The graph itself is not changed.
    pub fn retract_preview(&self, target: &str) -> Option<Retraction> {
        self.nodes.get(target)?;
        let stands_after = self.fixpoint(Some(target), Bound::Shown);
        let may_stand_after = self.fixpoint(Some(target), Bound::Possible);
        let mut retraction = Retraction {
            target: target.to_owned(),
            collapsing: Vec::new(),
            surviving: Vec::new(),
            unknown: Vec::new(),
            ungrounded: Vec::new(),
        };
        for id in self.downstream(target) {
            if !self.may_stand.contains(&id) {
                retraction.ungrounded.push(id);
            } else if stands_after.contains(&id) {
                let roots = self.kept_roots(&id, &stands_after);
                retraction.surviving.push(Survivor { id, roots });
            } else if self.stands.contains(&id) && !may_stand_after.contains(&id) {
                retraction.collapsing.push(id);
            } else {
                retraction.unknown.push(id);
            }
        }
        Some(retraction)
    }

    fn index(&mut self) {
        for (index, support) in self.supports.iter().enumerate() {
            self.into
                .entry(support.conclusion.clone())
                .or_default()
                .push(index);
            for premise in &support.premises {
                self.from.entry(premise.clone()).or_default().push(index);
            }
        }
    }

    /// The least fixed point of standing, with `removed` taken out.
    fn fixpoint(&self, removed: Option<&str>, bound: Bound) -> BTreeSet<String> {
        let can_stand =
            |id: &str| Some(id) != removed && self.nodes.get(id).is_some_and(|node| node.eligible);
        let mut missing: Vec<usize> = self.supports.iter().map(|s| s.premises.len()).collect();
        let mut stood = BTreeSet::new();
        let mut queue: VecDeque<String> = self
            .nodes
            .values()
            .filter(|node| can_stand(&node.id) && bound.seeds(node.grounding))
            .map(|node| node.id.clone())
            .collect();
        while let Some(id) = queue.pop_front() {
            if !stood.insert(id.clone()) {
                continue;
            }
            for index in self.from.get(&id).into_iter().flatten() {
                let Some(left) = missing.get_mut(*index) else {
                    continue;
                };
                *left = left.saturating_sub(1);
                let conclusion = self.supports.get(*index).map(|s| s.conclusion.as_str());
                if let Some(conclusion) = conclusion
                    && *left == 0
                    && can_stand(conclusion)
                    && !stood.contains(conclusion)
                {
                    queue.push_back(conclusion.to_owned());
                }
            }
        }
        stood
    }

    /// Every node some support reaches from `target`, without `target`.
    fn downstream(&self, target: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut queue = VecDeque::from([target.to_owned()]);
        while let Some(current) = queue.pop_front() {
            for index in self.from.get(&current).into_iter().flatten() {
                let Some(support) = self.supports.get(*index) else {
                    continue;
                };
                let next = &support.conclusion;
                if next != target && seen.insert(next.clone()) {
                    queue.push_back(next.clone());
                }
            }
        }
        seen
    }

    /// `target` and every node reached backwards through supports `keep`
    /// accepts.
    fn ancestry(&self, target: &str, keep: impl Fn(&Support) -> bool) -> BTreeSet<String> {
        let mut seen = BTreeSet::from([target.to_owned()]);
        let mut queue = VecDeque::from([target.to_owned()]);
        while let Some(current) = queue.pop_front() {
            for index in self.into.get(&current).into_iter().flatten() {
                let Some(support) = self.supports.get(*index).filter(|s| keep(s)) else {
                    continue;
                };
                for premise in &support.premises {
                    if seen.insert(premise.clone()) {
                        queue.push_back(premise.clone());
                    }
                }
            }
        }
        seen
    }

    /// The roots `id` still rests on through complete supports in `stood`.
    fn kept_roots(&self, id: &str, stood: &BTreeSet<String>) -> Vec<String> {
        let is_complete = |support: &Support| support.premises.iter().all(|p| stood.contains(p));
        self.ancestry(id, is_complete)
            .into_iter()
            .filter(|member| member != id && stood.contains(member))
            .filter(|member| {
                self.nodes
                    .get(member)
                    .is_some_and(|node| node.grounding == Grounding::Root)
            })
            .collect()
    }

    /// Whether a standing node is a summary or stands on a derivation.
    fn is_derived(&self, node: &Node) -> bool {
        node.kind == NodeKind::Summary
            || self
                .into
                .get(&node.id)
                .into_iter()
                .flatten()
                .filter_map(|index| self.supports.get(*index))
                .any(|support| {
                    support.kind == EdgeKind::DerivedFrom
                        && support.premises.iter().all(|p| self.stands.contains(p))
                })
    }
}

/// Which grounding a fixed point starts from.
#[derive(Clone, Copy)]
enum Bound {
    /// Only what the graph shows: roots and detached records.
    Shown,
    /// Also every node whose support was not fully disclosed.
    Possible,
}

impl Bound {
    fn seeds(self, grounding: Grounding) -> bool {
        match grounding {
            Grounding::Root | Grounding::Detached => true,
            Grounding::Partial => matches!(self, Bound::Possible),
            Grounding::Supported => false,
        }
    }
}

fn normalized(support: Support) -> Support {
    let premises = support
        .premises
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Support {
        premises,
        ..support
    }
}

/// A supported node that lost a support may still stand on it.
fn mark_partial(nodes: &mut BTreeMap<String, Node>, id: &str) {
    if let Some(node) = nodes.get_mut(id)
        && node.grounding == Grounding::Supported
    {
        node.grounding = Grounding::Partial;
    }
}

fn bounded_nodes(nodes: Vec<Node>, limit: u32) -> (BTreeMap<String, Node>, bool) {
    let mut kept = BTreeMap::new();
    let mut count = 0_u32;
    for node in nodes {
        if kept.contains_key(&node.id) {
            continue;
        }
        if count >= limit {
            return (kept, true);
        }
        count = count.saturating_add(1);
        kept.insert(node.id.clone(), node);
    }
    (kept, false)
}
