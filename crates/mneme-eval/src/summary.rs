//! Machine-readable and human evaluation reports.
//!
//! A result is one of passed, failed, skipped, or unimplemented. An absent
//! adapter or a missing label is never reported as a pass. The report records
//! unavailable capabilities explicitly and states whether the required gates
//! are actually satisfied.
// Octet structural exception: domain-qualified names and macro-only imports are intentional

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

    /// Map to the pure decision kernel's status.
    ///
    /// Aggregation, skip resolution and acceptance are decided by the kernel;
    /// this crate keeps its own enum only for stable names and serialization.
    pub const fn to_kernel(self) -> mneme_kernel::verdict::Status {
        match self {
            Status::Passed => mneme_kernel::verdict::Status::Passed,
            Status::Failed => mneme_kernel::verdict::Status::Failed,
            Status::Skipped => mneme_kernel::verdict::Status::Skipped,
            Status::Unimplemented => mneme_kernel::verdict::Status::Unimplemented,
        }
    }

    /// Map back from the pure decision kernel's status.
    pub const fn from_kernel(status: mneme_kernel::verdict::Status) -> Status {
        match status {
            mneme_kernel::verdict::Status::Passed => Status::Passed,
            mneme_kernel::verdict::Status::Failed => Status::Failed,
            mneme_kernel::verdict::Status::Skipped => Status::Skipped,
            mneme_kernel::verdict::Status::Unimplemented => Status::Unimplemented,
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

    /// Resolve one case check with an optional declared skip.
    ///
    /// A declared skip never hides a failure: the kernel's `case_status`
    /// decides, so a skipped case that failed is recorded as failed with the
    /// concrete detail.
    pub fn resolved(
        id: impl Into<String>,
        skip_reason: Option<&str>,
        result: Result<(), String>,
    ) -> Self {
        let (observed, detail) = match result {
            Ok(()) => (Status::Passed, None),
            Err(detail) => (Status::Failed, Some(detail)),
        };
        let declaration = if skip_reason.is_some() {
            mneme_kernel::verdict::SkipDeclaration::Declared
        } else {
            mneme_kernel::verdict::SkipDeclaration::NotDeclared
        };
        let status = Status::from_kernel(mneme_kernel::verdict::case_status(
            declaration,
            observed.to_kernel(),
        ));
        match status {
            Status::Failed => {
                CaseOutcome::failed(id, detail.unwrap_or_else(|| "case failed".to_owned()))
            }
            Status::Skipped => {
                CaseOutcome::skipped(id, skip_reason.unwrap_or("declared skip without a reason"))
            }
            Status::Passed => CaseOutcome::passed(id),
            Status::Unimplemented => {
                CaseOutcome::unimplemented(id, skip_reason.unwrap_or("case was not evaluated"))
            }
        }
    }
}

/// One suite outcome.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SuiteOutcome {
    pub id: String,
    pub capability: String,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub cases: Vec<CaseOutcome>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub budgets: Vec<BudgetUsage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub latency: Vec<Latency>,
    /// Measured baseline comparisons this suite attached, serialized so a
    /// comparison that was performed is never dropped from the report.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comparisons: Vec<crate::comparisons::BaselineComparison>,
    /// Per-question stage attribution of the executed evaluation runs this
    /// suite performed, so the report states where a failure belongs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executed: Vec<ExecutedObservation>,
}

impl SuiteOutcome {
    /// Derive a suite status from its cases with the kernel aggregate.
    ///
    /// A suite without cases is unimplemented, never passed.
    pub fn from_cases(
        id: impl Into<String>,
        capability: impl Into<String>,
        cases: Vec<CaseOutcome>,
    ) -> Self {
        let observed: Vec<mneme_kernel::verdict::Status> =
            cases.iter().map(|case| case.status.to_kernel()).collect();
        let status = Status::from_kernel(mneme_kernel::verdict::aggregate(&observed));
        let detail = if cases.is_empty() {
            Some("suite has no cases".to_owned())
        } else {
            None
        };
        SuiteOutcome {
            id: id.into(),
            capability: capability.into(),
            status,
            detail,
            cases,
            budgets: Vec::new(),
            latency: Vec::new(),
            comparisons: Vec::new(),
            executed: Vec::new(),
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
            budgets: Vec::new(),
            latency: Vec::new(),
            comparisons: Vec::new(),
            executed: Vec::new(),
        }
    }

    /// Attach resource and timing observations measured while running the suite.
    pub fn with_measurements(mut self, budgets: Vec<BudgetUsage>, latency: Vec<Latency>) -> Self {
        self.budgets = budgets;
        self.latency = latency;
        self
    }

    /// Attach measured baseline comparisons to this suite's report.
    pub fn with_comparisons(
        mut self,
        comparisons: Vec<crate::comparisons::BaselineComparison>,
    ) -> Self {
        self.comparisons = comparisons;
        self
    }

    /// Attach the per-question attribution of the executed runs.
    pub fn with_executed(mut self, executed: Vec<ExecutedObservation>) -> Self {
        self.executed = executed;
        self
    }
}

/// One executed question's measured stage attribution.
///
/// `verdict` names where a non-correct answer belongs: `retrieval-miss` when
/// the retrieved context could not support it although the oracle replay could,
/// `reading-failure` when the reader failed even with the authored evidence,
/// `correct`, or `unscored`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ExecutedObservation {
    pub case: String,
    pub mode: String,
    pub question: String,
    pub claim: String,
    pub verdict: String,
    pub retrieval: String,
    pub reading: String,
    pub oracle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    pub context_bytes: u64,
    pub citations: usize,
    pub citations_inside_sources: bool,
    /// One line per candidate recall returned: kind, record, the scope it was
    /// committed under, span and a text prefix.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<String>,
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
pub struct Latency {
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

impl Latency {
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
        Latency {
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

pub(crate) fn nearest_rank(sorted: &[u64], percentile: usize) -> u64 {
    let rank = (percentile * sorted.len()).div_ceil(100).max(1);
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// One file the run read from the fixture root.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FixtureFileDigest {
    /// Canonical path relative to the fixture root.
    pub path: String,
    /// `sha256:<hex>` of the file bytes.
    pub digest: String,
}

/// The complete run report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub fixture_schema_version: u32,
    /// `sha256:<hex>` of the fixture manifest this run loaded.
    pub fixture_manifest_digest: String,
    /// Every file under the fixture root and its digest.
    pub fixture_files: Vec<FixtureFileDigest>,
    /// `sha256:<hex>` of the required-capability manifest content.
    pub required_manifest_digest: String,
    /// Exact source revision when the build recorded one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_revision: Option<String>,
    /// Build identity of the harness that produced this report.
    pub binary_version: String,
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
    pub latency: Vec<Latency>,
    /// Measured baseline comparisons every suite attached, in suite order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub comparisons: Vec<crate::comparisons::BaselineComparison>,
    /// Per-question attribution of every executed evaluation run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executed: Vec<ExecutedObservation>,
}

impl Report {
    /// Whether incomplete results may be presented as a passing development
    /// run. Strict acceptance ignores this and requires `satisfied`.
    pub fn is_satisfied(&self) -> bool {
        self.satisfied
    }

    /// Write the report so the target file holds either its previous bytes or
    /// the complete new report, never a truncated one.
    pub fn write_atomic(&self, path: &std::path::Path) -> Result<(), std::io::Error> {
        let mut rendered = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        rendered.push('\n');
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("tmp-report-{}", std::process::id()));
        std::fs::write(&temporary, rendered.as_bytes())?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Attach quality/resource observations. An exceeded budget adds a failed
    /// gate and makes the report unsatisfied; metrics never create a pass.
    pub fn with_metrics(
        mut self,
        quality_metrics: Vec<QualityMetric>,
        budgets: Vec<BudgetUsage>,
        latency: Vec<Latency>,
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
        self.render_executed(&mut output);
        self.render_comparisons(&mut output);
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
                "  suite {}: {} (passed {passed}, failed {failed}, skipped {skipped}, unimplemented {unimplemented}){}\n",
                suite.id,
                suite.status,
                suite
                    .detail
                    .as_ref()
                    .map(|detail| format!(" — {detail}"))
                    .unwrap_or_default()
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

    /// Measured baseline comparisons, with every available score and every
    /// explicitly missing family.
    fn render_comparisons(&self, output: &mut String) {
        if self.comparisons.is_empty() {
            return;
        }
        output.push_str("comparisons:\n");
        for comparison in &self.comparisons {
            output.push_str(&format!("  groups: {}\n", comparison.groups.len()));
            for (index, group) in comparison.groups.iter().enumerate() {
                output.push_str(&format!(
                    "    group {index}: {} available, {} missing\n",
                    group.available.len(),
                    group.missing.len()
                ));
                for score in group.available.values() {
                    output.push_str(&format!(
                        "      {}: {:.3} ({}/{} correct, {} context bytes, {} ms)\n",
                        score.label,
                        score.score,
                        score.correct,
                        score.cases,
                        score.context_bytes,
                        score.elapsed_ms
                    ));
                }
                for (family, reason) in &group.missing {
                    output.push_str(&format!("      missing {}: {reason}\n", family.name()));
                }
            }
        }
    }

    /// Per-question executed attribution: the verdict plus each stage status.
    fn render_executed(&self, output: &mut String) {
        if self.executed.is_empty() {
            return;
        }
        output.push_str("executed questions:\n");
        for observation in &self.executed {
            output.push_str(&format!(
                "  {}/{} {} ({}): {} (retrieval {}, reading {}, oracle {}, answer {}, {} context bytes, {} citations)\n",
                observation.case,
                observation.mode,
                observation.question,
                observation.claim,
                observation.verdict,
                observation.retrieval,
                observation.reading,
                observation.oracle,
                observation.answer.as_deref().unwrap_or("unknown"),
                observation.context_bytes,
                observation.citations
            ));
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
            "case totals: passed {}, failed {}, skipped {}, unimplemented {} (a suite without cases counts once as unimplemented)\n",
            self.totals.passed, self.totals.failed, self.totals.skipped, self.totals.unimplemented
        ));
        if self.satisfied {
            output.push_str("result: satisfied — every required capability passed\n");
        } else {
            output.push_str("result: incomplete\n");
            for reason in &self.reasons {
                output.push_str(&format!("  reason: {reason}\n"));
            }
        }
    }
}

/// Remove a previous report so an aborted run cannot leave a stale
/// `satisfied` report behind.
pub fn invalidate_report(path: &std::path::Path) -> Result<(), std::io::Error> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// Whether text is an RFC 3339 timestamp: a full date, time and either `Z` or a
/// numeric offset.
pub fn is_rfc3339(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 20 {
        return false;
    }
    let has_digits = |start: usize, end: usize| {
        bytes
            .get(start..end)
            .is_some_and(|slice| slice.iter().all(u8::is_ascii_digit))
    };
    if !has_digits(0, 4)
        || bytes[4] != b'-'
        || !has_digits(5, 7)
        || bytes[7] != b'-'
        || !has_digits(8, 10)
        || !matches!(bytes[10], b'T' | b't')
        || !has_digits(11, 13)
        || bytes[13] != b':'
        || !has_digits(14, 16)
        || bytes[16] != b':'
        || !has_digits(17, 19)
    {
        return false;
    }
    let month = decimal(&bytes[5..7]);
    let day = decimal(&bytes[8..10]);
    let hour = decimal(&bytes[11..13]);
    let minute = decimal(&bytes[14..16]);
    let second = decimal(&bytes[17..19]);
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return false;
    }
    let mut index = 19;
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        let start = index;
        while bytes.get(index).is_some_and(|byte| byte.is_ascii_digit()) {
            index += 1;
        }
        if index == start || index - start > 9 {
            return false;
        }
    }
    match bytes.get(index) {
        Some(b'Z') | Some(b'z') => index + 1 == bytes.len(),
        Some(b'+') | Some(b'-') => {
            bytes.len() == index + 6
                && has_digits(index + 1, index + 3)
                && bytes[index + 3] == b':'
                && has_digits(index + 4, index + 6)
                && decimal(&bytes[index + 1..index + 3]) <= 23
                && decimal(&bytes[index + 4..index + 6]) <= 59
        }
        _ => false,
    }
}

fn decimal(bytes: &[u8]) -> u32 {
    let mut value = 0_u32;
    for byte in bytes {
        value = value * 10 + u32::from(byte.saturating_sub(b'0'));
    }
    value
}
