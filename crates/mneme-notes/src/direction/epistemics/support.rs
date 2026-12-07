//! Bounded support hypergraph with upstream corroboration and counterfactual
//! retraction.
//!
//! A [`Justification`] is one conjunctive justification: its conclusion
//! stands through it only while **every** premise and every requirement
//! stands, the way a derivation holds only on all of its premises. A
//! conclusion with several justifications stands while at least one of them
//! is complete. This is the retention engine's grounding model
//! (`mneme-retention` registers each dependency set as one hyperedge):
//! another premise of the same derivation never saves a conclusion, an
//! alternative complete derivation does.
//!
//! Standing and corroboration are separate questions. A justification's
//! `requires` are dependencies its conclusion cannot stand without but does
//! not rest on as observations: an excerpt needs its own exact source to
//! exist, yet a citation that restates declared ancestors is credited with
//! those ancestors only, never with its own source as one more independent
//! observation. Credited corroboration ([`Upstream::roots`]) follows only
//! complete justifications whose dependencies and whose conclusion all
//! stand, and only through their `premises`: a node that does not stand
//! (withdrawn, unaccepted, unsupported) is credited with nothing, whatever
//! stands upstream of it. The structural ancestry ([`Upstream::nodes`])
//! shows every dependency, standing or not. Roots are exact nodes, each with
//! its own eligibility; two roots that observe the same content are one
//! credited observation ([`Node::observation`]).
//!
//! Grounding is declared by the caller, never inferred from what is left of
//! the graph: a node is an independent root only when the caller says it is
//! an original observation ([`Grounding::Root`]), or an original observation
//! that still needs listed dependencies to stand ([`Grounding::Observation`],
//! such as an episode that names related records but no source). A node
//! whose support could not be disclosed, or was cut by a bound, is
//! [`Grounding::Partial`]: it may stand on support the graph cannot show, so
//! the graph never reports that it collapses. An ineligible node (withdrawn,
//! unaccepted, incomplete) is shown but neither stands nor supports anything.
//!
//! Standing is the least fixed point from the roots, so circular support never
//! props a node up: a cycle no root reaches stands on nothing. Every bound is
//! checked before a justification is normalized or its dependencies are
//! expanded, so one wide input record cannot dominate the work.

/// Default bound on nodes one graph holds.
const MAX_NODES: u32 = 512;
/// Default bound on justifications one graph holds.
const MAX_JUSTIFICATIONS: u32 = 2048;
/// Default bound on dependencies one justification names.
const MAX_DEPENDENCIES: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum NodeKind {
    Source,
    Evidence,
    Claim,
    Decision,
    Summary,
    Episode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Grounding {
    /// An original observation: it attests on its own.
    Root,
    /// An original observation that stands only through a complete listed
    /// justification, and is then credited as its own root: its
    /// justification's dependencies are requirements, never corroboration.
    Observation,
    /// It stands only through a complete listed justification.
    Supported,
    /// Some of its support was not disclosed or was cut by a bound: it may
    /// stand on support this graph cannot show.
    Partial,
    /// Recorded outside support (a decision): retraction never collapses it.
    Detached,
}

/// How a node stands in the graph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum Standing {
    IndependentRoot,
    DerivedSummary,
    Corroborated,
    /// A record that stands outside support, such as a decision.
    Recorded,
    /// No complete justification reaches it.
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
    /// The identity of what a root observes, such as a content digest. Roots
    /// with one observation identity are credited once; a node without one
    /// is its own observation.
    pub observation: Option<String>,
}

/// One conjunctive justification: `conclusion` stands through it only while
/// every premise and every requirement stands, and is credited with the
/// corroboration of its premises only.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Justification {
    pub premises: Vec<String>,
    /// Dependencies the conclusion needs but is not corroborated by.
    pub requires: Vec<String>,
    pub conclusion: String,
    pub kind: EdgeKind,
}

/// Bounds a graph is built under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub nodes: u32,
    pub justifications: u32,
    /// Dependencies (premises and requirements) one justification may name.
    pub dependencies: u32,
}

impl Limits {
    /// The bounds a graph is built under unless a caller says otherwise.
    pub const STANDARD: Limits = Limits {
        nodes: MAX_NODES,
        justifications: MAX_JUSTIFICATIONS,
        dependencies: MAX_DEPENDENCIES,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Limits::STANDARD
    }
}

/// The structural ancestry of one node and the corroboration credited to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub target: String,
    /// The target and every node it depends on, transitively, ordered by id,
    /// with their standing.
    pub nodes: Vec<(String, Standing)>,
    /// The justifications among them.
    pub justifications: Vec<Justification>,
    /// Independent roots credited through complete justifications whose
    /// dependencies all stand, ordered by id.
    pub roots: Vec<String>,
    /// The distinct observations those roots make, ordered.
    pub observations: Vec<String>,
}

/// A downstream conclusion that keeps standing, and the roots it keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survivor {
    pub id: String,
    pub roots: Vec<String>,
    /// The distinct observations the kept roots make.
    pub observations: Vec<String>,
}

/// The counterfactual effect of retracting one node, without retracting it.
/// Every downstream node is in exactly one list, each ordered by id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retraction {
    pub target: String,
    /// Stood before, and provably no complete justification is left.
    pub collapsing: Vec<String>,
    /// Still stands on a complete justification, with the roots it keeps.
    pub surviving: Vec<Survivor>,
    /// Whether it still stands depends on support the graph cannot show.
    pub unknown: Vec<String>,
    /// Did not stand before the retraction, so it cannot collapse.
    pub ungrounded: Vec<String>,
}

/// A bounded, validated support graph.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Graph {
    /// Nodes ordered by id.
    nodes: Vec<Node>,
    /// Kept justifications, ordered, with their node indices.
    justifications: Vec<Justification>,
    edges: Vec<Edge>,
    /// For each node, the edges concluding it.
    into: Vec<Vec<usize>>,
    /// For each node, the edges that depend on it.
    from: Vec<Vec<usize>>,
    /// Nodes standing on what the graph shows.
    stands: Vec<bool>,
    /// Nodes that may stand once undisclosed support is counted.
    may_stand: Vec<bool>,
    is_truncated: bool,
}

/// One kept justification by node index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Edge {
    /// Every dependency: premises and requirements.
    needs: Vec<usize>,
    /// The premises corroboration is credited through.
    credits: Vec<usize>,
    conclusion: usize,
}

impl Graph {
    /// Build a graph from caller-disclosed nodes and justifications.
    ///
    /// The first node of each id is kept, in input order, up to the node
    /// bound. Justifications are taken in input order; one past the
    /// justification bound, or naming more dependencies than the dependency
    /// bound, is cut before it is normalized and leaves its conclusion
    /// [`Grounding::Partial`]. One naming an absent conclusion is dropped;
    /// one naming an absent dependency is dropped and leaves its conclusion
    /// partial, since a missing path is not proof that none exists. One that
    /// depends on its own conclusion can never be complete and is dropped,
    /// as is one that names no dependency at all.
    pub fn new(nodes: Vec<Node>, justifications: Vec<Justification>, limits: Limits) -> Self {
        let (kept, is_nodes_cut) = bounded_nodes(nodes, limits.nodes);
        let admitted = justifications
            .into_iter()
            .fold(Admitted::default(), |admitted, justification| {
                admitted.admit(&kept, justification, limits)
            });
        let nodes: Vec<Node> = kept
            .into_values()
            .map(|node| with_partial(node, &admitted.partial))
            .collect();
        let is_truncated = is_nodes_cut || admitted.is_cut;
        let graph = Graph::indexed(nodes, admitted.kept.into_iter().collect(), is_truncated);
        debug_assert!(graph.node_count() <= limits.nodes);
        debug_assert!(graph.edges.len() == graph.justifications.len());
        graph
    }

    /// Nodes ordered by id.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.iter()
    }

    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.get(self.position(id)?)
    }

    pub fn node_count(&self) -> u32 {
        self.nodes
            .iter()
            .fold(0_u32, |count, _| count.saturating_add(1))
    }

    /// Whether a bound cut nodes or justifications from the input.
    pub fn is_truncated(&self) -> bool {
        self.is_truncated
    }

    /// Justifications ordered by premises, requirements, conclusion and kind.
    pub fn justifications(&self) -> &[Justification] {
        &self.justifications
    }

    pub fn standing(&self, id: &str) -> Option<Standing> {
        self.standing_at(self.position(id)?)
    }

    /// The target, every node it depends on, and the corroboration credited
    /// to it through complete justifications.
    pub fn upstream(&self, target: &str) -> Option<Upstream> {
        let index = self.position(target)?;
        let members = self.ancestry(index, Through::Needs, &|_: &Edge| true);
        let roots = self.credited_roots(index, &self.stands);
        debug_assert!(members.len() == self.nodes.len());
        debug_assert!(roots.get(index).is_some_and(|is| !*is));
        Some(Upstream {
            target: target.to_owned(),
            nodes: self
                .members(&members)
                .filter_map(|at| Some((self.id_at(at)?.to_owned(), self.standing_at(at)?)))
                .collect(),
            justifications: self
                .edges
                .iter()
                .zip(&self.justifications)
                .filter(|(edge, _)| members.get(edge.conclusion).is_some_and(|is| *is))
                .map(|(_, justification)| justification.clone())
                .collect(),
            observations: self.observations(&roots),
            roots: self.ids(&roots),
        })
    }

    /// Partition everything downstream of `target` by whether it would still
    /// stand if `target` were retracted. The graph itself is not changed.
    pub fn retract_preview(&self, target: &str) -> Option<Retraction> {
        let index = self.position(target)?;
        let after = Outcome {
            stands: self.fixpoint(Some(index), Bound::Shown),
            may_stand: self.fixpoint(Some(index), Bound::Possible),
        };
        let downstream = self.downstream(index);
        debug_assert!(after.stands.len() == self.nodes.len());
        debug_assert!(downstream.get(index).is_some_and(|is| !*is));
        let retraction = Retraction {
            target: target.to_owned(),
            collapsing: Vec::new(),
            surviving: Vec::new(),
            unknown: Vec::new(),
            ungrounded: Vec::new(),
        };
        Some(
            self.members(&downstream)
                .fold(retraction, |retraction, at| {
                    self.file_under(retraction, at, &after)
                }),
        )
    }

    /// File the downstream node `at` under its fate once `after` holds.
    fn file_under(&self, mut retraction: Retraction, at: usize, after: &Outcome) -> Retraction {
        let Some(id) = self.id_at(at).map(str::to_owned) else {
            return retraction;
        };
        let is_set = |flags: &[bool]| flags.get(at).is_some_and(|is| *is);
        debug_assert!(after.stands.len() == self.stands.len());
        debug_assert!(after.may_stand.len() == self.may_stand.len());
        if !is_set(&self.may_stand) {
            retraction.ungrounded.push(id);
        } else if is_set(&after.stands) {
            let roots = self.credited_roots(at, &after.stands);
            retraction.surviving.push(Survivor {
                id,
                observations: self.observations(&roots),
                roots: self.ids(&roots),
            });
        } else if is_set(&self.stands) && !is_set(&after.may_stand) {
            retraction.collapsing.push(id);
        } else {
            retraction.unknown.push(id);
        }
        retraction
    }

    fn indexed(nodes: Vec<Node>, justifications: Vec<Justification>, is_truncated: bool) -> Self {
        let position = |id: &str| nodes.binary_search_by(|node| node.id.as_str().cmp(id)).ok();
        let (justifications, edges): (Vec<Justification>, Vec<Edge>) = justifications
            .into_iter()
            .filter_map(|justification| {
                let edge = edge_of(&justification, &position)?;
                Some((justification, edge))
            })
            .unzip();
        let (into, from) = incidence(nodes.len(), &edges);
        let mut graph = Graph {
            into,
            from,
            nodes,
            justifications,
            edges,
            is_truncated,
            ..Graph::default()
        };
        graph.stands = graph.fixpoint(None, Bound::Shown);
        graph.may_stand = graph.fixpoint(None, Bound::Possible);
        debug_assert!(graph.into.len() == graph.nodes.len());
        debug_assert!(graph.from.len() == graph.nodes.len());
        graph
    }

    fn position(&self, id: &str) -> Option<usize> {
        self.nodes
            .binary_search_by(|node| node.id.as_str().cmp(id))
            .ok()
    }

    fn id_at(&self, at: usize) -> Option<&str> {
        self.nodes.get(at).map(|node| node.id.as_str())
    }

    fn standing_at(&self, at: usize) -> Option<Standing> {
        let node = self.nodes.get(at)?;
        let is_set = |flags: &[bool]| flags.get(at).is_some_and(|is| *is);
        debug_assert!(self.stands.len() == self.nodes.len());
        debug_assert!(self.may_stand.len() == self.nodes.len());
        if !node.eligible {
            return Some(Standing::Ineligible);
        }
        if !is_set(&self.stands) {
            return Some(if is_set(&self.may_stand) {
                Standing::Indeterminate
            } else {
                Standing::Unsupported
            });
        }
        Some(match node.grounding {
            Grounding::Root | Grounding::Observation => Standing::IndependentRoot,
            Grounding::Detached => Standing::Recorded,
            Grounding::Supported | Grounding::Partial if self.is_derived(at, node) => {
                Standing::DerivedSummary
            }
            Grounding::Supported | Grounding::Partial => Standing::Corroborated,
        })
    }

    /// The indices set in `flags`, ascending, which is id order.
    fn members<'a>(&self, flags: &'a [bool]) -> impl Iterator<Item = usize> + 'a {
        flags
            .iter()
            .enumerate()
            .filter(|(_, is)| **is)
            .map(|(at, _)| at)
    }

    fn ids(&self, flags: &[bool]) -> Vec<String> {
        self.members(flags)
            .filter_map(|at| self.id_at(at).map(str::to_owned))
            .collect()
    }

    /// The distinct observations the nodes set in `flags` make.
    fn observations(&self, flags: &[bool]) -> Vec<String> {
        self.members(flags)
            .filter_map(|at| self.nodes.get(at))
            .map(|node| node.observation.as_ref().unwrap_or(&node.id).clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    /// The least fixed point of standing, with `removed` taken out.
    fn fixpoint(&self, removed: Option<usize>, bound: Bound) -> Vec<bool> {
        let can_stand =
            |at: usize| Some(at) != removed && self.nodes.get(at).is_some_and(|node| node.eligible);
        let mut missing: Vec<usize> = self.edges.iter().map(|edge| edge.needs.len()).collect();
        let mut stood = vec![false; self.nodes.len()];
        let mut queue = std::collections::VecDeque::with_capacity(
            self.nodes.len().saturating_add(self.edges.len()),
        );
        queue.extend(
            self.nodes
                .iter()
                .enumerate()
                .filter(|(at, node)| can_stand(*at) && bound.seeds(node.grounding))
                .map(|(at, _)| at),
        );
        while let Some(at) = queue.pop_front() {
            if stood.get(at).is_none_or(|is| *is) {
                continue;
            }
            if let Some(slot) = stood.get_mut(at) {
                *slot = true;
            }
            for edge in self.from.get(at).into_iter().flatten() {
                let Some(left) = missing.get_mut(*edge) else {
                    continue;
                };
                *left = left.saturating_sub(1);
                let is_complete = *left == 0;
                let conclusion = self.edges.get(*edge).map(|edge| edge.conclusion);
                if let Some(conclusion) = conclusion.filter(|_| is_complete)
                    && can_stand(conclusion)
                {
                    queue.push_back(conclusion);
                }
            }
        }
        debug_assert!(stood.len() == self.nodes.len());
        debug_assert!(missing.len() == self.edges.len());
        stood
    }

    /// Every node some edge reaches from `target`, without `target`.
    fn downstream(&self, target: usize) -> Vec<bool> {
        let mut seen = vec![false; self.nodes.len()];
        let mut queue = std::collections::VecDeque::with_capacity(self.nodes.len());
        queue.push_back(target);
        while let Some(current) = queue.pop_front() {
            let next = self
                .from
                .get(current)
                .into_iter()
                .flatten()
                .filter_map(|edge| self.edges.get(*edge).map(|edge| edge.conclusion));
            for conclusion in next {
                let Some(flag) = seen.get_mut(conclusion).filter(|is| !**is) else {
                    continue;
                };
                if conclusion != target {
                    *flag = true;
                    queue.push_back(conclusion);
                }
            }
        }
        debug_assert!(seen.len() == self.nodes.len());
        debug_assert!(seen.get(target).is_none_or(|is| !*is));
        seen
    }

    /// `target` and every node reached backwards through edges `keep`
    /// accepts, along `through`.
    fn ancestry(&self, target: usize, through: Through, keep: &dyn Fn(&Edge) -> bool) -> Vec<bool> {
        let mut seen = vec![false; self.nodes.len()];
        let mut queue = std::collections::VecDeque::with_capacity(self.nodes.len());
        if let Some(flag) = seen.get_mut(target) {
            *flag = true;
            queue.push_back(target);
        }
        while let Some(current) = queue.pop_front() {
            let edges = self.into.get(current).into_iter().flatten();
            let kept = edges.filter_map(|edge| self.edges.get(*edge).filter(|edge| keep(edge)));
            for dependency in kept.flat_map(|edge| through.of(edge)) {
                if let Some(flag) = seen.get_mut(*dependency).filter(|is| !**is) {
                    *flag = true;
                    queue.push_back(*dependency);
                }
            }
        }
        seen
    }

    /// The independent roots credited to `at` through edges complete in
    /// `stood`, following premises only. An edge credits only a conclusion
    /// that itself stands in `stood`, so a node that does not stand is
    /// credited with nothing; the structural walk ([`Through::Needs`]) is
    /// unconditional.
    fn credited_roots(&self, at: usize, stood: &[bool]) -> Vec<bool> {
        let is_set = |index: &usize| stood.get(*index).is_some_and(|is| *is);
        let is_complete = |edge: &Edge| is_set(&edge.conclusion) && edge.needs.iter().all(is_set);
        let mut credited = self.ancestry(at, Through::Credits, &is_complete);
        for (index, flag) in credited.iter_mut().enumerate() {
            let is_root = self.nodes.get(index).is_some_and(|node| {
                matches!(node.grounding, Grounding::Root | Grounding::Observation)
            });
            let is_credited = is_set(&index) && is_root;
            *flag = *flag && index != at && is_credited;
        }
        debug_assert!(credited.len() == self.nodes.len());
        debug_assert!(credited.get(at).is_none_or(|is| !*is));
        credited
    }

    /// Whether a standing node is a summary or stands on a derivation.
    fn is_derived(&self, at: usize, node: &Node) -> bool {
        let is_standing = |index: &usize| self.stands.get(*index).is_some_and(|is| *is);
        node.kind == NodeKind::Summary
            || self
                .into
                .get(at)
                .into_iter()
                .flatten()
                .filter_map(|edge| Some((self.edges.get(*edge)?, self.justifications.get(*edge)?)))
                .any(|(edge, justification)| {
                    justification.kind == EdgeKind::DerivedFrom
                        && edge.needs.iter().all(is_standing)
                })
    }
}

/// Which dependencies an ancestry walk follows.
#[derive(Clone, Copy)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Through {
    /// Every dependency: the structural ancestry.
    Needs,
    /// Premises only: what corroboration is credited through.
    Credits,
}

impl Through {
    fn of(self, edge: &Edge) -> &[usize] {
        match self {
            Through::Needs => &edge.needs,
            Through::Credits => &edge.credits,
        }
    }
}

/// Which grounding a fixed point starts from.
#[derive(Clone, Copy)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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
            Grounding::Observation | Grounding::Supported => false,
        }
    }
}

/// Standing with one node retracted.
struct Outcome {
    stands: Vec<bool>,
    may_stand: Vec<bool>,
}

/// The justifications taken so far, and the conclusions left partial.
#[derive(Default)]
struct Admitted {
    kept: std::collections::BTreeSet<Justification>,
    partial: std::collections::BTreeSet<String>,
    is_cut: bool,
}

impl Admitted {
    /// Take one justification, checking every bound before it is normalized.
    fn admit(
        mut self,
        nodes: &std::collections::BTreeMap<String, Node>,
        justification: Justification,
        limits: Limits,
    ) -> Self {
        debug_assert!(fits_within(self.kept.len(), limits.justifications));
        if !nodes.contains_key(&justification.conclusion) {
            return self;
        }
        let dependencies = justification
            .premises
            .len()
            .saturating_add(justification.requires.len());
        if !fits(self.kept.len(), limits.justifications)
            || !fits_within(dependencies, limits.dependencies)
        {
            self.is_cut = true;
            self.partial.insert(justification.conclusion);
            return self;
        }
        let normal = normalized(justification);
        let is_vacuous = normal.premises.is_empty() && normal.requires.is_empty();
        let is_self_dependent = normal.premises.contains(&normal.conclusion)
            || normal.requires.contains(&normal.conclusion);
        if is_vacuous || is_self_dependent || self.kept.contains(&normal) {
            return self;
        }
        let is_complete = normal
            .premises
            .iter()
            .chain(&normal.requires)
            .all(|id| nodes.contains_key(id));
        if is_complete {
            self.kept.insert(normal);
        } else {
            self.partial.insert(normal.conclusion);
        }
        debug_assert!(fits_within(self.kept.len(), limits.justifications));
        self
    }
}

/// Whether one more item fits after `len` under `bound`.
fn fits(len: usize, bound: u32) -> bool {
    u32::try_from(len).is_ok_and(|len| len < bound)
}

/// Whether `len` items fit under `bound`.
fn fits_within(len: usize, bound: u32) -> bool {
    u32::try_from(len).is_ok_and(|len| len <= bound)
}

/// Sorted, deduplicated dependencies; a requirement that is also a premise
/// is a premise.
fn normalized(justification: Justification) -> Justification {
    let premises: std::collections::BTreeSet<String> = justification.premises.into_iter().collect();
    let requires = justification
        .requires
        .into_iter()
        .filter(|id| !premises.contains(id))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    Justification {
        premises: premises.into_iter().collect(),
        requires,
        ..justification
    }
}

fn edge_of(
    justification: &Justification,
    position: &dyn Fn(&str) -> Option<usize>,
) -> Option<Edge> {
    let credits = justification
        .premises
        .iter()
        .map(|id| position(id))
        .collect::<Option<Vec<_>>>()?;
    let required = justification
        .requires
        .iter()
        .map(|id| position(id))
        .collect::<Option<Vec<_>>>()?;
    Some(Edge {
        needs: credits.iter().chain(&required).copied().collect(),
        credits,
        conclusion: position(&justification.conclusion)?,
    })
}

/// For each of `count` nodes, the edges concluding it and the edges that
/// depend on it.
fn incidence(count: usize, edges: &[Edge]) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut into = vec![Vec::new(); count];
    let mut from = vec![Vec::new(); count];
    for (index, edge) in edges.iter().enumerate() {
        if let Some(list) = into.get_mut(edge.conclusion) {
            list.push(index);
        }
        for need in &edge.needs {
            if let Some(list) = from.get_mut(*need) {
                list.push(index);
            }
        }
    }
    (into, from)
}

/// A supported node that lost a justification may still stand on it.
fn with_partial(node: Node, partial: &std::collections::BTreeSet<String>) -> Node {
    let is_supported = matches!(
        node.grounding,
        Grounding::Supported | Grounding::Observation
    );
    if is_supported && partial.contains(&node.id) {
        Node {
            grounding: Grounding::Partial,
            ..node
        }
    } else {
        node
    }
}

fn bounded_nodes(nodes: Vec<Node>, bound: u32) -> (std::collections::BTreeMap<String, Node>, bool) {
    nodes.into_iter().fold(
        (std::collections::BTreeMap::new(), false),
        |(mut kept, is_cut), node| {
            if kept.contains_key(&node.id) {
                (kept, is_cut)
            } else if fits(kept.len(), bound) {
                kept.insert(node.id.clone(), node);
                (kept, is_cut)
            } else {
                (kept, true)
            }
        },
    )
}
