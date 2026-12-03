//! Evaluation harness entry points and fixture-manifest loading.
//!
//! The harness reads versioned fixture manifests, runs the suites they
//! register, and produces the report the acceptance recipe consumes.

use crate::cases;
use crate::cases::{FixtureManifest, RequiredCapabilities};
use crate::summary::{REPORT_FORMAT, REPORT_VERSION, Report};
use crate::{
    all_suite_ids, capability_gates, capability_kernel_statuses, capability_outcomes,
    fixture_file_digests, group_fixtures, read_manifest, reject_duplicate_case_ids,
    required_digest, run_suites, suite_budgets, suite_comparisons, suite_executed, suite_latency,
    totals_for_suites, unassigned_failure_reasons, validate_generated_at,
};

pub use crate::receipts::{ExpectedLabel, SyntheticHistory, load_history};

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
    /// A caller-supplied argument or manifest is malformed.
    Input { subject: String, message: String },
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
            HarnessError::Input { subject, message } => {
                write!(formatter, "{subject}: {message}")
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
    read_manifest(root).map(|(manifest, _digest)| manifest)
}

/// Run every required suite and produce a report.
pub fn run(
    fixtures_root: &std::path::Path,
    required: &RequiredCapabilities,
    generated_at: Option<String>,
) -> Result<Report, HarnessError> {
    required.validate().map_err(|message| HarnessError::Input {
        subject: "required capabilities".to_owned(),
        message,
    })?;
    validate_generated_at(generated_at.as_deref())?;
    let (manifest, fixture_manifest_digest) = read_manifest(fixtures_root)?;
    let fixture_files = fixture_file_digests(fixtures_root)?;
    let required_manifest_digest = required_digest(required)?;
    let by_suite = group_fixtures(fixtures_root, &manifest);
    let suite_ids = all_suite_ids(required, &manifest);
    let suites = run_suites(fixtures_root, required, &by_suite, suite_ids)?;
    let totals = totals_for_suites(&suites);
    let (capabilities, mut reasons) = capability_outcomes(required, &suites);
    reasons.extend(unassigned_failure_reasons(required, &suites));
    let is_satisfied =
        mneme_kernel::verdict::acceptance_satisfied(&capability_kernel_statuses(&capabilities))
            && reasons.is_empty();
    let correctness_gates = capability_gates(&capabilities);
    let budgets = suite_budgets(&suites);
    let latency = suite_latency(&suites);
    let comparisons = suite_comparisons(&suites);
    let executed = suite_executed(&suites);
    Ok(Report {
        format: REPORT_FORMAT.to_owned(),
        version: REPORT_VERSION,
        fixture_schema_version: cases::FIXTURE_SCHEMA_VERSION,
        fixture_manifest_digest,
        fixture_files,
        required_manifest_digest,
        source_revision: option_env!("MNEME_SOURCE_REVISION").map(str::to_owned),
        binary_version: concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION")).to_owned(),
        generated_at,
        capabilities,
        suites,
        totals,
        satisfied: is_satisfied,
        reasons,
        correctness_gates,
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
        comparisons,
        executed,
    }
    .with_metrics(Vec::new(), budgets, latency))
}
