//! Evaluation results, their admission record, and the evidence and verdicts
//! of the pre-registered `#5` adoption gate.

/// Pre-registered speedup threshold (`>= 2.0x` at `K >= 64`) for graduating `#5`.
pub const GATE_MIN_SPEEDUP: f64 = 2.0;

/// Pre-registered minimum counterfactual batch size `K` for the adoption gate.
pub const GATE_MIN_SCENARIOS: u32 = 64;

/// Result of reducing a counterfactual provenance net to normal form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evaluation {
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
pub struct AdmittedEvaluation {
    pub evaluation: Evaluation,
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
