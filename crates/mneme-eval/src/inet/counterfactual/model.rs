//! The counterfactual model: semiring weights, the provenance DAG and the
//! retraction batches evaluated over it.

/// Multiplicative identity of the epistemic bottleneck semiring.
pub const SEMIRING_UNIT: u64 = 1_000_000;

/// The two operand weights combined by one semiring operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeightPair {
    /// Left operand weight.
    pub lhs: u64,
    /// Right operand weight.
    pub rhs: u64,
}

/// Binary semiring operator for an internal justification node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
// Each operation must have a concrete semiring implementation.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SemiringOp {
    /// Conjunctive premises: `min(lhs, rhs)` (absorbing `0` on retraction).
    And,
    /// Disjunctive alternative derivations: `max(lhs, rhs)` (identity `0`).
    Or,
}

impl SemiringOp {
    /// Evaluate the exact integer semiring operation.
    pub const fn apply(self, operands: WeightPair) -> u64 {
        match self {
            SemiringOp::And => {
                if operands.lhs < operands.rhs {
                    operands.lhs
                } else {
                    operands.rhs
                }
            }
            SemiringOp::Or => {
                if operands.lhs > operands.rhs {
                    operands.lhs
                } else {
                    operands.rhs
                }
            }
        }
    }

    /// The left operand that absorbs every right operand: this operator
    /// applied to the semiring's two neutral elements (`0` and
    /// [`SEMIRING_UNIT`]). Deriving it from [`Self::apply`] keeps the absorbing
    /// case in step with the operator table instead of repeating its match.
    pub const fn absorbing_value(self) -> u64 {
        self.apply(WeightPair {
            lhs: 0,
            rhs: SEMIRING_UNIT,
        })
    }
}

/// One node in a topologically ordered justification provenance DAG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// Each DAG node kind must declare its canonical interpretation.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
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

impl DagNode {
    /// Dispatch a node to exactly one handler.
    ///
    /// Every interpretation of the provenance node kinds shares this one
    /// exhaustive match, so a new kind forces one change rather than one per
    /// consumer.
    #[inline]
    pub(super) fn fold<T>(
        self,
        source: impl FnOnce(u32, u64) -> T,
        gate: impl FnOnce(SemiringOp, u32, u32) -> T,
    ) -> T {
        match self {
            DagNode::Source {
                source_index,
                base_weight,
            } => source(source_index, base_weight),
            DagNode::Gate { op, left, right } => gate(op, left, right),
        }
    }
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
pub struct ScenarioBatch {
    /// Number of counterfactual scenarios (must be a non-zero power of two).
    pub scenario_count: u32,
    /// For each scenario `k`, sorted source indices retracted to `0`.
    pub retracted_per_scenario: Vec<Vec<u32>>,
}

/// Node and source counts of one deterministic provenance DAG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DagShape {
    /// Total node count, including source leaves.
    pub node_count: u32,
    /// Number of source leaves; must be positive and below `node_count`.
    pub source_count: u32,
}

impl DagShape {
    fn validate(self) -> Result<(), String> {
        if self.source_count == 0 || self.node_count <= self.source_count {
            return Err("node_count must exceed positive source_count".to_owned());
        }
        Ok(())
    }
}

/// Build a deterministic, realistic layered justification DAG with `node_count`
/// total nodes (`source_count` source leaves and `node_count - source_count`
/// internal `And`/`Or` gates with fan-out sharing).
pub fn deterministic_provenance_dag(shape: DagShape, seed: u64) -> Result<ProvenanceDag, String> {
    shape.validate()?;
    let mut rng = super::SplitMix64::new(seed);
    let mut nodes = Vec::with_capacity(super::u32_as_usize(shape.node_count));
    push_source_nodes(&mut nodes, &mut rng, shape.source_count);
    push_layered_gates(&mut nodes, &mut rng, shape.node_count);
    Ok(ProvenanceDag {
        nodes,
        source_count: shape.source_count,
        root: shape.node_count.saturating_sub(1),
    })
}

fn push_source_nodes(nodes: &mut Vec<DagNode>, rng: &mut super::SplitMix64, source_count: u32) {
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
fn push_layered_gates(nodes: &mut Vec<DagNode>, rng: &mut super::SplitMix64, node_count: u32) {
    let source_count = super::usize_as_u32(nodes.len());
    let internal_count = node_count.saturating_sub(source_count);
    for gate_index in 0..internal_count {
        let id = source_count.saturating_add(gate_index);
        let window_start = id.saturating_sub(source_count.max(32));
        let span = id.saturating_sub(window_start);
        let left = window_start.saturating_add(rng.next_range(u64::from(span)));
        let mut right = window_start.saturating_add(rng.next_range(u64::from(span)));
        // `id >= 1` always holds here and also proves the modulo divisor nonzero.
        if right == left && id >= 1 {
            right = (left.saturating_add(1)) % id;
        }
        let op = gate_op(gate_index);
        nodes.push(DagNode::Gate { op, left, right });
    }
}

fn gate_op(gate_index: u32) -> SemiringOp {
    if gate_index.is_multiple_of(3) {
        SemiringOp::Or
    } else {
        SemiringOp::And
    }
}

/// Scenario count and retraction count of one counterfactual batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatchShape {
    /// Number of counterfactual scenarios; must be a non-zero power of two.
    pub scenario_count: u32,
    /// Number of sources retracted per scenario.
    pub retractions_per_scenario: u32,
}

/// Build a deterministic batch of `scenario_count` counterfactual scenarios
/// retracting `retractions_per_scenario` sources per scenario.
pub fn deterministic_batch(
    source_count: u32,
    shape: BatchShape,
    seed: u64,
) -> Result<ScenarioBatch, String> {
    if shape.scenario_count == 0 || !shape.scenario_count.is_power_of_two() {
        return Err("scenario_count must be a non-zero power of two".to_owned());
    }
    if source_count == 0 {
        return Err("source_count must be positive".to_owned());
    }
    let mut rng = super::SplitMix64::new(seed);
    // Hot-subset skew models realistic counterfactual queries where scenarios
    // challenge overlapping suspect sources while most of the vault stays fixed.
    let hot_pool = std::num::NonZeroU32::new(source_count / 4).unwrap_or(std::num::NonZeroU32::MIN);
    let retractions = super::u32_as_usize(shape.retractions_per_scenario);
    let retracted_per_scenario: Vec<Vec<u32>> = (0..shape.scenario_count)
        .map(|scenario| scenario_retractions(scenario, retractions, hot_pool, &mut rng))
        .collect();
    Ok(ScenarioBatch {
        scenario_count: shape.scenario_count,
        retracted_per_scenario,
    })
}

fn scenario_retractions(
    scenario: u32,
    retractions: usize,
    hot_pool: std::num::NonZeroU32,
    rng: &mut super::SplitMix64,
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
