//! In-process bounded-arena Interaction Combinator counterfactual provenance
//! evaluator, memoized Rust DAG baseline, Lafont confluence checker, and
//! pre-registered `#5` benchmark kill gate.
//!
//! Evaluates a justification provenance DAG over the exact integer epistemic
//! bottleneck semiring `(u64, ⊕ = max, ⊗ = min, 0 = 0, 1 = 1_000_000)` across
//! `K` simultaneous counterfactual source-retraction scenarios. Every active
//! pair connects two disjoint principal ports, so Lafont's one-step diamond
//! property guarantees schedule-independent normal forms AND identical
//! `interaction_fuel` across arbitrary active-pair reduction orders.
// Octet structural exception: domain-qualified names keep types unambiguous

/// Multiplicative identity of the epistemic bottleneck semiring.
pub const SEMIRING_UNIT: u64 = 1_000_000;

/// Pre-registered speedup threshold (`>= 2.0x` at `K >= 64`) for graduating `#5`.
pub const GATE_MIN_SPEEDUP: f64 = 2.0;

/// Pre-registered minimum counterfactual batch size `K` for the adoption gate.
pub const GATE_MIN_SCENARIOS: u32 = 64;

/// Binary semiring operator for an internal justification node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SemiringOp {
    /// Conjunctive premises: `min(lhs, rhs)` (absorbing `0` on retraction).
    And,
    /// Disjunctive alternative derivations: `max(lhs, rhs)` (identity `0`).
    Or,
}

impl SemiringOp {
    /// Evaluate the exact integer semiring operation.
    pub const fn apply(self, lhs: u64, rhs: u64) -> u64 {
        match self {
            SemiringOp::And => {
                if lhs < rhs {
                    lhs
                } else {
                    rhs
                }
            }
            SemiringOp::Or => {
                if lhs > rhs {
                    lhs
                } else {
                    rhs
                }
            }
        }
    }
}

/// One node in a topologically ordered justification provenance DAG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DagNode {
    /// Canonical source leaf with base epistemic weight (set to `0` when retracted).
    Source { source_index: u32, base_weight: u64 },
    /// Derived gate combining two earlier node indices (`left < id`, `right < id`).
    Gate {
        op: SemiringOp,
        left: u32,
        right: u32,
    },
}

/// Topologically ordered provenance DAG.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvenanceDag {
    pub nodes: Vec<DagNode>,
    pub source_count: u32,
    pub root: u32,
}

/// One batch of `K` counterfactual source-retraction scenarios.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CounterfactualBatch {
    /// Number of counterfactual scenarios (must be a non-zero power of two).
    pub scenario_count: u32,
    /// For each scenario `k`, sorted source indices retracted to `0`.
    pub retracted_per_scenario: Vec<Vec<u32>>,
}

/// Bounds on arena capacity and active-pair interaction fuel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArenaConfig {
    pub max_nodes: u32,
    pub max_fuel: u64,
}

impl ArenaConfig {
    /// Standard bounded arena configuration for counterfactual provenance runs.
    pub const fn standard() -> Self {
        Self {
            max_nodes: 1_000_000,
            max_fuel: 20_000_000,
        }
    }
}

/// Active-pair selection policy for testing Lafont strong confluence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchedulePolicy {
    /// Pop most recently created active pair.
    Lifo,
    /// Pop oldest active pair.
    Fifo,
    /// Deterministic PRNG choice over the active-pair worklist.
    Randomized { seed: u64 },
}

/// Result of reducing a counterfactual provenance net to normal form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InetEvaluation {
    /// Root epistemic weight for each scenario `k in 0..K`.
    pub results: Vec<u64>,
    /// Exact number of active-pair interactions executed.
    pub interaction_fuel: u64,
    /// Peak simultaneously live arena nodes.
    pub peak_live_nodes: u32,
    /// BLAKE3 digest of the canonicalized normal-form tree rooted at `Root`.
    pub normal_form_digest: String,
}

/// Admitted counterfactual result verified against Mneme's supersession bindings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmittedCounterfactual {
    pub evaluation: InetEvaluation,
    pub snapshot_revision: String,
    pub eligibility_generation: u64,
}

/// Summary of randomized Lafont confluence verification.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfluenceReport {
    pub schedules_tested: u32,
    pub interaction_fuel: u64,
    pub normal_form_digest: String,
    pub scenario_count: u32,
    pub parity_mismatches: u32,
}

/// Measured arm latency comparison for one batch size `K`.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GatePoint {
    pub node_count: u32,
    pub scenario_count: u32,
    pub repetitions: u32,
    pub dag_median_us: u64,
    pub inet_median_us: u64,
    pub speedup: f64,
    pub interaction_fuel: u64,
    pub peak_live_nodes: u32,
    pub parity_mismatches: u32,
    pub passes_gate: bool,
}

/// Go/no-go verdict for the pre-registered `#5` counterfactual provenance gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GateVerdict {
    Go,
    NoGo,
}

/// Complete report for the pre-registered `#5` counterfactual benchmark gate.
#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkGateReport {
    pub node_count: u32,
    pub source_count: u32,
    pub repetitions: u32,
    pub points: Vec<GatePoint>,
    pub verdict: GateVerdict,
}

fn u32_as_usize(value: u32) -> usize {
    match usize::try_from(value) {
        Ok(converted) => converted,
        Err(_) => usize::MAX,
    }
}

fn usize_as_u32(value: usize) -> u32 {
    match u32::try_from(value) {
        Ok(converted) => converted,
        Err(_) => u32::MAX,
    }
}

const fn u64_as_u32(value: u64) -> u32 {
    if value > u32::MAX as u64 {
        u32::MAX
    } else {
        value as u32
    }
}

const fn elapsed_nanos_u64(duration: std::time::Duration) -> u64 {
    let raw = duration.as_nanos();
    if raw > u64::MAX as u128 {
        u64::MAX
    } else {
        raw as u64
    }
}

/// Deterministic splitmix64 PRNG (no ambient randomness).
#[derive(Clone, Copy, Debug)]
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_range(&mut self, upper: u64) -> u32 {
        match upper {
            0 | 1 => 0,
            divisor => u64_as_u32(self.next_u64() % divisor),
        }
    }
}

/// Build a deterministic, realistic layered justification DAG with `node_count`
/// total nodes (`source_count` source leaves and `node_count - source_count`
/// internal `And`/`Or` gates with fan-out sharing).
pub fn deterministic_provenance_dag(
    node_count: u32,
    source_count: u32,
    seed: u64,
) -> Result<ProvenanceDag, String> {
    if source_count == 0 || node_count <= source_count {
        return Err("node_count must exceed positive source_count".to_owned());
    }
    let mut rng = SplitMix64::new(seed);
    let mut nodes = Vec::with_capacity(u32_as_usize(node_count));
    push_source_nodes(&mut nodes, &mut rng, source_count);
    push_layered_gates(&mut nodes, &mut rng, node_count);
    Ok(ProvenanceDag {
        nodes,
        source_count,
        root: node_count.saturating_sub(1),
    })
}

fn push_source_nodes(nodes: &mut Vec<DagNode>, rng: &mut SplitMix64, source_count: u32) {
    for idx in 0..source_count {
        let weight = 100_000_u64.saturating_add(rng.next_u64() % 899_999);
        nodes.push(DagNode::Source {
            source_index: idx,
            base_weight: weight,
        });
    }
}

// Build layered justification gates so intermediate derivations have realistic
// multi-consumer sharing and the final root depends broadly on earlier layers.
fn push_layered_gates(nodes: &mut Vec<DagNode>, rng: &mut SplitMix64, node_count: u32) {
    let source_count = usize_as_u32(nodes.len());
    let internal_count = node_count.saturating_sub(source_count);
    for offset in 0..internal_count {
        let id = source_count.saturating_add(offset);
        let window_start = id.saturating_sub(source_count.max(32));
        let span = id.saturating_sub(window_start);
        let left = window_start.saturating_add(rng.next_range(u64::from(span)));
        let mut right = window_start.saturating_add(rng.next_range(u64::from(span)));
        // `id >= 1` always holds here and also proves the modulo divisor nonzero.
        if right == left && id >= 1 {
            right = (left.saturating_add(1)) % id;
        }
        let op = gate_op(offset);
        nodes.push(DagNode::Gate { op, left, right });
    }
}

fn gate_op(offset: u32) -> SemiringOp {
    if offset % 3 == 0 {
        SemiringOp::Or
    } else {
        SemiringOp::And
    }
}

/// Build a deterministic batch of `scenario_count` counterfactual scenarios
/// retracting `retractions_per_scenario` sources per scenario.
pub fn deterministic_counterfactual_batch(
    source_count: u32,
    scenario_count: u32,
    retractions_per_scenario: u32,
    seed: u64,
) -> Result<CounterfactualBatch, String> {
    if scenario_count == 0 || !scenario_count.is_power_of_two() {
        return Err("scenario_count must be a non-zero power of two".to_owned());
    }
    if source_count == 0 {
        return Err("source_count must be positive".to_owned());
    }
    let mut rng = SplitMix64::new(seed);
    // Hot-subset skew models realistic counterfactual queries where scenarios
    // challenge overlapping suspect sources while most of the vault stays fixed.
    let hot_pool = std::num::NonZeroU32::new(source_count / 4).unwrap_or(std::num::NonZeroU32::MIN);
    let retractions = u32_as_usize(retractions_per_scenario);
    let retracted_per_scenario: Vec<Vec<u32>> = (0..scenario_count)
        .map(|scenario| scenario_retractions(scenario, retractions, hot_pool, &mut rng))
        .collect();
    Ok(CounterfactualBatch {
        scenario_count,
        retracted_per_scenario,
    })
}

fn scenario_retractions(
    scenario: u32,
    retractions: usize,
    hot_pool: std::num::NonZeroU32,
    rng: &mut SplitMix64,
) -> Vec<u32> {
    let mut set = std::collections::BTreeSet::new();
    for step in 0..retractions {
        let candidate = if step == 0 {
            scenario % hot_pool
        } else {
            rng.next_range(u64::from(hot_pool.get()))
        };
        set.insert(candidate);
    }
    set.into_iter().collect()
}

/// Fair, idiomatic memoized topological Rust DAG baseline.
///
/// Reuses one contiguous `values` array across all `K` scenarios so each DAG
/// node is computed once per scenario (memoized across all fan-out consumers).
pub fn evaluate_dag_memoized(
    dag: &ProvenanceDag,
    batch: &CounterfactualBatch,
) -> Result<Vec<u64>, String> {
    validate_dag_and_batch(dag, batch)?;
    let base_sources = base_source_weights(dag);
    let mut active_sources = base_sources.clone();
    let mut values = vec![0_u64; dag.nodes.len()];
    let mut results = Vec::with_capacity(batch.retracted_per_scenario.len());
    for retracted in &batch.retracted_per_scenario {
        results.push(evaluate_scenario_memoized(
            dag,
            retracted,
            &base_sources,
            &mut active_sources,
            &mut values,
        ));
    }
    Ok(results)
}

fn base_source_weights(dag: &ProvenanceDag) -> Vec<u64> {
    let mut base_sources = vec![0_u64; u32_as_usize(dag.source_count)];
    for node in &dag.nodes {
        if let DagNode::Source {
            source_index,
            base_weight,
        } = *node
            && let Some(slot) = base_sources.get_mut(u32_as_usize(source_index))
        {
            *slot = base_weight;
        }
    }
    base_sources
}

fn evaluate_scenario_memoized(
    dag: &ProvenanceDag,
    retracted: &[u32],
    base_sources: &[u64],
    active_sources: &mut [u64],
    values: &mut [u64],
) -> u64 {
    active_sources.copy_from_slice(base_sources);
    for &src in retracted {
        if let Some(slot) = active_sources.get_mut(u32_as_usize(src)) {
            *slot = 0;
        }
    }
    for (idx, node) in dag.nodes.iter().enumerate() {
        let value = memoized_node_value(*node, active_sources, values);
        values[idx] = value;
    }
    values.get(u32_as_usize(dag.root)).copied().unwrap_or(0)
}

fn memoized_node_value(node: DagNode, active_sources: &[u64], values: &[u64]) -> u64 {
    match node {
        DagNode::Source { source_index, .. } => node_value(active_sources, source_index),
        DagNode::Gate { op, left, right } => {
            op.apply(node_value(values, left), node_value(values, right))
        }
    }
}

/// Independent reference oracle checking each scenario from scratch.
pub fn evaluate_dag_oracle(
    dag: &ProvenanceDag,
    batch: &CounterfactualBatch,
) -> Result<Vec<u64>, String> {
    validate_dag_and_batch(dag, batch)?;
    let root_idx = u32_as_usize(dag.root);
    let mut results = Vec::with_capacity(batch.retracted_per_scenario.len());
    for retracted in &batch.retracted_per_scenario {
        results.push(evaluate_scenario_oracle(dag, retracted, root_idx));
    }
    Ok(results)
}

/// Evaluate one retraction scenario from scratch, memoizing each node once.
fn evaluate_scenario_oracle(dag: &ProvenanceDag, retracted: &[u32], root_idx: usize) -> u64 {
    let retracted_set: std::collections::BTreeSet<u32> = retracted.iter().copied().collect();
    let mut memo = Vec::with_capacity(dag.nodes.len());
    for node in &dag.nodes {
        let val = match *node {
            DagNode::Source {
                source_index,
                base_weight,
            } => oracle_source_weight(&retracted_set, source_index, base_weight),
            DagNode::Gate { op, left, right } => {
                op.apply(node_value(&memo, left), node_value(&memo, right))
            }
        };
        memo.push(val);
    }
    memo.get(root_idx).copied().unwrap_or(0)
}

fn oracle_source_weight(
    retracted_set: &std::collections::BTreeSet<u32>,
    source_index: u32,
    base_weight: u64,
) -> u64 {
    if retracted_set.contains(&source_index) {
        0
    } else {
        base_weight
    }
}

fn node_value(values: &[u64], index: u32) -> u64 {
    values.get(u32_as_usize(index)).copied().unwrap_or(0)
}

fn validate_dag_and_batch(dag: &ProvenanceDag, batch: &CounterfactualBatch) -> Result<(), String> {
    validate_dag(dag)?;
    validate_batch(batch)
}

fn validate_dag(dag: &ProvenanceDag) -> Result<(), String> {
    if dag.nodes.is_empty() {
        return Err("provenance DAG must not be empty".to_owned());
    }
    let root_idx = u32_as_usize(dag.root);
    if root_idx >= dag.nodes.len() {
        return Err("provenance DAG root index out of range".to_owned());
    }
    for (idx, node) in dag.nodes.iter().enumerate() {
        validate_dag_node(idx, *node, dag.source_count)?;
    }
    Ok(())
}

fn validate_dag_node(idx: usize, node: DagNode, source_count: u32) -> Result<(), String> {
    match node {
        DagNode::Source { source_index, .. } => {
            if source_index >= source_count {
                return Err("source_index out of range".to_owned());
            }
        }
        DagNode::Gate { left, right, .. } => {
            let left_idx = u32_as_usize(left);
            let right_idx = u32_as_usize(right);
            if left_idx >= idx || right_idx >= idx {
                return Err("provenance DAG is not topologically ordered".to_owned());
            }
        }
    }
    Ok(())
}

fn validate_batch(batch: &CounterfactualBatch) -> Result<(), String> {
    if batch.scenario_count == 0 || !batch.scenario_count.is_power_of_two() {
        return Err("scenario_count must be a non-zero power of two".to_owned());
    }
    if batch.retracted_per_scenario.len() != u32_as_usize(batch.scenario_count) {
        return Err("retracted_per_scenario length does not match scenario_count".to_owned());
    }
    Ok(())
}

/// One port endpoint in the bounded interaction-combinator arena.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Port {
    node: u32,
    slot: u8,
}

const NULL_PORT: Port = Port {
    node: u32::MAX,
    slot: 0,
};

/// Lafont Interaction Combinators (`Con`/`Dup`/`Era`) extended with exact
/// epistemic semiring agents (`Val`/`Op2`/`Op1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Agent {
    Free,
    Root,
    Era,
    Con { label: u32 },
    Dup { label: u32 },
    Val { value: u64 },
    Op2 { op: SemiringOp },
    Op1 { op: SemiringOp, lhs: u64 },
}

#[derive(Clone, Copy, Debug)]
struct ArenaNode {
    agent: Agent,
    ports: [Port; 3],
}

/// Bounded-arena Interaction Combinator machine.
struct Arena {
    nodes: Vec<ArenaNode>,
    free: Vec<u32>,
    active_pairs: std::collections::VecDeque<(u32, u32)>,
    live_nodes: u32,
    peak_live_nodes: u32,
    fuel: u64,
    config: ArenaConfig,
}

impl Arena {
    fn new(config: ArenaConfig) -> Self {
        Self {
            nodes: Vec::with_capacity(u32_as_usize(config.max_nodes.min(4096))),
            free: Vec::new(),
            active_pairs: std::collections::VecDeque::new(),
            live_nodes: 0,
            peak_live_nodes: 0,
            fuel: 0,
            config,
        }
    }

    fn alloc(&mut self, agent: Agent) -> Result<u32, String> {
        let id = if let Some(recycled) = self.free.pop() {
            let idx = u32_as_usize(recycled);
            if let Some(slot) = self.nodes.get_mut(idx) {
                slot.agent = agent;
                slot.ports = [NULL_PORT; 3];
            }
            recycled
        } else {
            let next_id = u32::try_from(self.nodes.len())
                .map_err(|_| "arena node index overflow".to_owned())?;
            if next_id >= self.config.max_nodes {
                return Err("bounded interaction-net arena capacity exceeded".to_owned());
            }
            self.nodes.push(ArenaNode {
                agent,
                ports: [NULL_PORT; 3],
            });
            next_id
        };
        self.live_nodes = self.live_nodes.saturating_add(1);
        if self.live_nodes > self.peak_live_nodes {
            self.peak_live_nodes = self.live_nodes;
        }
        Ok(id)
    }

    fn release(&mut self, id: u32) -> ArenaNode {
        let idx = u32_as_usize(id);
        let prev = self.nodes[idx];
        self.nodes[idx].agent = Agent::Free;
        self.nodes[idx].ports = [NULL_PORT; 3];
        self.free.push(id);
        self.live_nodes = self.live_nodes.saturating_sub(1);
        prev
    }

    fn connect(&mut self, a: Port, b: Port) {
        let a_idx = u32_as_usize(a.node);
        let b_idx = u32_as_usize(b.node);
        self.nodes[a_idx].ports[usize::from(a.slot)] = b;
        self.nodes[b_idx].ports[usize::from(b.slot)] = a;
        if a.slot == 0
            && b.slot == 0
            && self.nodes[a_idx].agent != Agent::Root
            && self.nodes[b_idx].agent != Agent::Root
        {
            let pair = if a.node < b.node {
                (a.node, b.node)
            } else {
                (b.node, a.node)
            };
            self.active_pairs.push_back(pair);
        }
    }

    fn reduce_all(&mut self, schedule: SchedulePolicy) -> Result<(), String> {
        let mut rng = match schedule {
            SchedulePolicy::Randomized { seed } => SplitMix64::new(seed),
            SchedulePolicy::Lifo | SchedulePolicy::Fifo => SplitMix64::new(0),
        };
        while !self.active_pairs.is_empty() {
            let Some((a, b)) = self.next_active_pair(schedule, &mut rng) else {
                break;
            };
            let Some(fuel) = mneme_kernel::budget::charge(self.fuel, 1, self.config.max_fuel)
            else {
                return Err("interaction fuel budget exhausted".to_owned());
            };
            self.fuel = fuel;
            self.interact(a, b)?;
        }
        Ok(())
    }

    fn next_active_pair(
        &mut self,
        schedule: SchedulePolicy,
        rng: &mut SplitMix64,
    ) -> Option<(u32, u32)> {
        match schedule {
            SchedulePolicy::Lifo => self.active_pairs.pop_back(),
            SchedulePolicy::Fifo => self.active_pairs.pop_front(),
            SchedulePolicy::Randomized { .. } => {
                let len = u32::try_from(self.active_pairs.len()).unwrap_or(1);
                let pick = u32_as_usize(rng.next_range(u64::from(len)));
                self.active_pairs.swap_remove_back(pick)
            }
        }
    }

    fn interact(&mut self, a_id: u32, b_id: u32) -> Result<(), String> {
        let node_a = self.release(a_id);
        let node_b = self.release(b_id);
        match (node_a.agent, node_b.agent) {
            (Agent::Era, other) => self.interact_era(other, node_b.ports),
            (other, Agent::Era) => self.interact_era(other, node_a.ports),
            (Agent::Con { label: l1 }, Agent::Con { label: l2 }) => self.interact_combinators(
                Agent::Con { label: l1 },
                node_a.ports,
                Agent::Con { label: l2 },
                node_b.ports,
                l1 == l2,
            ),
            (Agent::Dup { label: l1 }, Agent::Dup { label: l2 }) => self.interact_combinators(
                Agent::Dup { label: l1 },
                node_a.ports,
                Agent::Dup { label: l2 },
                node_b.ports,
                l1 == l2,
            ),
            (Agent::Con { label: l1 }, Agent::Dup { label: l2 }) => self.interact_combinators(
                Agent::Con { label: l1 },
                node_a.ports,
                Agent::Dup { label: l2 },
                node_b.ports,
                false,
            ),
            (Agent::Dup { label: l1 }, Agent::Con { label: l2 }) => self.interact_combinators(
                Agent::Dup { label: l1 },
                node_a.ports,
                Agent::Con { label: l2 },
                node_b.ports,
                false,
            ),
            (Agent::Val { value }, Agent::Dup { .. } | Agent::Con { .. }) => {
                self.broadcast_value(value, node_b.ports[1], node_b.ports[2])
            }
            (Agent::Dup { .. } | Agent::Con { .. }, Agent::Val { value }) => {
                self.broadcast_value(value, node_a.ports[1], node_a.ports[2])
            }
            (Agent::Val { value }, Agent::Op2 { op }) => {
                self.interact_val_op2(value, op, node_b.ports[1], node_b.ports[2])
            }
            (Agent::Op2 { op }, Agent::Val { value }) => {
                self.interact_val_op2(value, op, node_a.ports[1], node_a.ports[2])
            }
            (Agent::Val { value: rhs }, Agent::Op1 { op, lhs }) => {
                self.interact_val_op1(op, lhs, rhs, node_b.ports[1])
            }
            (Agent::Op1 { op, lhs }, Agent::Val { value: rhs }) => {
                self.interact_val_op1(op, lhs, rhs, node_a.ports[1])
            }
            (Agent::Con { label }, Agent::Op2 { op }) => {
                self.distribute_con_op2(label, node_a.ports, op, node_b.ports)
            }
            (Agent::Op2 { op }, Agent::Con { label }) => {
                self.distribute_con_op2(label, node_b.ports, op, node_a.ports)
            }
            (Agent::Con { label }, Agent::Op1 { op, lhs }) => {
                self.distribute_con_op1(label, node_a.ports, op, lhs, node_b.ports[1])
            }
            (Agent::Op1 { op, lhs }, Agent::Con { label }) => {
                self.distribute_con_op1(label, node_b.ports, op, lhs, node_a.ports[1])
            }
            (left, right) => Err(format!(
                "unsupported interaction-net active pair: {left:?} <-> {right:?}"
            )),
        }
    }

    fn interact_era(&mut self, other: Agent, other_ports: [Port; 3]) -> Result<(), String> {
        match other {
            Agent::Era | Agent::Val { .. } => Ok(()),
            Agent::Op1 { .. } => {
                let e1 = self.alloc(Agent::Era)?;
                self.connect(Port { node: e1, slot: 0 }, other_ports[1]);
                Ok(())
            }
            Agent::Con { .. } | Agent::Dup { .. } | Agent::Op2 { .. } => {
                let e1 = self.alloc(Agent::Era)?;
                let e2 = self.alloc(Agent::Era)?;
                self.connect(Port { node: e1, slot: 0 }, other_ports[1]);
                self.connect(Port { node: e2, slot: 0 }, other_ports[2]);
                Ok(())
            }
            Agent::Free | Agent::Root => Err("invalid Era active pair".to_owned()),
        }
    }

    fn interact_combinators(
        &mut self,
        agent_a: Agent,
        ports_a: [Port; 3],
        agent_b: Agent,
        ports_b: [Port; 3],
        is_annihilate: bool,
    ) -> Result<(), String> {
        if is_annihilate {
            self.connect(ports_a[1], ports_b[1]);
            self.connect(ports_a[2], ports_b[2]);
            return Ok(());
        }
        // Standard Lafont 4-node commutation diamond.
        let a1 = self.alloc(agent_a)?;
        let a2 = self.alloc(agent_a)?;
        let b1 = self.alloc(agent_b)?;
        let b2 = self.alloc(agent_b)?;
        self.connect(Port { node: a1, slot: 0 }, ports_b[1]);
        self.connect(Port { node: a2, slot: 0 }, ports_b[2]);
        self.connect(Port { node: b1, slot: 0 }, ports_a[1]);
        self.connect(Port { node: b2, slot: 0 }, ports_a[2]);
        self.connect(Port { node: a1, slot: 1 }, Port { node: b1, slot: 1 });
        self.connect(Port { node: a1, slot: 2 }, Port { node: b2, slot: 1 });
        self.connect(Port { node: a2, slot: 1 }, Port { node: b1, slot: 2 });
        self.connect(Port { node: a2, slot: 2 }, Port { node: b2, slot: 2 });
        Ok(())
    }

    fn broadcast_value(&mut self, value: u64, out1: Port, out2: Port) -> Result<(), String> {
        let v1 = self.alloc(Agent::Val { value })?;
        let v2 = self.alloc(Agent::Val { value })?;
        self.connect(Port { node: v1, slot: 0 }, out1);
        self.connect(Port { node: v2, slot: 0 }, out2);
        Ok(())
    }

    fn interact_val_op2(
        &mut self,
        lhs: u64,
        op: SemiringOp,
        right_in: Port,
        out: Port,
    ) -> Result<(), String> {
        // Absorbing elements short-circuit soundly via Lafont Era erasure.
        let absorbing = match op {
            SemiringOp::And if lhs == 0 => Some(0_u64),
            SemiringOp::Or if lhs == SEMIRING_UNIT => Some(SEMIRING_UNIT),
            SemiringOp::And | SemiringOp::Or => None,
        };
        if let Some(absorbed) = absorbing {
            let era = self.alloc(Agent::Era)?;
            let val = self.alloc(Agent::Val { value: absorbed })?;
            self.connect(Port { node: era, slot: 0 }, right_in);
            self.connect(Port { node: val, slot: 0 }, out);
            return Ok(());
        }
        let op1 = self.alloc(Agent::Op1 { op, lhs })?;
        self.connect(Port { node: op1, slot: 0 }, right_in);
        self.connect(Port { node: op1, slot: 1 }, out);
        Ok(())
    }

    fn interact_val_op1(
        &mut self,
        op: SemiringOp,
        lhs: u64,
        rhs: u64,
        out: Port,
    ) -> Result<(), String> {
        let result = op.apply(lhs, rhs);
        let val = self.alloc(Agent::Val { value: result })?;
        self.connect(Port { node: val, slot: 0 }, out);
        Ok(())
    }

    fn distribute_con_op2(
        &mut self,
        label: u32,
        con_ports: [Port; 3],
        op: SemiringOp,
        op_ports: [Port; 3],
    ) -> Result<(), String> {
        // Matching-label `Con(label)` demultiplexes `right_in`: annihilates
        // matching `Con(label)`, commutes other dimensions, broadcasts `Val`.
        let demux = self.alloc(Agent::Con { label })?;
        let op_left = self.alloc(Agent::Op2 { op })?;
        let op_right = self.alloc(Agent::Op2 { op })?;
        let out_con = self.alloc(Agent::Con { label })?;

        self.connect(
            Port {
                node: demux,
                slot: 0,
            },
            op_ports[1],
        );
        self.connect(
            Port {
                node: op_left,
                slot: 0,
            },
            con_ports[1],
        );
        self.connect(
            Port {
                node: op_left,
                slot: 1,
            },
            Port {
                node: demux,
                slot: 1,
            },
        );
        self.connect(
            Port {
                node: op_left,
                slot: 2,
            },
            Port {
                node: out_con,
                slot: 1,
            },
        );
        self.connect(
            Port {
                node: op_right,
                slot: 0,
            },
            con_ports[2],
        );
        self.connect(
            Port {
                node: op_right,
                slot: 1,
            },
            Port {
                node: demux,
                slot: 2,
            },
        );
        self.connect(
            Port {
                node: op_right,
                slot: 2,
            },
            Port {
                node: out_con,
                slot: 2,
            },
        );
        self.connect(
            Port {
                node: out_con,
                slot: 0,
            },
            op_ports[2],
        );
        Ok(())
    }

    fn distribute_con_op1(
        &mut self,
        label: u32,
        con_ports: [Port; 3],
        op: SemiringOp,
        lhs: u64,
        out: Port,
    ) -> Result<(), String> {
        let op_left = self.alloc(Agent::Op1 { op, lhs })?;
        let op_right = self.alloc(Agent::Op1 { op, lhs })?;
        let out_con = self.alloc(Agent::Con { label })?;
        self.connect(
            Port {
                node: op_left,
                slot: 0,
            },
            con_ports[1],
        );
        self.connect(
            Port {
                node: op_left,
                slot: 1,
            },
            Port {
                node: out_con,
                slot: 1,
            },
        );
        self.connect(
            Port {
                node: op_right,
                slot: 0,
            },
            con_ports[2],
        );
        self.connect(
            Port {
                node: op_right,
                slot: 1,
            },
            Port {
                node: out_con,
                slot: 2,
            },
        );
        self.connect(
            Port {
                node: out_con,
                slot: 0,
            },
            out,
        );
        Ok(())
    }
}

/// Compile a provenance DAG + counterfactual retraction batch into the bounded
/// Interaction Combinator arena, reduce under `schedule`, and read back the
/// normal form and exact `interaction_fuel`.
pub fn evaluate_inet_counterfactual(
    dag: &ProvenanceDag,
    batch: &CounterfactualBatch,
    config: ArenaConfig,
    schedule: SchedulePolicy,
) -> Result<InetEvaluation, String> {
    validate_dag_and_batch(dag, batch)?;
    let mut arena = Arena::new(config);
    let root = arena.alloc(Agent::Root)?;
    let fanout = compute_fanouts(dag);
    let source_profiles = build_source_profiles(dag, batch);
    let mut consumer_ports: Vec<Vec<Port>> = vec![Vec::new(); dag.nodes.len()];
    let root_idx = u32_as_usize(dag.root);
    consumer_ports[root_idx].push(Port {
        node: root,
        slot: 0,
    });

    // Allocate one producer port per DAG node (topologically), wiring fan-out
    // `Dup` trees or `Era` nodes for every node's consumers.
    let mut gate_nodes: Vec<Option<u32>> = vec![None; dag.nodes.len()];
    for (idx, node) in dag.nodes.iter().enumerate() {
        if let DagNode::Gate { op, left, right } = *node {
            let gate_id = arena.alloc(Agent::Op2 { op })?;
            gate_nodes[idx] = Some(gate_id);
            let left_idx = u32_as_usize(left);
            let right_idx = u32_as_usize(right);
            consumer_ports[left_idx].push(Port {
                node: gate_id,
                slot: 0,
            });
            consumer_ports[right_idx].push(Port {
                node: gate_id,
                slot: 1,
            });
        }
    }

    for (idx, node) in dag.nodes.iter().enumerate() {
        let producer = match *node {
            DagNode::Source { source_index, .. } => {
                let profile = &source_profiles[u32_as_usize(source_index)];
                build_compressed_con_tree(&mut arena, profile, 0)?
            }
            DagNode::Gate { .. } => {
                let Some(gate_id) = gate_nodes[idx] else {
                    return Err("internal gate allocation missing".to_owned());
                };
                Port {
                    node: gate_id,
                    slot: 2,
                }
            }
        };
        let consumers = &consumer_ports[idx];
        debug_assert_eq!(consumers.len(), fanout[idx]);
        wire_fanout(&mut arena, producer, consumers, usize_as_u32(idx))?;
    }

    arena.reduce_all(schedule)?;
    let start = arena.nodes[u32_as_usize(root)].ports[0];
    let (results, normal_form_digest) = readback_root(&arena, start, batch.scenario_count)?;
    Ok(InetEvaluation {
        results,
        interaction_fuel: arena.fuel,
        peak_live_nodes: arena.peak_live_nodes,
        normal_form_digest,
    })
}

fn compute_fanouts(dag: &ProvenanceDag) -> Vec<usize> {
    let mut fanout = vec![0_usize; dag.nodes.len()];
    let root_idx = u32_as_usize(dag.root);
    if let Some(slot) = fanout.get_mut(root_idx) {
        *slot = slot.saturating_add(1);
    }
    for node in &dag.nodes {
        if let DagNode::Gate { left, right, .. } = *node {
            if let Some(slot) = fanout.get_mut(u32_as_usize(left)) {
                *slot = slot.saturating_add(1);
            }
            if let Some(slot) = fanout.get_mut(u32_as_usize(right)) {
                *slot = slot.saturating_add(1);
            }
        }
    }
    fanout
}

fn build_source_profiles(dag: &ProvenanceDag, batch: &CounterfactualBatch) -> Vec<Vec<u64>> {
    let base_weights = base_source_weights(dag);
    let scenario_len = u32_as_usize(batch.scenario_count);
    let mut profiles: Vec<Vec<u64>> = base_weights
        .iter()
        .map(|&weight| vec![weight; scenario_len])
        .collect();
    for (scenario_idx, retracted) in batch.retracted_per_scenario.iter().enumerate() {
        for &src in retracted {
            clear_profile_cell(&mut profiles, src, scenario_idx);
        }
    }
    profiles
}

fn clear_profile_cell(profiles: &mut [Vec<u64>], src: u32, scenario_idx: usize) {
    if let Some(profile) = profiles.get_mut(u32_as_usize(src))
        && let Some(cell) = profile.get_mut(scenario_idx)
    {
        *cell = 0;
    }
}

/// Build a compressed binary `Con(level)` tree iteratively: any slice where all
/// scenarios share one value collapses to a single shared `Val(v)` node!
fn build_compressed_con_tree(
    arena: &mut Arena,
    values: &[u64],
    start_level: u32,
) -> Result<Port, String> {
    enum Step<'a> {
        Emit(&'a [u64], u32),
        Join(u32),
    }
    let mut stack = vec![Step::Emit(values, start_level)];
    // One output per leaf of the split tree: exactly `values.len()` for a
    // non-empty input, and the single empty-slice leaf otherwise.
    let mut outputs: Vec<Port> = Vec::with_capacity(values.len().max(1));
    while let Some(step) = stack.pop() {
        match step {
            Step::Emit(slice, level) => {
                if slice.is_empty() {
                    let v = arena.alloc(Agent::Val { value: 0 })?;
                    outputs.push(Port { node: v, slot: 0 });
                    continue;
                }
                let first = slice[0];
                if slice.iter().all(|&val| val == first) {
                    let v = arena.alloc(Agent::Val { value: first })?;
                    outputs.push(Port { node: v, slot: 0 });
                    continue;
                }
                let mid = slice.len() / 2;
                let (left, right) = slice.split_at(mid);
                stack.push(Step::Join(level));
                stack.push(Step::Emit(right, level.saturating_add(1)));
                stack.push(Step::Emit(left, level.saturating_add(1)));
            }
            Step::Join(level) => {
                let Some(right_port) = outputs.pop() else {
                    return Err("missing right Con child".to_owned());
                };
                let Some(left_port) = outputs.pop() else {
                    return Err("missing left Con child".to_owned());
                };
                let con = arena.alloc(Agent::Con { label: level })?;
                arena.connect(Port { node: con, slot: 1 }, left_port);
                arena.connect(Port { node: con, slot: 2 }, right_port);
                outputs.push(Port { node: con, slot: 0 });
            }
        }
    }
    outputs
        .pop()
        .ok_or_else(|| "compressed Con tree produced no root".to_owned())
}

/// Wire one producer port to `0`, `1`, or `N > 1` consumers via `Era` or a
/// balanced binary `Dup` fan-out tree.
fn wire_fanout(
    arena: &mut Arena,
    producer: Port,
    consumers: &[Port],
    dup_label: u32,
) -> Result<(), String> {
    if consumers.is_empty() {
        let era = arena.alloc(Agent::Era)?;
        arena.connect(producer, Port { node: era, slot: 0 });
        return Ok(());
    }
    if consumers.len() == 1 {
        arena.connect(producer, consumers[0]);
        return Ok(());
    }
    let mut frontier = vec![producer];
    let mut next_consumer = 0_usize;
    let total = consumers.len();
    while frontier.len().saturating_add(next_consumer) < total {
        let Some(current) = frontier.pop() else {
            break;
        };
        let dup = arena.alloc(Agent::Dup { label: dup_label })?;
        arena.connect(current, Port { node: dup, slot: 0 });
        frontier.push(Port { node: dup, slot: 2 });
        frontier.push(Port { node: dup, slot: 1 });
    }
    for (source, &target) in frontier.into_iter().zip(consumers.iter()) {
        arena.connect(source, target);
        next_consumer = next_consumer.saturating_add(1);
    }
    Ok(())
}

/// Read back the normal-form `Con`/`Val` tree rooted at `start`, filling the
/// `scenario_count`-element result vector AND computing a canonical BLAKE3
/// digest of the normal-form tree structure.
fn readback_root(
    arena: &Arena,
    start: Port,
    scenario_count: u32,
) -> Result<(Vec<u64>, String), String> {
    let scenario_len = u32_as_usize(scenario_count);
    let depth_bits = scenario_count.trailing_zeros();
    let mut results = vec![0_u64; scenario_len];
    let mut hasher = blake3::Hasher::new();

    // Iterative DFS walking the normal-form tree rooted at `start`.
    let mut stack: Vec<(Port, u32, u32)> = vec![(start, 0_u32, 0_u32)];
    while let Some((port, mask, pattern)) = stack.pop() {
        if port.node == u32::MAX {
            return Err("dangling port in interaction-net normal form".to_owned());
        }
        let node = arena.nodes[u32_as_usize(port.node)];
        match node.agent {
            Agent::Val { value } => {
                hasher.update(b"V");
                hasher.update(&value.to_le_bytes());
                for (scenario, cell) in results.iter_mut().enumerate() {
                    let s_bits = usize_as_u32(scenario);
                    if (s_bits & mask) == pattern {
                        *cell = value;
                    }
                }
            }
            Agent::Con { label } => {
                if label >= depth_bits {
                    return Err("Con label exceeds scenario depth".to_owned());
                }
                hasher.update(b"C");
                hasher.update(&label.to_le_bytes());
                let bit = 1_u32 << (depth_bits.saturating_sub(1).saturating_sub(label));
                let next_mask = mask | bit;
                // Push right first so left is popped first (canonical DFS order).
                stack.push((node.ports[2], next_mask, pattern | bit));
                stack.push((node.ports[1], next_mask, pattern));
            }
            other => {
                return Err(format!("non-normal agent at readback root: {other:?}"));
            }
        }
    }
    Ok((results, hasher.finalize().to_hex().to_string()))
}

/// Admit a counterfactual INet evaluation against Mneme's snapshot, schema,
/// authorization, and erasure supersession bindings (preserving
/// [`super::consumer::decision::superseded`]).
pub fn admit_counterfactual_batch(
    bound: &super::consumer::request::Bindings,
    current: &super::consumer::request::Bindings,
    evaluation: InetEvaluation,
) -> Result<AdmittedCounterfactual, super::consumer::decision::Refusal> {
    if bound.snapshot.workspace != current.snapshot.workspace {
        return Err(super::consumer::decision::Refusal::ForeignWorkspace);
    }
    let stale = super::consumer::decision::superseded(bound, current);
    if !stale.is_empty() {
        return Err(super::consumer::decision::Refusal::Superseded(stale));
    }
    Ok(AdmittedCounterfactual {
        evaluation,
        snapshot_revision: current.snapshot.revision.clone(),
        eligibility_generation: current.erasure.eligibility_generation,
    })
}

/// Verify Lafont's strong confluence (one-step diamond property) across
/// `schedules` distinct active-pair reduction orders, asserting identical
/// results, identical normal-form digest, identical `interaction_fuel`, and
/// zero parity drift against the independent DAG oracle.
pub fn verify_lafont_confluence(
    dag: &ProvenanceDag,
    batch: &CounterfactualBatch,
    config: ArenaConfig,
    schedules: u32,
) -> Result<ConfluenceReport, String> {
    if schedules == 0 {
        return Err("schedules must be positive".to_owned());
    }
    let oracle = evaluate_dag_oracle(dag, batch)?;
    let baseline = evaluate_inet_counterfactual(dag, batch, config, SchedulePolicy::Lifo)?;
    let confluence_baseline = ConfluenceBaseline {
        oracle: &oracle,
        run: &baseline,
    };
    let parity_mismatches = verify_schedules(dag, batch, config, schedules, &confluence_baseline)?;
    Ok(ConfluenceReport {
        schedules_tested: schedules,
        interaction_fuel: baseline.interaction_fuel,
        normal_form_digest: baseline.normal_form_digest,
        scenario_count: batch.scenario_count,
        parity_mismatches,
    })
}

fn schedule_policy(idx: u32) -> SchedulePolicy {
    match idx {
        0 => SchedulePolicy::Lifo,
        1 => SchedulePolicy::Fifo,
        _ => SchedulePolicy::Randomized {
            seed: 0x517c_c1b7_2722_0a95_u64.wrapping_add(u64::from(idx)),
        },
    }
}

fn verify_schedules(
    dag: &ProvenanceDag,
    batch: &CounterfactualBatch,
    config: ArenaConfig,
    schedules: u32,
    baseline: &ConfluenceBaseline<'_>,
) -> Result<u32, String> {
    let mut parity_mismatches = baseline_parity(baseline)?;
    for idx in 0..schedules {
        let run = evaluate_inet_counterfactual(dag, batch, config, schedule_policy(idx))?;
        parity_mismatches =
            parity_mismatches.saturating_add(count_mismatches(&run.results, baseline.oracle));
        check_schedule_confluence(idx, &run, baseline.run)?;
    }
    Ok(parity_mismatches)
}

struct ConfluenceBaseline<'a> {
    oracle: &'a [u64],
    run: &'a InetEvaluation,
}

fn baseline_parity(baseline: &ConfluenceBaseline<'_>) -> Result<u32, String> {
    let mismatches = count_mismatches(&baseline.run.results, baseline.oracle);
    if mismatches > 0 {
        return Err(format!(
            "INet baseline had {mismatches} parity mismatches vs DAG oracle"
        ));
    }
    Ok(mismatches)
}

fn check_schedule_confluence(
    idx: u32,
    run: &InetEvaluation,
    baseline: &InetEvaluation,
) -> Result<(), String> {
    if run.results != baseline.results {
        return Err(format!(
            "confluence violation on schedule {idx}: normal-form results differ"
        ));
    }
    if run.normal_form_digest != baseline.normal_form_digest {
        return Err(format!(
            "confluence violation on schedule {idx}: normal-form tree digest differs"
        ));
    }
    if run.interaction_fuel != baseline.interaction_fuel {
        return Err(format!(
            "confluence violation on schedule {idx}: interaction_fuel {} != {}",
            run.interaction_fuel, baseline.interaction_fuel
        ));
    }
    Ok(())
}

fn count_mismatches(left: &[u64], right: &[u64]) -> u32 {
    let mut mismatches = 0_u32;
    for (&a, &b) in left.iter().zip(right.iter()) {
        if a != b {
            mismatches = mismatches.saturating_add(1);
        }
    }
    mismatches
}

/// Execute the pre-registered `#5` counterfactual provenance benchmark gate
/// across `scenario_counts` (e.g. `500`-node DAG x `K in {16, 64, 256}`).
pub fn run_benchmark_gate(
    node_count: u32,
    source_count: u32,
    scenario_counts: &[u32],
    repetitions: u32,
) -> Result<BenchmarkGateReport, String> {
    if repetitions == 0 {
        return Err("repetitions must be positive".to_owned());
    }
    let dag = deterministic_provenance_dag(node_count, source_count, 0x05_c0de_2026)?;
    let config = ArenaConfig::standard();
    let mut points = Vec::with_capacity(scenario_counts.len());
    let mut gate_points_seen = 0_u32;
    let mut has_all_gate_points_passed = true;
    let mut dag_samples_ns: Vec<u64> = Vec::with_capacity(u32_as_usize(repetitions));
    let mut inet_samples_ns: Vec<u64> = Vec::with_capacity(u32_as_usize(repetitions));
    let spec = GateSpec {
        node_count,
        repetitions,
    };
    for &scenario_count in scenario_counts {
        let batch = deterministic_counterfactual_batch(
            source_count,
            scenario_count,
            2,
            0x05_ba7c_0000_u64.saturating_add(u64::from(scenario_count)),
        )?;
        let oracle = evaluate_dag_oracle(&dag, &batch)?;
        dag_samples_ns.clear();
        inet_samples_ns.clear();
        let mut parity_mismatches = 0_u32;
        let mut interaction_fuel = 0_u64;
        let mut peak_live_nodes = 0_u32;

        // Warm-up run for both arms before timing.
        let _ = evaluate_dag_memoized(&dag, &batch)?;
        let _ = evaluate_inet_counterfactual(&dag, &batch, config, SchedulePolicy::Lifo)?;

        for _ in 0..repetitions {
            let (dag_ns, inet_ns, mismatches, fuel, peak) =
                time_repetition(&dag, &batch, &oracle, config)?;
            dag_samples_ns.push(dag_ns);
            inet_samples_ns.push(inet_ns);
            parity_mismatches = parity_mismatches.saturating_add(mismatches);
            interaction_fuel = fuel;
            peak_live_nodes = peak;
        }
        dag_samples_ns.sort_unstable();
        inet_samples_ns.sort_unstable();
        let arms = GateArms {
            dag_samples_ns: &dag_samples_ns,
            inet_samples_ns: &inet_samples_ns,
            parity_mismatches,
            interaction_fuel,
            peak_live_nodes,
        };
        let point = scenario_gate_point(&spec, scenario_count, &arms);
        if scenario_count >= GATE_MIN_SCENARIOS {
            gate_points_seen = gate_points_seen.saturating_add(1);
            if !point.passes_gate {
                has_all_gate_points_passed = false;
            }
        }
        points.push(point);
    }
    let verdict = if gate_points_seen > 0 && has_all_gate_points_passed {
        GateVerdict::Go
    } else {
        GateVerdict::NoGo
    };
    Ok(BenchmarkGateReport {
        node_count,
        source_count,
        repetitions,
        points,
        verdict,
    })
}

struct GateSpec {
    node_count: u32,
    repetitions: u32,
}

struct GateArms<'a> {
    dag_samples_ns: &'a [u64],
    inet_samples_ns: &'a [u64],
    parity_mismatches: u32,
    interaction_fuel: u64,
    peak_live_nodes: u32,
}

fn median_nanos(samples: &[u64]) -> u64 {
    samples[samples.len() / 2]
}

fn speedup_ratio(arms: &GateArms<'_>) -> f64 {
    let inet_med_ns = median_nanos(arms.inet_samples_ns);
    if inet_med_ns == 0 {
        0.0
    } else {
        (median_nanos(arms.dag_samples_ns) as f64) / (inet_med_ns as f64)
    }
}

fn scenario_gate_point(spec: &GateSpec, scenario_count: u32, arms: &GateArms<'_>) -> GatePoint {
    let speedup = speedup_ratio(arms);
    GatePoint {
        node_count: spec.node_count,
        scenario_count,
        repetitions: spec.repetitions,
        dag_median_us: median_nanos(arms.dag_samples_ns) / 1_000,
        inet_median_us: median_nanos(arms.inet_samples_ns) / 1_000,
        speedup,
        interaction_fuel: arms.interaction_fuel,
        peak_live_nodes: arms.peak_live_nodes,
        parity_mismatches: arms.parity_mismatches,
        passes_gate: arms.parity_mismatches == 0 && speedup >= GATE_MIN_SPEEDUP,
    }
}

#[allow(unknown_lints, ambient_clock)] // benchmark harness measures real wall-clock duration
fn time_repetition(
    dag: &ProvenanceDag,
    batch: &CounterfactualBatch,
    oracle: &[u64],
    config: ArenaConfig,
) -> Result<(u64, u64, u32, u64, u32), String> {
    let dag_start = std::time::Instant::now();
    let dag_out = evaluate_dag_memoized(dag, batch)?;
    let dag_ns = elapsed_nanos_u64(dag_start.elapsed());
    let mut parity_mismatches = count_mismatches(&dag_out, oracle);

    let inet_start = std::time::Instant::now();
    let inet_out = evaluate_inet_counterfactual(dag, batch, config, SchedulePolicy::Lifo)?;
    let inet_ns = elapsed_nanos_u64(inet_start.elapsed());
    parity_mismatches =
        parity_mismatches.saturating_add(count_mismatches(&inet_out.results, oracle));
    Ok((
        dag_ns,
        inet_ns,
        parity_mismatches,
        inet_out.interaction_fuel,
        inet_out.peak_live_nodes,
    ))
}
