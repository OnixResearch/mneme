//! Machine-readable and human evaluation reports.
//!
//! A result is one of passed, failed, skipped, or unimplemented. An absent
//! adapter or a missing label is never reported as a pass. The report records
//! unavailable capabilities explicitly and states whether the required gates
//! are actually satisfied.
#![allow(path_segment_repetition)] // Octet structural exception: domain-qualified names and macro-only imports are intentional

use serde::Serialize;

/// Report format name.
pub const REPORT_FORMAT: &str = "mneme.evaluation-report";
/// Report schema version.
pub const REPORT_VERSION: u32 = 1;

/// The status of one case, suite, or capability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Passed,
    Failed,
    Skipped,
    Unimplemented,
}

impl Status {
    /// Lower-case name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::Failed => "failed",
            Status::Skipped => "skipped",
            Status::Unimplemented => "unimplemented",
        }
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// One case outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CaseOutcome {
    pub id: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl CaseOutcome {
    /// A passing case.
    pub fn passed(id: impl Into<String>) -> Self {
        CaseOutcome {
            id: id.into(),
            status: Status::Passed,
            detail: None,
        }
    }

    /// A failing case with a concrete reason.
    pub fn failed(id: impl Into<String>, detail: impl Into<String>) -> Self {
        CaseOutcome {
            id: id.into(),
            status: Status::Failed,
            detail: Some(detail.into()),
        }
    }

    /// An explicitly skipped case.
    pub fn skipped(id: impl Into<String>, reason: impl Into<String>) -> Self {
        CaseOutcome {
            id: id.into(),
            status: Status::Skipped,
            detail: Some(reason.into()),
        }
    }

    /// A case whose implementing capability is absent.
    pub fn unimplemented(id: impl Into<String>, reason: impl Into<String>) -> Self {
        CaseOutcome {
            id: id.into(),
            status: Status::Unimplemented,
            detail: Some(reason.into()),
        }
    }
}

/// One suite outcome.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SuiteOutcome {
    pub id: String,
    pub capability: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub cases: Vec<CaseOutcome>,
}

impl SuiteOutcome {
    /// Derive a suite status from its cases.
    pub fn from_cases(
        id: impl Into<String>,
        capability: impl Into<String>,
        cases: Vec<CaseOutcome>,
    ) -> Self {
        let status = if cases.is_empty() {
            Status::Unimplemented
        } else if cases.iter().any(|case| case.status == Status::Failed) {
            Status::Failed
        } else if cases
            .iter()
            .any(|case| case.status == Status::Unimplemented)
        {
            Status::Unimplemented
        } else if cases.iter().any(|case| case.status == Status::Skipped) {
            Status::Skipped
        } else {
            Status::Passed
        };
        SuiteOutcome {
            id: id.into(),
            capability: capability.into(),
            status,
            detail: None,
            cases,
        }
    }

    /// A suite with no registered runner.
    pub fn unimplemented(
        id: impl Into<String>,
        capability: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        SuiteOutcome {
            id: id.into(),
            capability: capability.into(),
            status: Status::Unimplemented,
            detail: Some(reason.into()),
            cases: Vec::new(),
        }
    }
}

/// Aggregated case counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Totals {
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub unimplemented: usize,
}

impl Totals {
    pub(crate) fn add(&mut self, status: Status) {
        match status {
            Status::Passed => self.passed += 1,
            Status::Failed => self.failed += 1,
            Status::Skipped => self.skipped += 1,
            Status::Unimplemented => self.unimplemented += 1,
        }
    }
}

/// One capability's availability and suite outcomes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CapabilityOutcome {
    pub capability: String,
    pub change: String,
    pub status: Status,
    pub suites: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One deterministic correctness gate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GateResult {
    pub name: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// One quality observation. Quality never overrides correctness gates.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct QualityMetric {
    pub name: String,
    pub value: f64,
    pub unit: String,
    pub samples: usize,
}

/// One resource or cost envelope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetUsage {
    pub name: String,
    pub used: u64,
    pub limit: u64,
    pub unit: String,
}

impl BudgetUsage {
    /// Whether the observation exceeds its declared limit.
    pub fn exceeded(&self) -> bool {
        self.used > self.limit
    }
}

/// Sampled latency. Percentiles are withheld for fewer than two samples so a
/// single timing is not presented as a distribution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct LatencySummary {
    pub name: String,
    pub samples: usize,
    pub total_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p50_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_ms: Option<u64>,
}

impl LatencySummary {
    /// Summarize raw millisecond samples without claiming robustness.
    pub fn from_samples(name: impl Into<String>, samples: &[u64]) -> Self {
        let mut values = samples.to_vec();
        values.sort_unstable();
        let total_ms = values.iter().copied().sum();
        let min_ms = values.first().copied();
        let max_ms = values.last().copied();
        let (p50_ms, p95_ms) = if values.len() < 2 {
            (None, None)
        } else {
            (
                Some(nearest_rank(&values, 50)),
                Some(nearest_rank(&values, 95)),
            )
        };
        LatencySummary {
            name: name.into(),
            samples: values.len(),
            total_ms,
            min_ms,
            max_ms,
            p50_ms,
            p95_ms,
        }
    }
}

fn nearest_rank(sorted: &[u64], percentile: usize) -> u64 {
    let rank = (percentile * sorted.len()).div_ceil(100).max(1);
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// The complete run report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub fixture_schema_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub generated_at: Option<String>,
    pub capabilities: Vec<CapabilityOutcome>,
    pub suites: Vec<SuiteOutcome>,
    pub totals: Totals,
    pub satisfied: bool,
    pub reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub correctness_gates: Vec<GateResult>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quality_metrics: Vec<QualityMetric>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub budgets: Vec<BudgetUsage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub latency: Vec<LatencySummary>,
}

impl Report {
    /// Whether incomplete results may be presented as a passing development
    /// run. Strict acceptance ignores this and requires `satisfied`.
    pub fn is_satisfied(&self) -> bool {
        self.satisfied
    }

    /// Attach quality/resource observations. An exceeded budget adds a failed
    /// gate and makes the report unsatisfied; metrics never create a pass.
    pub fn with_metrics(
        mut self,
        quality_metrics: Vec<QualityMetric>,
        budgets: Vec<BudgetUsage>,
        latency: Vec<LatencySummary>,
    ) -> Self {
        self.quality_metrics = quality_metrics;
        for budget in budgets {
            let gate = if budget.exceeded() {
                self.satisfied = false;
                let reason = format!(
                    "budget {} exceeded: {} > {} {}",
                    budget.name, budget.used, budget.limit, budget.unit
                );
                if !self.reasons.contains(&reason) {
                    self.reasons.push(reason.clone());
                }
                GateResult {
                    name: format!("budget:{}", budget.name),
                    status: Status::Failed,
                    detail: Some(reason),
                }
            } else {
                GateResult {
                    name: format!("budget:{}", budget.name),
                    status: Status::Passed,
                    detail: Some(format!(
                        "{} <= {} {}",
                        budget.used, budget.limit, budget.unit
                    )),
                }
            };
            self.correctness_gates.push(gate);
            self.budgets.push(budget);
        }
        self.latency = latency;
        self
    }

    /// A human-readable summary.
    #[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
    pub fn render_human(&self) -> String {
        let mut output = String::new();
        self.render_correctness_gates(&mut output);
        self.render_capabilities(&mut output);
        self.render_suites(&mut output);
        self.render_quality_metrics(&mut output);
        self.render_budgets(&mut output);
        self.render_latency(&mut output);
        self.render_result(&mut output);
        output
    }

    fn render_correctness_gates(&self, output: &mut String) {
        if !self.correctness_gates.is_empty() {
            output.push_str("correctness gates:\n");
            for gate in &self.correctness_gates {
                output.push_str(&format!(
                    "  {}: {}{}\n",
                    gate.name,
                    gate.status,
                    gate.detail
                        .as_ref()
                        .map(|detail| format!(" — {detail}"))
                        .unwrap_or_default()
                ));
            }
        }
    }

    fn render_capabilities(&self, output: &mut String) {
        for capability in &self.capabilities {
            output.push_str(&format!(
                "{} ({}): {}",
                capability.capability, capability.change, capability.status
            ));
            if let Some(detail) = &capability.detail {
                output.push_str(&format!(" — {detail}"));
            }
            output.push('\n');
        }
    }

    fn render_suites(&self, output: &mut String) {
        for suite in &self.suites {
            let passed = suite
                .cases
                .iter()
                .filter(|case| case.status == Status::Passed)
                .count();
            let failed = suite
                .cases
                .iter()
                .filter(|case| case.status == Status::Failed)
                .count();
            let skipped = suite
                .cases
                .iter()
                .filter(|case| case.status == Status::Skipped)
                .count();
            let unimplemented = suite
                .cases
                .iter()
                .filter(|case| case.status == Status::Unimplemented)
                .count();
            output.push_str(&format!(
                "  suite {}: {} (passed {passed}, failed {failed}, skipped {skipped}, unimplemented {unimplemented})\n",
                suite.id, suite.status
            ));
            for case in &suite.cases {
                if case.status != Status::Passed {
                    output.push_str(&format!(
                        "    case {}: {}{}\n",
                        case.id,
                        case.status,
                        case.detail
                            .as_ref()
                            .map(|detail| format!(" — {detail}"))
                            .unwrap_or_default()
                    ));
                }
            }
        }
    }

    fn render_quality_metrics(&self, output: &mut String) {
        if !self.quality_metrics.is_empty() {
            output.push_str("quality metrics:\n");
            for metric in &self.quality_metrics {
                output.push_str(&format!(
                    "  {}: {} {} (samples {})\n",
                    metric.name, metric.value, metric.unit, metric.samples
                ));
            }
        }
    }

    fn render_budgets(&self, output: &mut String) {
        if !self.budgets.is_empty() {
            output.push_str("budgets:\n");
            for budget in &self.budgets {
                output.push_str(&format!(
                    "  {}: {}/{} {}{}\n",
                    budget.name,
                    budget.used,
                    budget.limit,
                    budget.unit,
                    if budget.exceeded() { " (exceeded)" } else { "" }
                ));
            }
        }
    }

    fn render_latency(&self, output: &mut String) {
        if !self.latency.is_empty() {
            output.push_str("latency:\n");
            for latency in &self.latency {
                output.push_str(&format!(
                    "  {}: n={}, total={}ms",
                    latency.name, latency.samples, latency.total_ms
                ));
                if let (Some(min), Some(max)) = (latency.min_ms, latency.max_ms) {
                    output.push_str(&format!(", min={min}ms, max={max}ms"));
                }
                match (latency.p50_ms, latency.p95_ms) {
                    (Some(p50), Some(p95)) => {
                        output.push_str(&format!(", p50={p50}ms, p95={p95}ms"));
                    }
                    _ => output.push_str(", percentiles withheld (n<2)"),
                }
                output.push('\n');
            }
        }
    }

    fn render_result(&self, output: &mut String) {
        output.push_str(&format!(
            "totals: passed {}, failed {}, skipped {}, unimplemented {}\n",
            self.totals.passed, self.totals.failed, self.totals.skipped, self.totals.unimplemented
        ));
        if self.satisfied {
            output.push_str("result: satisfied — every required suite passed\n");
        } else {
            output.push_str("result: incomplete\n");
            for reason in &self.reasons {
                output.push_str(&format!("  reason: {reason}\n"));
            }
        }
    }
}
