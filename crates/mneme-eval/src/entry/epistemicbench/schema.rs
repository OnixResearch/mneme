//! The epistemic benchmark report.
//!
//! Each dimension and tier keeps its retrieval metrics, its epistemic
//! violation counts and its costs in separate fields, so no consumer can read
//! a retrieval score as an integrity result or a latency as either. External
//! comparators live in their own section and carry their execution status.

/// The report format name and version.
pub const REPORT_FORMAT: &str = "mneme.epistemic-benchmark-report.v1";

/// The deterministic specification the report was produced under.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuiteSpec {
    /// The five epistemic dimensions, in run order.
    pub dimensions: Vec<String>,
    /// The scaling tiers, in notes per tier.
    pub tiers: Vec<u64>,
    /// The seed of the synthetic scaling corpus.
    pub seed: u64,
    /// Lexical recall queries timed per tier.
    pub recall_queries: u64,
    /// Support retractions timed per tier.
    pub retractions: u64,
    /// The engine revision the build pins.
    pub engine: String,
}

/// Retrieval quality: whether what should be found was found.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrievalMetrics {
    /// Retrieval probes issued.
    pub queries: u64,
    /// Probes whose expected record was returned.
    pub hits: u64,
}

/// One kind of epistemic violation and how many times it occurred.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViolationCount {
    /// The violation kind, for example `post_barrier_citation`.
    pub kind: String,
    /// Occurrences observed; zero is the only passing value.
    pub count: u64,
}

/// What one dimension or tier cost to run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CostMetrics {
    /// Wall time of the whole run, in nanoseconds.
    pub elapsed_ns: u64,
    /// The process's peak resident set after the run, in bytes, where the
    /// host reports it.
    pub peak_rss_bytes: Option<u64>,
}

/// One epistemic dimension's result.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DimensionResult {
    /// The dimension name.
    pub dimension: String,
    /// Whether every violation count is zero.
    pub passed: bool,
    /// The engine operations the dimension exercised, by name.
    pub operations: Vec<String>,
    pub retrieval: RetrievalMetrics,
    pub violations: Vec<ViolationCount>,
    /// The sum of every violation count.
    pub violation_total: u64,
    pub cost: CostMetrics,
}

/// The latency distribution of one timed operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationCost {
    /// `ingest`, `lexical_recall` or `retraction`.
    pub operation: String,
    /// Timed calls.
    pub samples: u64,
    /// Nearest-rank median, in nanoseconds.
    pub p50_ns: u64,
    /// Nearest-rank 95th percentile, in nanoseconds.
    pub p95_ns: u64,
}

/// One scaling tier's result.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TierResult {
    /// Notes ingested into the tier's workspace.
    pub notes: u64,
    /// The one-minute load average at the start of the tier, in hundredths.
    pub load1_centis: Option<u64>,
    pub retrieval: RetrievalMetrics,
    pub violations: Vec<ViolationCount>,
    pub violation_total: u64,
    pub operations: Vec<OperationCost>,
    pub cost: CostMetrics,
}

/// The executed Mneme runs.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutedRuns {
    pub integrity: Vec<DimensionResult>,
    pub scaling: Vec<TierResult>,
}

/// The whole report.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// [`REPORT_FORMAT`].
    pub format: String,
    pub spec: SuiteSpec,
    /// BLAKE3 of the canonical [`SuiteSpec`] JSON.
    pub spec_digest: String,
    /// The executed Mneme runs.
    pub mneme: ExecutedRuns,
    pub comparators: Vec<super::comparators::Comparator>,
    /// The sum of every dimension's and tier's violation total.
    pub violation_total: u64,
    /// Whether every dimension and tier passed.
    pub passed: bool,
    /// BLAKE3 of the canonical report JSON with this field empty.
    pub report_digest: String,
}

/// The sum of a list of violation counts.
pub fn violation_total(violations: &[ViolationCount]) -> u64 {
    violations.iter().fold(0_u64, |total, violation| {
        total.saturating_add(violation.count)
    })
}
