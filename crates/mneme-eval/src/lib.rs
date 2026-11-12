//! Reproducible staged memory evaluation.
//!
//! The harness loads versioned fixture manifests, runs every registered suite,
//! and produces a report that distinguishes passed, failed, skipped, and
//! unimplemented behavior. A required suite without a runner or without fixture
//! files is unimplemented, never passing. The report is the evidence source for
//! `just acceptance`; the acceptance recipe decides whether completion is
//! required or whether a development run may proceed with honest gaps.

#![allow(unknown_lints)] // intentional evaluation module layout
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![allow(unknown_lints, module_file_count)] // intentional top-level module layout

pub mod cases;
pub mod comparisons;
pub mod interpretation;
pub mod receipts;
pub mod runmanifest;
pub mod suites;
pub mod summary;
pub mod work;

pub use cases::{
    Case, FixtureEntry, FixtureFile, FixtureManifest, RequiredCapabilities, RequiredCapability,
    ResolvedFixture,
};
pub use receipts::{
    ExpectedClaim, ExpectedEvidence, ExpectedLabel, HISTORY_FORMAT, HISTORY_SCHEMA_VERSION,
    HistoryEvent, HistorySpan, HistoryTime, SyntheticHistory, load_history,
};
pub use runmanifest::{
    BackendAdapterDescriptor, BackendAvailability, RUN_MANIFEST_FORMAT, RUN_SCHEMA_VERSION,
    ReaderDescriptor, RunManifest,
};
pub use summary::{
    BudgetUsage, CapabilityOutcome, CaseOutcome, GateResult, Latency, QualityMetric, REPORT_FORMAT,
    REPORT_VERSION, Report, Status, SuiteOutcome, Totals,
};

/// A harness infrastructure failure. Case failures are report data, not errors.
#[derive(Debug)]
pub enum HarnessError {
    Io {
        path: std::path::PathBuf,
        message: String,
    },
    Json {
        path: std::path::PathBuf,
        message: String,
    },
    Fixture {
        path: std::path::PathBuf,
        message: String,
    },
}

impl std::fmt::Display for HarnessError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HarnessError::Io { path, message } => {
                write!(formatter, "{}: {message}", path.display())
            }
            HarnessError::Json { path, message } => {
                write!(formatter, "{}: invalid JSON: {message}", path.display())
            }
            HarnessError::Fixture { path, message } => {
                write!(formatter, "{}: invalid fixture: {message}", path.display())
            }
        }
    }
}

impl std::error::Error for HarnessError {}

/// Load the required-capability manifest.
pub fn load_required(path: &std::path::Path) -> Result<RequiredCapabilities, HarnessError> {
    let text = std::fs::read_to_string(path).map_err(|error| HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let required: RequiredCapabilities =
        serde_json::from_str(&text).map_err(|error| HarnessError::Json {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    required
        .validate()
        .map_err(|message| HarnessError::Fixture {
            path: path.to_path_buf(),
            message,
        })?;
    Ok(required)
}

/// Load the fixture manifest from a fixtures root.
pub fn load_manifest(root: &std::path::Path) -> Result<FixtureManifest, HarnessError> {
    let path = root.join("manifest.json");
    let text = std::fs::read_to_string(&path).map_err(|error| HarnessError::Io {
        path: path.clone(),
        message: error.to_string(),
    })?;
    let manifest: FixtureManifest =
        serde_json::from_str(&text).map_err(|error| HarnessError::Json {
            path: path.clone(),
            message: error.to_string(),
        })?;
    manifest
        .validate()
        .map_err(|message| HarnessError::Fixture { path, message })?;
    Ok(manifest)
}

/// Run every required suite and produce a report.
#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
pub fn run(
    fixtures_root: &std::path::Path,
    required: &RequiredCapabilities,
    generated_at: Option<String>,
) -> Result<Report, HarnessError> {
    let manifest = load_manifest(fixtures_root)?;
    let by_suite = group_fixtures(fixtures_root, &manifest);
    let suite_ids = all_suite_ids(required, &manifest);
    let suites = run_suites(fixtures_root, required, &by_suite, suite_ids)?;
    let totals = totals_for_suites(&suites);
    let (capabilities, mut reasons) = capability_outcomes(required, &suites);
    reasons.extend(unassigned_failure_reasons(required, &suites));
    let correctness_gates = capability_gates(&capabilities);
    Ok(Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        fixture_schema_version: cases::FIXTURE_SCHEMA_VERSION,
        generated_at,
        capabilities,
        suites,
        totals,
        satisfied: reasons.is_empty(),
        reasons,
        correctness_gates,
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
    })
}

fn group_fixtures(
    fixtures_root: &std::path::Path,
    manifest: &FixtureManifest,
) -> std::collections::BTreeMap<String, Vec<ResolvedFixture>> {
    let mut by_suite: std::collections::BTreeMap<String, Vec<ResolvedFixture>> =
        std::collections::BTreeMap::new();
    for entry in &manifest.fixtures {
        by_suite
            .entry(entry.suite.clone())
            .or_default()
            .push(ResolvedFixture {
                entry: entry.clone(),
                path: fixtures_root.join(&entry.path),
            });
    }
    by_suite
}

fn all_suite_ids(
    required: &RequiredCapabilities,
    manifest: &FixtureManifest,
) -> std::collections::BTreeSet<String> {
    let mut suite_ids = std::collections::BTreeSet::new();
    for capability in &required.capabilities {
        for suite in &capability.suites {
            suite_ids.insert(suite.clone());
        }
    }
    // Keep stale or optional manifest fixtures visible in the report.
    for entry in &manifest.fixtures {
        suite_ids.insert(entry.suite.clone());
    }
    suite_ids
}

fn run_suites(
    fixtures_root: &std::path::Path,
    required: &RequiredCapabilities,
    by_suite: &std::collections::BTreeMap<String, Vec<ResolvedFixture>>,
    suite_ids: std::collections::BTreeSet<String>,
) -> Result<Vec<SuiteOutcome>, HarnessError> {
    let mut suites = Vec::with_capacity(suite_ids.len());
    for suite_id in suite_ids {
        let capability = required
            .capabilities
            .iter()
            .find(|capability| capability.suites.contains(&suite_id))
            .map(|capability| capability.capability.clone())
            .unwrap_or_else(|| "unassigned".to_owned());
        let outcome = match (suites::runner_for(&suite_id), by_suite.get(&suite_id)) {
            (Some(runner), Some(entries)) => runner(fixtures_root, entries)?,
            (Some(_), None) => SuiteOutcome::unimplemented(
                suite_id.clone(),
                capability,
                "required suite has no registered fixture files",
            ),
            (None, _) => SuiteOutcome::unimplemented(
                suite_id.clone(),
                capability,
                "no implemented runner for this required suite",
            ),
        };
        suites.push(outcome);
    }
    Ok(suites)
}

fn totals_for_suites(suites: &[SuiteOutcome]) -> Totals {
    let mut totals = Totals::default();
    for suite in suites {
        for case in &suite.cases {
            totals.add(case.status);
        }
    }
    totals
}

fn capability_outcomes(
    required: &RequiredCapabilities,
    suites: &[SuiteOutcome],
) -> (Vec<CapabilityOutcome>, Vec<String>) {
    let mut reasons = Vec::with_capacity(required.capabilities.len());
    let mut capabilities = Vec::with_capacity(required.capabilities.len());
    for requirement in &required.capabilities {
        let (status, details) = capability_status(requirement, suites);
        if status != Status::Passed {
            reasons.push(format!(
                "{}: {} ({})",
                requirement.capability,
                status,
                details.join("; ")
            ));
        }
        capabilities.push(CapabilityOutcome {
            capability: requirement.capability.clone(),
            change: requirement.change.clone(),
            status,
            suites: requirement.suites.clone(),
            detail: if details.is_empty() {
                None
            } else {
                Some(details.join("; "))
            },
        });
    }
    (capabilities, reasons)
}

fn capability_status(
    requirement: &RequiredCapability,
    suites: &[SuiteOutcome],
) -> (Status, Vec<String>) {
    let mut status = Status::Passed;
    let mut details = Vec::with_capacity(requirement.suites.len());
    for suite_id in &requirement.suites {
        let Some(suite) = suites.iter().find(|suite| &suite.id == suite_id) else {
            status = Status::Unimplemented;
            details.push(format!("suite {suite_id} has no outcome"));
            continue;
        };
        status = merge_status(status, suite.status);
        if suite.status != Status::Passed {
            details.push(format!("suite {suite_id} is {}", suite.status));
        }
    }
    (status, details)
}

fn unassigned_failure_reasons(
    required: &RequiredCapabilities,
    suites: &[SuiteOutcome],
) -> Vec<String> {
    suites
        .iter()
        .filter(|suite| {
            !required
                .capabilities
                .iter()
                .any(|capability| capability.suites.contains(&suite.id))
                && suite.status == Status::Failed
        })
        .map(|suite| format!("unassigned suite {} failed", suite.id))
        .collect()
}

fn capability_gates(capabilities: &[CapabilityOutcome]) -> Vec<GateResult> {
    capabilities
        .iter()
        .map(|capability| GateResult {
            name: format!("capability:{}", capability.capability),
            status: capability.status,
            detail: capability.detail.clone(),
        })
        .collect()
}

fn merge_status(current: Status, next: Status) -> Status {
    match (current, next) {
        (Status::Failed, _) | (_, Status::Failed) => Status::Failed,
        (Status::Unimplemented, _) | (_, Status::Unimplemented) => Status::Unimplemented,
        (Status::Skipped, _) | (_, Status::Skipped) => Status::Skipped,
        _ => Status::Passed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_status_keeps_the_strongest_failure() {
        assert_eq!(merge_status(Status::Passed, Status::Passed), Status::Passed);
        assert_eq!(
            merge_status(Status::Passed, Status::Skipped),
            Status::Skipped
        );
        assert_eq!(
            merge_status(Status::Skipped, Status::Unimplemented),
            Status::Unimplemented
        );
        assert_eq!(
            merge_status(Status::Unimplemented, Status::Failed),
            Status::Failed
        );
    }
}
