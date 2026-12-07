//! The epistemic benchmark report.
//!
//! Each dimension and tier keeps its retrieval metrics, its positive controls,
//! its epistemic violation counts and its costs in separate fields, so no
//! consumer can read a retrieval score as an integrity result or a latency as
//! either. External comparators live in their own section and carry their
//! execution status. [`super::shape`] checks a report's JSON object shape
//! before it is read into these types.

/// The report format name and version.
pub const REPORT_FORMAT: &str = "mneme.epistemic-benchmark-report.v2";

/// Retrieval quality: whether what should be found was found.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrievalMetrics {
    /// Retrieval probes issued.
    pub queries: u64,
    /// Probes whose expected record was returned.
    pub hits: u64,
}

/// Controls with a known right answer: a read that must succeed or a
/// checker that must accept a true citation and refuse a forged one.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlMetrics {
    /// Controls evaluated.
    pub checked: u64,
    /// Controls whose observed outcome was the known right answer.
    pub passed: u64,
}

/// One kind of epistemic violation and how many times it occurred.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViolationCount {
    /// The violation kind, for example `post_barrier_citations`.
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
    /// The process's lifetime peak resident set (`VmHWM`) after the run, in
    /// bytes, where the host reports it. It includes every earlier run.
    pub process_peak_rss_bytes: Option<u64>,
    /// The change in the process's current resident set (`VmRSS`) across
    /// this run alone, in bytes, where the host reports it.
    pub rss_delta_bytes: Option<i64>,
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
    pub controls: ControlMetrics,
    pub violations: Vec<ViolationCount>,
    /// The sum of every violation count.
    pub violation_total: u64,
    pub cost: CostMetrics,
}

/// The latency distribution of one timed operation. A percentile or rate is
/// absent when the operation was not measured.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationCost {
    /// `ingest`, `recall_cold`, `recall_warm` or `retraction`.
    pub operation: String,
    /// `cold` (first use of a fresh index), `warm` (a retained index) or
    /// `none` (no recall index involved).
    pub cache: String,
    /// Timed calls.
    pub samples: u64,
    /// Nearest-rank median, in nanoseconds.
    pub p50_ns: Option<u64>,
    /// Nearest-rank 95th percentile, in nanoseconds.
    pub p95_ns: Option<u64>,
    /// Nearest-rank 99th percentile, in nanoseconds.
    pub p99_ns: Option<u64>,
    /// Calls per second over the summed sample time.
    pub ops_per_sec: Option<u64>,
}

/// One scaling tier's result.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TierResult {
    /// Notes ingested into the tier's workspace.
    pub notes: u64,
    /// The one-minute load average at the start of the tier, in hundredths.
    pub load1_centis: Option<u64>,
    /// Bytes of every regular file in the tier's workspace after the run.
    pub storage_bytes: u64,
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
    pub spec: super::specification::SuiteSpec,
    /// BLAKE3 of the canonical specification JSON.
    pub spec_digest: String,
    /// The executed Mneme runs.
    pub mneme: ExecutedRuns,
    pub comparators: Vec<super::comparators::Comparator>,
    /// The sum of every dimension's and tier's violation total.
    pub violation_total: u64,
    /// Whether every dimension and tier passed.
    pub passed: bool,
    /// BLAKE3 of the canonical report JSON with this field empty. It detects
    /// accidental change relative to itself; it does not authenticate a report
    /// whose editor recomputed it.
    pub report_digest: String,
}

/// The sum of a list of violation counts.
pub fn violation_total(violations: &[ViolationCount]) -> u64 {
    violations.iter().fold(0_u64, |total, violation| {
        total.saturating_add(violation.count)
    })
}
