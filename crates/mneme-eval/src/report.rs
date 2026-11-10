//! Machine-readable and human evaluation reports.
//!
//! A result is one of passed, failed, skipped, or unimplemented. An absent
//! adapter or a missing label is never reported as a pass. The report records
//! unavailable capabilities explicitly and states whether the required gates
//! are actually satisfied.

use std::fmt;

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

impl fmt::Display for Status {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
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

/// The complete run report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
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
}

impl Report {
    /// Whether incomplete results may be presented as a passing development
    /// run. Strict acceptance ignores this and requires `satisfied`.
    pub fn is_satisfied(&self) -> bool {
        self.satisfied
    }

    /// A human-readable summary.
    pub fn render_human(&self) -> String {
        let mut output = String::new();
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
        output
    }
}
