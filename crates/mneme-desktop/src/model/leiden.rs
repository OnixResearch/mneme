//! Deterministic Constant-Potts-Model (CPM) Leiden community detection for the
//! bounded Cluster Graph Explorer (`#108`).
//!
//! Implements Traag, Waltman, & van Eck (2019) — local move, partition
//! refinement, and graph aggregation — under the Constant Potts Model
//! `H_CPM = sum_c (e_c - gamma * C(n_c, 2))`. Every step uses canonical
//! `RecordId` visit ordering and deterministic tie-breaks (`delta_H` desc,
//! smallest member `RecordId` asc) so permutations of input nodes or edges
//! produce bit-identical communities, and every returned community is
//! guaranteed internally connected.
//!
//! Epistemic non-promotion: `Proposed` edges receive weight `0.0` under
//! `AllActive` (and `AcceptedOnly` / `IncludeRejected`), so unreviewed
//! proposals render as cross-cluster bridges without merging accepted topics.

/// Hard upper bound on Leiden outer aggregation iterations.
pub const MAX_LEIDEN_ITERS: u32 = 16;
/// Hard upper bound on local node moves per iteration.
pub const MAX_LOCAL_MOVES: u32 = 4_096;

/// Coarse CPM resolution (`gamma = 0.10`).
pub const CPM_GAMMA_COARSE: f64 = 0.1;
/// Balanced default CPM resolution (`gamma = 0.25`).
pub const CPM_GAMMA_BALANCED: f64 = 0.25;
/// Fine-grained CPM resolution (`gamma = 0.50`).
pub const CPM_GAMMA_FINE: f64 = 0.5;

/// Edge weight for accepted edges across all filters.
pub const WEIGHT_ACCEPTED: f64 = 1.0;
/// Edge weight for proposed edges when viewing `ProposedOnly`.
pub const WEIGHT_PROPOSED_ONLY: f64 = 0.35;
/// Zero weight for non-promoting / excluded edges.
pub const WEIGHT_ZERO: f64 = 0.0;

/// Minimum strict CPM improvement required to accept a local move, preventing
/// floating-point oscillation.
const GAIN_EPSILON: f64 = 1e-12;
const PAIR_DIVISOR: f64 = 2.0;

/// Tunable Constant-Potts-Model resolution parameter `gamma in {0.1, 0.25, 0.5}`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CpmResolution {
    /// Coarse communities (`gamma = 0.10`).
    Coarse,
    /// Balanced default communities (`gamma = 0.25`).
    #[default]
    Balanced,
    /// Tight fine-grained communities (`gamma = 0.50`).
    Fine,
}

impl CpmResolution {
    /// Numeric CPM resolution `gamma`.
    pub const fn gamma(self) -> f64 {
        self.preset().gamma
    }

    /// Canonical lowercase label for UI controls and diagnostics.
    pub const fn label(self) -> &'static str {
        self.preset().label
    }

    const fn preset(self) -> ResolutionPreset {
        let (label, gamma) = match self {
            Self::Coarse => ("coarse (0.10)", CPM_GAMMA_COARSE),
            Self::Balanced => ("balanced (0.25)", CPM_GAMMA_BALANCED),
            Self::Fine => ("fine (0.50)", CPM_GAMMA_FINE),
        };
        ResolutionPreset { label, gamma }
    }
}

struct ResolutionPreset {
    label: &'static str,
    gamma: f64,
}

/// One undirected weighted edge supplied to Leiden community detection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeightedEdge {
    pub from: mneme_core::RecordId,
    pub to: mneme_core::RecordId,
    pub weight: f64,
}

/// Deterministic community partition produced by CPM Leiden.
#[derive(Clone, Debug, PartialEq)]
pub struct Partition {
    /// Communities ordered by size descending, then smallest member `RecordId`
    /// ascending; each community's members are sorted by `RecordId` ascending.
    pub communities: Vec<Vec<mneme_core::RecordId>>,
    /// Mapping from canonical `RecordId` to its index in `communities`.
    pub membership: std::collections::BTreeMap<mneme_core::RecordId, u32>,
    /// Final Constant Potts Model objective `H_CPM` on the original graph.
    pub cpm_quality: f64,
    /// Number of outer Leiden iterations executed (`<= MAX_LEIDEN_ITERS`).
    pub iterations: u32,
}

/// Epistemic non-promoting edge weight for Leiden clustering.
///
/// - `Accepted` always carries weight `1.0`.
/// - `Proposed` carries weight `0.0` in `AllActive`, `AcceptedOnly`, and
///   `IncludeRejected` so unreviewed proposals never merge accepted clusters.
/// - `Proposed` carries weight `0.35` only in `ProposedOnly`.
/// - `Rejected` always carries weight `0.0`.
pub const fn epistemic_edge_weight(
    status: super::cluster::EdgeEpistemicStatus,
    filter: super::cluster::EpistemicFilter,
) -> f64 {
    match (status, filter) {
        (super::cluster::EdgeEpistemicStatus::Accepted, _) => WEIGHT_ACCEPTED,
        (
            super::cluster::EdgeEpistemicStatus::Proposed,
            super::cluster::EpistemicFilter::ProposedOnly,
        ) => WEIGHT_PROPOSED_ONLY,
        (super::cluster::EdgeEpistemicStatus::Proposed, _) => WEIGHT_ZERO,
        (super::cluster::EdgeEpistemicStatus::Rejected, _) => WEIGHT_ZERO,
    }
}

/// Run deterministic 3-phase Constant-Potts-Model Leiden community detection.
///
/// Input node and edge ordering has zero effect on the output: nodes are
/// canonicalized by `RecordId` ascending and parallel positive-weight edges are
/// accumulated in canonical pair order before running the algorithm.
pub fn detect_communities(
    nodes: &[mneme_core::RecordId],
    edges: &[WeightedEdge],
    resolution: CpmResolution,
) -> Partition {
    let sorted_ids = canonical_nodes(nodes);
    if sorted_ids.is_empty() {
        return Partition {
            communities: Vec::new(),
            membership: std::collections::BTreeMap::new(),
            cpm_quality: 0.0,
            iterations: 0,
        };
    }

    let base_graph = build_canonical_graph(&sorted_ids, edges);
    let gamma = resolution.gamma();
    let mut graph = base_graph.clone();
    let mut partition: Vec<usize> = (0..graph.len()).collect();
    let mut super_to_orig: Vec<Vec<usize>> = (0..graph.len()).map(|idx| vec![idx]).collect();
    let mut iterations = 0_u32;

    for _ in 0..MAX_LEIDEN_ITERS {
        iterations = iterations.saturating_add(1);
        move_nodes_fast(&graph, &mut partition, gamma);
        let refined = refine_partition(&graph, &partition, gamma);
        let super_groups = canonical_groups(&refined);
        if super_groups.len() == graph.len() {
            break;
        }
        let (next_graph, next_partition, next_super_to_orig) =
            aggregate_graph(&graph, &partition, &super_groups, &super_to_orig);
        graph = next_graph;
        partition = next_partition;
        super_to_orig = next_super_to_orig;
    }

    let mut orig_comm = vec![0_usize; sorted_ids.len()];
    for (super_idx, members) in super_to_orig.iter().enumerate() {
        let comm = partition[super_idx];
        for &orig_idx in members {
            orig_comm[orig_idx] = comm;
        }
    }
    // The outer loop never exceeds its iteration budget and every canonical
    // node receives a lifted community.
    debug_assert!(iterations <= MAX_LEIDEN_ITERS);
    debug_assert_eq!(orig_comm.len(), sorted_ids.len());

    finalize_result(&sorted_ids, &base_graph, &orig_comm, gamma, iterations)
}

fn finalize_result(
    sorted_ids: &[mneme_core::RecordId],
    base_graph: &WeightedGraph,
    orig_comm: &[usize],
    gamma: f64,
    iterations: u32,
) -> Partition {
    let connected_groups = split_disconnected_communities(base_graph, orig_comm);
    let mut communities: Vec<Vec<mneme_core::RecordId>> = connected_groups
        .into_iter()
        .map(|group| group.into_iter().map(|idx| sorted_ids[idx]).collect())
        .collect();
    communities.sort_by(|left, right| {
        right
            .len()
            .cmp(&left.len())
            .then_with(|| left.first().cmp(&right.first()))
    });

    let mut comm_u32 = 0_u32;
    let membership: std::collections::BTreeMap<mneme_core::RecordId, u32> = communities
        .iter()
        .flat_map(|members| {
            let community = comm_u32;
            comm_u32 = comm_u32.saturating_add(1);
            members.iter().map(move |id| (*id, community))
        })
        .collect();
    let mut comm_by_index = vec![0_usize; sorted_ids.len()];
    let index_of: std::collections::BTreeMap<mneme_core::RecordId, usize> = sorted_ids
        .iter()
        .enumerate()
        .map(|(idx, id)| (*id, idx))
        .collect();
    for (comm_idx, members) in communities.iter().enumerate() {
        for id in members {
            if let Some(&orig_idx) = index_of.get(id) {
                comm_by_index[orig_idx] = comm_idx;
            }
        }
    }
    let cpm_quality = compute_cpm(base_graph, &comm_by_index, communities.len(), gamma);
    // The partition covers every canonical node exactly once, and the objective
    // is a finite sum over finite weights.
    debug_assert_eq!(membership.len(), sorted_ids.len());
    debug_assert_eq!(
        communities.iter().map(Vec::len).sum::<usize>(),
        sorted_ids.len()
    );
    debug_assert!(cpm_quality.is_finite());

    Partition {
        communities,
        membership,
        cpm_quality,
        iterations,
    }
}

/// Newman–Girvan modularity `Q` of a community partition on positive-weight edges.
pub fn modularity_q(
    nodes: &[mneme_core::RecordId],
    edges: &[WeightedEdge],
    membership: &std::collections::BTreeMap<mneme_core::RecordId, u32>,
) -> f64 {
    let sorted_ids = canonical_nodes(nodes);
    let graph = build_canonical_graph(&sorted_ids, edges);
    let total_two_m: f64 = graph
        .adj
        .iter()
        .flat_map(|neighbors| neighbors.iter().map(|(_, weight)| *weight))
        .sum();
    if total_two_m <= 0.0 {
        return 0.0;
    }
    let mut comm_internal: std::collections::BTreeMap<u32, f64> = std::collections::BTreeMap::new();
    let mut comm_degree: std::collections::BTreeMap<u32, f64> = std::collections::BTreeMap::new();
    for (u, neighbors) in graph.adj.iter().enumerate() {
        let Some(&cu) = membership.get(&sorted_ids[u]) else {
            continue;
        };
        for &(v, weight) in neighbors {
            *comm_degree.entry(cu).or_insert(0.0) += weight;
            if u < v && membership.get(&sorted_ids[v]) == Some(&cu) {
                *comm_internal.entry(cu).or_insert(0.0) += weight;
            }
        }
    }
    let total_m = total_two_m / PAIR_DIVISOR;
    let q = comm_degree
        .iter()
        .map(|(comm, deg)| {
            let e_c = comm_internal.get(comm).copied().unwrap_or(0.0);
            let expected = *deg / total_two_m;
            (e_c / total_m) - (expected * expected)
        })
        .sum::<f64>();
    debug_assert!(total_m > 0.0);
    debug_assert!(q.is_finite());
    q
}

/// Check whether `members` induces a single connected component over the
/// positive-weight edges in `edges`.
pub fn is_community_connected(
    nodes: &[mneme_core::RecordId],
    edges: &[WeightedEdge],
    members: &[mneme_core::RecordId],
) -> bool {
    if members.len() <= 1 {
        return true;
    }
    let sorted_ids = canonical_nodes(nodes);
    let graph = build_canonical_graph(&sorted_ids, edges);
    let index_of: std::collections::BTreeMap<mneme_core::RecordId, usize> = sorted_ids
        .iter()
        .enumerate()
        .map(|(idx, id)| (*id, idx))
        .collect();
    let member_indices: std::collections::BTreeSet<usize> = members
        .iter()
        .filter_map(|id| index_of.get(id).copied())
        .collect();
    if member_indices.len() <= 1 {
        return true;
    }
    let Some(&start) = member_indices.first() else {
        return true;
    };
    let mut visited = std::collections::BTreeSet::new();
    let mut queue = std::collections::VecDeque::new();
    visited.insert(start);
    queue.push_back(start);
    while let Some(curr) = queue.pop_front() {
        for &(neighbor, weight) in &graph.adj[curr] {
            if weight > 0.0 && member_indices.contains(&neighbor) && visited.insert(neighbor) {
                queue.push_back(neighbor);
            }
        }
    }
    let is_connected = visited.len() == member_indices.len();
    // The walk stays inside the member set and never sees more nodes than it.
    debug_assert!(visited.len() <= member_indices.len());
    debug_assert!(visited.iter().all(|idx| member_indices.contains(idx)));
    is_connected
}

#[derive(Clone)]
struct WeightedGraph {
    sizes: Vec<u64>,
    adj: Vec<Vec<(usize, f64)>>,
}

impl WeightedGraph {
    fn len(&self) -> usize {
        self.sizes.len()
    }
}

fn canonical_nodes(nodes: &[mneme_core::RecordId]) -> Vec<mneme_core::RecordId> {
    let unique: std::collections::BTreeSet<mneme_core::RecordId> = nodes.iter().copied().collect();
    unique.into_iter().collect()
}

fn build_canonical_graph(
    sorted_ids: &[mneme_core::RecordId],
    edges: &[WeightedEdge],
) -> WeightedGraph {
    let index_of: std::collections::BTreeMap<mneme_core::RecordId, usize> = sorted_ids
        .iter()
        .enumerate()
        .map(|(idx, id)| (*id, idx))
        .collect();
    // Collect positive-weight undirected edges keyed by canonical (min, max)
    // pair and sort per-pair weights before summing so floating-point addition
    // is invariant to input edge order.
    let mut pair_weights: std::collections::BTreeMap<(usize, usize), Vec<f64>> =
        std::collections::BTreeMap::new();
    for edge in edges {
        if !edge.weight.is_finite() || edge.weight <= 0.0 {
            continue;
        }
        let (Some(&a), Some(&b)) = (index_of.get(&edge.from), index_of.get(&edge.to)) else {
            continue;
        };
        if a == b {
            continue;
        }
        let pair = if a < b { (a, b) } else { (b, a) };
        pair_weights.entry(pair).or_default().push(edge.weight);
    }

    let mut adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); sorted_ids.len()];
    for ((u, v), mut weights) in pair_weights {
        weights.sort_by(f64::total_cmp);
        let total: f64 = weights.into_iter().sum();
        if total > 0.0 {
            adj[u].push((v, total));
            adj[v].push((u, total));
        }
    }
    for neighbors in &mut adj {
        neighbors.sort_by_key(|(neighbor, _)| *neighbor);
    }
    let graph = WeightedGraph {
        sizes: vec![1_u64; sorted_ids.len()],
        adj,
    };
    // One adjacency list per canonical node, each in unique neighbour order.
    debug_assert_eq!(graph.adj.len(), sorted_ids.len());
    debug_assert!(
        graph
            .adj
            .iter()
            .all(|neighbors| neighbors.windows(2).all(|pair| pair[0].0 < pair[1].0))
    );
    graph
}

/// Phase 1: Deterministic fast local move under Constant Potts Model.
fn move_nodes_fast(graph: &WeightedGraph, partition: &mut [usize], gamma: f64) {
    let n = graph.len();
    let mut comm_size = vec![0_u64; n];
    let mut comm_members: Vec<std::collections::BTreeSet<usize>> =
        vec![std::collections::BTreeSet::new(); n];
    for (node, &comm) in partition.iter().enumerate() {
        comm_size[comm] = comm_size[comm].saturating_add(graph.sizes[node]);
        comm_members[comm].insert(node);
    }

    let mut queue: std::collections::VecDeque<usize> = (0..n).collect();
    let mut in_queue = vec![true; n];
    let mut moves_done = 0_u32;

    while let Some(node) = queue.pop_front() {
        if moves_done >= MAX_LOCAL_MOVES {
            break;
        }
        in_queue[node] = false;
        let cur_comm = partition[node];
        let node_weight = graph.sizes[node];
        let context = MoveContext {
            graph,
            partition,
            comm_size: &comm_size,
            comm_members: &comm_members,
            gamma,
        };
        let Some(target) = context.best_target((node, cur_comm)) else {
            continue;
        };
        let target_comm = match target {
            MoveTarget::Existing(comm) => comm,
            MoveTarget::NewSingleton => find_empty_community(&comm_members).unwrap_or(cur_comm),
        };
        if target_comm == cur_comm {
            continue;
        }

        comm_size[cur_comm] = comm_size[cur_comm].saturating_sub(node_weight);
        comm_members[cur_comm].remove(&node);
        comm_size[target_comm] = comm_size[target_comm].saturating_add(node_weight);
        comm_members[target_comm].insert(node);
        partition[node] = target_comm;
        moves_done = moves_done.saturating_add(1);

        for &(neighbor, _) in &graph.adj[node] {
            if partition[neighbor] != target_comm && !in_queue[neighbor] {
                in_queue[neighbor] = true;
                queue.push_back(neighbor);
            }
        }
    }
    // Local moves stay inside the partition and inside the move budget.
    debug_assert!(partition.iter().all(|&comm| comm < n));
    debug_assert!(moves_done <= MAX_LOCAL_MOVES);
}

#[derive(Clone, Copy)]
enum MoveTarget {
    Existing(usize),
    NewSingleton,
}

fn find_empty_community(comm_members: &[std::collections::BTreeSet<usize>]) -> Option<usize> {
    comm_members
        .iter()
        .enumerate()
        .find_map(|(idx, members)| members.is_empty().then_some(idx))
}

/// CPM gain and canonical tie-break for one candidate local move.
#[derive(Clone, Copy)]
struct MoveScore {
    delta: f64,
    tie_id: usize,
}

fn is_better_candidate(candidate: MoveScore, best: MoveScore) -> bool {
    if candidate.delta > best.delta + GAIN_EPSILON {
        return true;
    }
    if (candidate.delta - best.delta).abs() <= GAIN_EPSILON && candidate.tie_id < best.tie_id {
        return true;
    }
    false
}

/// Immutable community state used to score one node's local move.
struct MoveContext<'a> {
    graph: &'a WeightedGraph,
    partition: &'a [usize],
    comm_size: &'a [u64],
    comm_members: &'a [std::collections::BTreeSet<usize>],
    gamma: f64,
}

impl MoveContext<'_> {
    fn best_target(&self, indices: (usize, usize)) -> Option<MoveTarget> {
        let (node, cur_comm) = indices;
        debug_assert!(node < self.graph.len());
        debug_assert!(cur_comm < self.comm_size.len());
        let node_weight = self.graph.sizes[node];
        let weight_without = self.comm_size[cur_comm].saturating_sub(node_weight);

        let mut neighbor_weights: std::collections::BTreeMap<usize, f64> =
            std::collections::BTreeMap::new();
        for &(neighbor, weight) in &self.graph.adj[node] {
            let entry = neighbor_weights
                .entry(self.partition[neighbor])
                .or_insert(0.0);
            *entry += weight;
        }
        let weight_to_cur = neighbor_weights.get(&cur_comm).copied().unwrap_or(0.0);
        let remove_gain =
            -weight_to_cur + self.gamma * (node_weight as f64) * (weight_without as f64);

        let mut best_target: Option<MoveTarget> = None;
        let mut best_score = MoveScore {
            delta: 0.0,
            tie_id: usize::MAX,
        };

        // Consider moving to a fresh singleton community if not already alone.
        if weight_without > 0 && remove_gain > GAIN_EPSILON {
            best_target = Some(MoveTarget::NewSingleton);
            best_score = MoveScore {
                delta: remove_gain,
                tie_id: node,
            };
        }

        // Consider every neighboring community distinct from `cur_comm`.
        for (cand_comm, weight_to_cand) in neighbor_weights {
            if cand_comm == cur_comm {
                continue;
            }
            let delta = remove_gain + weight_to_cand
                - self.gamma * (node_weight as f64) * (self.comm_size[cand_comm] as f64);
            if delta <= GAIN_EPSILON {
                continue;
            }
            let tie_id = match self.comm_members[cand_comm].first() {
                Some(&first) => first,
                None => continue,
            };
            let candidate = MoveScore { delta, tie_id };
            if is_better_candidate(candidate, best_score) {
                best_target = Some(MoveTarget::Existing(cand_comm));
                best_score = candidate;
            }
        }
        if let Some(MoveTarget::Existing(comm)) = best_target {
            debug_assert_ne!(comm, cur_comm);
        }
        best_target
    }
}

/// Phase 2: Deterministic Leiden partition refinement guaranteeing every
/// refined sub-community is internally connected.
fn refine_partition(graph: &WeightedGraph, partition: &[usize], gamma: f64) -> Vec<usize> {
    let n = graph.len();
    let mut refinement = Refinement {
        graph,
        partition,
        gamma,
        refined: (0..n).collect(),
        sub_size: graph.sizes.clone(),
        sub_members: (0..n)
            .map(|node| std::collections::BTreeSet::from([node]))
            .collect(),
    };
    for members in canonical_groups(partition) {
        if members.len() <= 1 {
            continue;
        }
        refinement.refine_community(&members);
    }
    // Refinement keeps every node inside a valid sub-community index.
    debug_assert_eq!(refinement.refined.len(), n);
    debug_assert!(refinement.refined.iter().all(|&sub| sub < n));
    refinement.refined
}

/// Working state for one deterministic Leiden refinement pass.
struct Refinement<'a> {
    graph: &'a WeightedGraph,
    partition: &'a [usize],
    gamma: f64,
    refined: Vec<usize>,
    sub_size: Vec<u64>,
    sub_members: Vec<std::collections::BTreeSet<usize>>,
}

impl Refinement<'_> {
    fn refine_community(&mut self, members: &[usize]) {
        let comm_id = self.partition[members[0]];
        // Callers only refine non-empty communities with one partition label.
        debug_assert!(!members.is_empty());
        debug_assert!(members.iter().all(|&node| self.partition[node] == comm_id));
        let total_weight: u64 = members.iter().map(|&u| self.graph.sizes[u]).sum();

        // Track edge weight from each sub-community T to (C \ T).
        let mut ext_weight: std::collections::BTreeMap<usize, f64> = members
            .iter()
            .map(|&u| {
                let weight_in_c: f64 = self.graph.adj[u]
                    .iter()
                    .filter(|&&(v, _)| self.partition[v] == comm_id)
                    .map(|&(_, w)| w)
                    .sum();
                (u, weight_in_c)
            })
            .collect();

        for &node in members {
            // Traag et al. Algorithm 1: only merge nodes that are still
            // singletons in the refined partition.
            if self.sub_members[self.refined[node]].len() > 1 {
                continue;
            }
            let node_weight = self.graph.sizes[node];
            let node_ext = ext_weight.get(&node).copied().unwrap_or(0.0);
            let node_threshold = self.gamma
                * (node_weight as f64)
                * (total_weight.saturating_sub(node_weight) as f64);
            if node_ext + GAIN_EPSILON < node_threshold {
                continue;
            }

            let mut weight_to_sub: std::collections::BTreeMap<usize, f64> =
                std::collections::BTreeMap::new();
            for &(neighbor, weight) in &self.graph.adj[node] {
                if self.partition[neighbor] != comm_id {
                    continue;
                }
                let target_sub = self.refined[neighbor];
                if target_sub == self.refined[node] {
                    continue;
                }
                let entry = weight_to_sub.entry(target_sub).or_insert(0.0);
                *entry += weight;
            }

            let Some((target_sub, weight_to_target)) =
                self.best_merge((node_weight, total_weight), (&weight_to_sub, &ext_weight))
            else {
                continue;
            };
            let old_sub = self.refined[node];
            let target_ext = ext_weight.entry(target_sub).or_insert(0.0);
            *target_ext = (*target_ext + node_ext - PAIR_DIVISOR * weight_to_target).max(0.0);
            ext_weight.insert(old_sub, 0.0);
            self.sub_size[target_sub] = self.sub_size[target_sub].saturating_add(node_weight);
            self.sub_size[old_sub] = 0;
            self.sub_members[old_sub].remove(&node);
            self.sub_members[target_sub].insert(node);
            self.refined[node] = target_sub;
        }
    }

    fn best_merge(
        &self,
        weights: (u64, u64),
        maps: (
            &std::collections::BTreeMap<usize, f64>,
            &std::collections::BTreeMap<usize, f64>,
        ),
    ) -> Option<(usize, f64)> {
        let (node_weight, total_weight) = weights;
        let (weight_to_sub, ext_weight) = maps;
        let mut best_target: Option<(usize, f64)> = None;
        let mut best_score = MoveScore {
            delta: f64::NEG_INFINITY,
            tie_id: usize::MAX,
        };

        for (&cand_sub, &weight_to_cand) in weight_to_sub {
            if weight_to_cand <= 0.0 {
                continue;
            }
            let candidate_weight = self.sub_size[cand_sub];
            let cand_ext = ext_weight.get(&cand_sub).copied().unwrap_or(0.0);
            let candidate_threshold = self.gamma
                * (candidate_weight as f64)
                * (total_weight.saturating_sub(candidate_weight) as f64);
            if cand_ext + GAIN_EPSILON < candidate_threshold {
                continue;
            }
            let delta =
                weight_to_cand - self.gamma * (node_weight as f64) * (candidate_weight as f64);
            if delta + GAIN_EPSILON < 0.0 {
                continue;
            }
            let tie_id = match self.sub_members[cand_sub].first() {
                Some(&first) => first,
                None => continue,
            };
            let candidate = MoveScore { delta, tie_id };
            if best_target.is_none() || is_better_candidate(candidate, best_score) {
                best_target = Some((cand_sub, weight_to_cand));
                best_score = candidate;
            }
        }
        // A chosen merge target carries positive edge weight into this node's
        // current community.
        if let Some((target, weight)) = best_target {
            debug_assert!(weight > 0.0);
            debug_assert!(weight_to_sub.contains_key(&target));
        }
        best_target
    }
}

/// Phase 3: Aggregate refined sub-communities into super-nodes while lifting
/// the un-refined partition `partition` onto the aggregated graph.
fn aggregate_graph(
    graph: &WeightedGraph,
    partition: &[usize],
    super_groups: &[Vec<usize>],
    super_to_orig: &[Vec<usize>],
) -> (WeightedGraph, Vec<usize>, Vec<Vec<usize>>) {
    let m = super_groups.len();
    let mut node_to_super = vec![0_usize; graph.len()];
    let mut next_sizes = vec![0_u64; m];
    let mut next_orig: Vec<Vec<usize>> = vec![Vec::new(); m];

    // Map old parent community ids to canonical lifted community ids in 0..m.
    let mut parent_to_lifted: std::collections::BTreeMap<usize, usize> =
        std::collections::BTreeMap::new();
    let mut next_partition = vec![0_usize; m];

    for (super_idx, members) in super_groups.iter().enumerate() {
        let parent_comm = partition[members[0]];
        let lifted_comm = *parent_to_lifted.entry(parent_comm).or_insert(super_idx);
        next_partition[super_idx] = lifted_comm;
        for &node in members {
            node_to_super[node] = super_idx;
            next_sizes[super_idx] = next_sizes[super_idx].saturating_add(graph.sizes[node]);
            next_orig[super_idx].extend_from_slice(&super_to_orig[node]);
        }
        next_orig[super_idx].sort_unstable();
    }

    let mut super_pair_weights: std::collections::BTreeMap<(usize, usize), f64> =
        std::collections::BTreeMap::new();
    for (u, neighbors) in graph.adj.iter().enumerate() {
        let su = node_to_super[u];
        for &(v, weight) in neighbors {
            if u >= v {
                continue;
            }
            let sv = node_to_super[v];
            if su == sv {
                continue;
            }
            let pair = if su < sv { (su, sv) } else { (sv, su) };
            let entry = super_pair_weights.entry(pair).or_insert(0.0);
            *entry += weight;
        }
    }

    let mut next_adj: Vec<Vec<(usize, f64)>> = vec![Vec::new(); m];
    for ((su, sv), weight) in super_pair_weights {
        if weight > 0.0 {
            next_adj[su].push((sv, weight));
            next_adj[sv].push((su, weight));
        }
    }
    for neighbors in &mut next_adj {
        neighbors.sort_by_key(|(neighbor, _)| *neighbor);
    }

    // Aggregation maps every original node into one super-node, preserves total
    // weight, and keeps unique sorted neighbour order.
    debug_assert!(node_to_super.iter().all(|&super_idx| super_idx < m));
    debug_assert_eq!(
        next_sizes.iter().sum::<u64>(),
        graph.sizes.iter().sum::<u64>()
    );
    debug_assert!(
        next_adj
            .iter()
            .all(|neighbors| neighbors.windows(2).all(|pair| pair[0].0 < pair[1].0))
    );
    (
        WeightedGraph {
            sizes: next_sizes,
            adj: next_adj,
        },
        next_partition,
        next_orig,
    )
}

/// Group nodes by partition label, ordering groups by their smallest member
/// ascending so super-node indices preserve canonical `RecordId` order.
fn canonical_groups(partition: &[usize]) -> Vec<Vec<usize>> {
    let mut grouped: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for (node, &comm) in partition.iter().enumerate() {
        grouped.entry(comm).or_default().push(node);
    }
    let mut groups: Vec<Vec<usize>> = grouped.into_values().collect();
    groups.sort_by_key(|members| members[0]);
    groups
}

/// Split any community whose induced subgraph is disconnected into its BFS
/// connected components on the original positive-weight graph.
fn split_disconnected_communities(graph: &WeightedGraph, comm: &[usize]) -> Vec<Vec<usize>> {
    let groups = canonical_groups(comm);
    let mut result = Vec::with_capacity(groups.len());
    let mut visited = vec![false; graph.len()];

    for members in groups {
        if members.len() <= 1 {
            result.push(members);
            continue;
        }
        for &seed in &members {
            if !visited[seed] {
                result.push(connected_component(graph, comm, &mut visited, seed));
            }
        }
    }
    // Every node belongs to exactly one returned component.
    debug_assert_eq!(result.iter().map(Vec::len).sum::<usize>(), graph.len());
    debug_assert!(result.iter().all(|component| !component.is_empty()));
    result
}

fn connected_component(
    graph: &WeightedGraph,
    comm: &[usize],
    visited: &mut [bool],
    seed: usize,
) -> Vec<usize> {
    let target_comm = comm[seed];
    // Discovery order doubles as the queue. Each node is enqueued at most once.
    let mut component = vec![seed];
    visited[seed] = true;
    let mut head = 0_usize;
    while let Some(&node) = component.get(head) {
        for &(neighbor, weight) in &graph.adj[node] {
            if weight > 0.0 && comm[neighbor] == target_comm && !visited[neighbor] {
                visited[neighbor] = true;
                component.push(neighbor);
            }
        }
        head = head.saturating_add(1);
    }
    component.sort_unstable();
    component
}

fn compute_cpm(
    graph: &WeightedGraph,
    comm_by_index: &[usize],
    num_comms: usize,
    gamma: f64,
) -> f64 {
    debug_assert!(comm_by_index.iter().all(|&comm| comm < num_comms));
    let mut sizes = vec![0_u64; num_comms];
    let mut internal = vec![0.0_f64; num_comms];
    for (u, &cu) in comm_by_index.iter().enumerate() {
        sizes[cu] = sizes[cu].saturating_add(graph.sizes[u]);
        for &(v, weight) in &graph.adj[u] {
            if u < v && comm_by_index[v] == cu {
                internal[cu] += weight;
            }
        }
    }
    let total = sizes
        .iter()
        .zip(internal.iter())
        .map(|(&n_c, &e_c)| {
            let pairs = (n_c.saturating_mul(n_c.saturating_sub(1)) as f64) / PAIR_DIVISOR;
            e_c - gamma * pairs
        })
        .sum::<f64>();
    debug_assert!(total.is_finite());
    total
}
