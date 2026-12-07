//! Bounded support graph with upstream corroboration and counterfactual
//! retraction.
//!
//! An edge points from the supporter to the node it supports. A node is an
//! **independent root** when nothing supports it and it is either a source or
//! the supporter on an [`EdgeKind::IndependentRoot`] edge: it attests on its
//! own. Every other supported node is a **derived summary** (it has a
//! [`EdgeKind::DerivedFrom`] parent or is a summary) or **corroborated**.
//!
//! Support is disjunctive: a node stands while at least one independent root
//! still reaches it. Circular support therefore never props a node up: a cycle
//! that no root reaches stands on nothing.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Default bound on nodes one graph holds.
pub const MAX_NODES: u32 = 512;
/// Default bound on edges one graph holds.
pub const MAX_EDGES: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NodeKind {
    Source,
    Claim,
    Decision,
    Summary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EdgeKind {
    /// The supporter attests on its own, as an original observation.
    IndependentRoot,
    /// The supported node was produced from the supporter.
    DerivedFrom,
    /// The supporter corroborates the supported node without being original.
    CorroboratedBy,
}

/// How a node stands in the graph, read from its incoming edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    IndependentRoot,
    DerivedSummary,
    Corroborated,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
}

/// `from` supports `to`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
}

/// Bounds a graph is built under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub nodes: u32,
    pub edges: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            nodes: MAX_NODES,
            edges: MAX_EDGES,
        }
    }
}

/// The upstream corroboration of one node: every node that reaches it, with
/// the edges among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub target: String,
    /// The target and its ancestors, ordered by id, with their standing.
    pub nodes: Vec<(String, Standing)>,
    pub edges: Vec<Edge>,
    /// Ancestors that are independent roots, ordered by id.
    pub roots: Vec<String>,
}

/// A downstream conclusion that keeps standing, and the roots it keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survivor {
    pub id: String,
    pub roots: Vec<String>,
}

/// The counterfactual effect of retracting one node, without retracting it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retraction {
    pub target: String,
    /// Downstream nodes left with no independent root, ordered by id.
    pub collapsing: Vec<String>,
    /// Downstream nodes some other independent root still reaches.
    pub surviving: Vec<Survivor>,
}

/// A bounded, validated support graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    nodes: BTreeMap<String, Node>,
    /// Supporters of each node.
    incoming: BTreeMap<String, BTreeSet<(String, EdgeKind)>>,
    /// Nodes each node supports.
    outgoing: BTreeMap<String, BTreeSet<(String, EdgeKind)>>,
    truncated: bool,
}

impl Graph {
    /// Build a graph from caller-disclosed nodes and edges.
    ///
    /// The first node of each id is kept, in input order, up to the node
    /// bound. Edges naming a node that is absent, and self-loops, are dropped:
    /// a caller supplies only nodes it may disclose, so an edge to a withheld
    /// node is never followed. Remaining edges are kept in sorted order up to
    /// the edge bound. Either bound cutting input marks the graph truncated.
    pub fn new(nodes: Vec<Node>, edges: Vec<Edge>, limits: Limits) -> Self {
        let (nodes, nodes_cut) = bounded_nodes(nodes, limits.nodes);
        let mut incoming: Adjacency = BTreeMap::new();
        let mut outgoing: Adjacency = BTreeMap::new();
        let mut kept = 0_u32;
        let mut edges_cut = false;
        for edge in edges.into_iter().collect::<BTreeSet<_>>() {
            if edge.from == edge.to
                || !nodes.contains_key(&edge.from)
                || !nodes.contains_key(&edge.to)
            {
                continue;
            }
            if kept >= limits.edges {
                edges_cut = true;
                continue;
            }
            kept = kept.saturating_add(1);
            incoming
                .entry(edge.to.clone())
                .or_default()
                .insert((edge.from.clone(), edge.kind));
            outgoing
                .entry(edge.from)
                .or_default()
                .insert((edge.to, edge.kind));
        }
        Graph {
            nodes,
            incoming,
            outgoing,
            truncated: nodes_cut || edges_cut,
        }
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

    /// Whether a bound cut nodes or edges from the input.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// Edges ordered by supporter, supported node and kind.
    pub fn edges(&self) -> Vec<Edge> {
        self.outgoing
            .iter()
            .flat_map(|(from, targets)| {
                targets.iter().map(move |(to, kind)| Edge {
                    from: from.clone(),
                    to: to.clone(),
                    kind: *kind,
                })
            })
            .collect()
    }

    pub fn standing(&self, id: &str) -> Option<Standing> {
        let node = self.nodes.get(id)?;
        let parents = self.incoming.get(id);
        let has_parents = parents.is_some_and(|parents| !parents.is_empty());
        if !has_parents {
            return Some(if self.attests_alone(node) {
                Standing::IndependentRoot
            } else {
                Standing::Unsupported
            });
        }
        let derived = node.kind == NodeKind::Summary
            || parents
                .into_iter()
                .flatten()
                .any(|(_, kind)| *kind == EdgeKind::DerivedFrom);
        Some(if derived {
            Standing::DerivedSummary
        } else {
            Standing::Corroborated
        })
    }

    /// The target and every node that reaches it, with their edges.
    pub fn upstream(&self, target: &str) -> Option<Upstream> {
        self.nodes.get(target)?;
        let ancestors = walk(target, &self.incoming, None);
        let mut members = ancestors.clone();
        members.insert(target.to_owned());
        let nodes = members
            .iter()
            .filter_map(|id| Some((id.clone(), self.standing(id)?)))
            .collect::<Vec<_>>();
        let roots = ancestors
            .iter()
            .filter(|id| self.standing(id) == Some(Standing::IndependentRoot))
            .cloned()
            .collect();
        let edges = self
            .edges()
            .into_iter()
            .filter(|edge| members.contains(&edge.from) && members.contains(&edge.to))
            .collect();
        Some(Upstream {
            target: target.to_owned(),
            nodes,
            edges,
            roots,
        })
    }

    /// Partition everything downstream of `target` by whether it would still
    /// stand if `target` were retracted. The graph itself is not changed.
    pub fn retract_preview(&self, target: &str) -> Option<Retraction> {
        self.nodes.get(target)?;
        let downstream = walk(target, &self.outgoing, None);
        let mut remaining: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for root in self.roots().filter(|root| *root != target) {
            for reached in walk(root, &self.outgoing, Some(target)) {
                if let Some(id) = downstream.get(&reached) {
                    remaining.entry(id).or_default().push(root.to_owned());
                }
            }
        }
        let mut collapsing = Vec::new();
        let mut surviving = Vec::new();
        for id in &downstream {
            match remaining.remove(id.as_str()) {
                Some(roots) => surviving.push(Survivor {
                    id: id.clone(),
                    roots,
                }),
                None => collapsing.push(id.clone()),
            }
        }
        Some(Retraction {
            target: target.to_owned(),
            collapsing,
            surviving,
        })
    }

    fn roots(&self) -> impl Iterator<Item = &str> {
        self.nodes
            .keys()
            .filter(|id| self.standing(id) == Some(Standing::IndependentRoot))
            .map(String::as_str)
    }

    fn attests_alone(&self, node: &Node) -> bool {
        node.kind == NodeKind::Source
            || self
                .outgoing
                .get(&node.id)
                .into_iter()
                .flatten()
                .any(|(_, kind)| *kind == EdgeKind::IndependentRoot)
    }
}

/// Neighbours of each node along one edge direction.
type Adjacency = BTreeMap<String, BTreeSet<(String, EdgeKind)>>;

/// Every node reachable from `start` along `adjacency`, never entering `avoid`
/// and never including `start` itself.
fn walk(start: &str, adjacency: &Adjacency, avoid: Option<&str>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = VecDeque::from([start.to_owned()]);
    while let Some(current) = queue.pop_front() {
        for (next, _) in adjacency.get(&current).into_iter().flatten() {
            if next == start || Some(next.as_str()) == avoid || seen.contains(next) {
                continue;
            }
            seen.insert(next.clone());
            queue.push_back(next.clone());
        }
    }
    seen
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
