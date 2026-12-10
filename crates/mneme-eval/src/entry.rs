//! Evaluation harness entry points and fixture-manifest loading.
//!
//! The harness reads versioned fixture manifests, runs the suites they
//! register, and produces the report the acceptance recipe consumes.
//! [`scalingstages`] is the entry point of the `first_journey_stages`
//! example: the first-journey stage profiler and the flat-curve scaling gate.
//! [`epistemicbench`] is the entry point of the `epistemic_benchmark`
//! example: the public epistemic memory and scaling benchmark suite (#181).

pub mod epistemicbench;
pub mod scalingstages;
pub mod streamingmd;

pub use crate::receipts::{ExpectedLabel, SyntheticHistory, load_history};

/// Load the required-capability manifest.
pub fn load_required(
    path: &std::path::Path,
) -> Result<crate::cases::RequiredCapabilities, crate::HarnessError> {
    let text = std::fs::read_to_string(path).map_err(|error| crate::HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;
    let required: crate::cases::RequiredCapabilities =
        serde_json::from_str(&text).map_err(|error| crate::HarnessError::Json {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
    required
        .validate()
        .map_err(|message| crate::HarnessError::Fixture {
            path: path.to_path_buf(),
            message,
        })?;
    Ok(required)
}

/// Load the fixture manifest from a fixtures root.
pub fn load_manifest(
    root: &std::path::Path,
) -> Result<crate::cases::FixtureManifest, crate::HarnessError> {
    super::read_manifest(root).map(|(manifest, _digest)| manifest)
}

/// Run every required suite and produce a report.
pub fn run(
    fixtures_root: &std::path::Path,
    required: &crate::cases::RequiredCapabilities,
    generated_at: Option<String>,
) -> Result<crate::summary::Report, crate::HarnessError> {
    let input = collect_run(fixtures_root, required, generated_at.as_deref())?;
    let assessment = assess_run(required, &input.suites);
    let details = report_details(&input.suites);
    Ok(make_report(input, assessment, details, generated_at))
}

struct RunInput {
    fixture_manifest_digest: String,
    fixture_files: Vec<crate::summary::FixtureFileDigest>,
    required_manifest_digest: String,
    suites: Vec<crate::summary::SuiteOutcome>,
}

fn validate_required(
    required: &crate::cases::RequiredCapabilities,
) -> Result<(), crate::HarnessError> {
    required
        .validate()
        .map_err(|message| crate::HarnessError::Input {
            subject: "required capabilities".to_owned(),
            message,
        })
}

fn collect_run(
    fixtures_root: &std::path::Path,
    required: &crate::cases::RequiredCapabilities,
    generated_at: Option<&str>,
) -> Result<RunInput, crate::HarnessError> {
    validate_required(required)?;
    super::validate_generated_at(generated_at)?;
    let (manifest, fixture_manifest_digest) = super::read_manifest(fixtures_root)?;
    let fixture_files = super::fixture_file_digests(fixtures_root)?;
    let required_manifest_digest = super::required_digest(required)?;
    let by_suite = super::group_fixtures(fixtures_root, &manifest);
    let suite_ids = super::all_suite_ids(required, &manifest);
    let suites = super::run_suites(fixtures_root, required, &by_suite, suite_ids)?;
    Ok(RunInput {
        fixture_manifest_digest,
        fixture_files,
        required_manifest_digest,
        suites,
    })
}

struct Assessment {
    totals: crate::summary::Totals,
    capabilities: Vec<crate::summary::CapabilityOutcome>,
    reasons: Vec<String>,
    is_satisfied: bool,
    correctness_gates: Vec<crate::summary::GateResult>,
}

fn assess_run(
    required: &crate::cases::RequiredCapabilities,
    suites: &[crate::summary::SuiteOutcome],
) -> Assessment {
    let totals = super::totals_for_suites(suites);
    let (capabilities, mut reasons) = super::capability_outcomes(required, suites);
    reasons.extend(super::unassigned_failure_reasons(required, suites));
    let is_satisfied = mneme_kernel::verdict::acceptance_satisfied(
        &super::capability_kernel_statuses(&capabilities),
    ) && reasons.is_empty();
    let correctness_gates = super::capability_gates(&capabilities);
    Assessment {
        totals,
        capabilities,
        reasons,
        is_satisfied,
        correctness_gates,
    }
}

struct ReportDetails {
    budgets: Vec<crate::summary::BudgetUsage>,
    latency: Vec<crate::summary::Latency>,
    comparisons: Vec<crate::comparisons::BaselineComparison>,
    executed: Vec<crate::summary::ExecutedObservation>,
}

fn report_details(suites: &[crate::summary::SuiteOutcome]) -> ReportDetails {
    ReportDetails {
        budgets: super::suite_budgets(suites),
        latency: super::suite_latency(suites),
        comparisons: super::suite_comparisons(suites),
        executed: super::suite_executed(suites),
    }
}

fn make_report(
    input: RunInput,
    assessment: Assessment,
    details: ReportDetails,
    generated_at: Option<String>,
) -> crate::summary::Report {
    crate::summary::Report {
        format: crate::summary::REPORT_FORMAT.to_owned(),
        version: crate::summary::REPORT_VERSION,
        fixture_schema_version: crate::cases::FIXTURE_SCHEMA_VERSION,
        fixture_manifest_digest: input.fixture_manifest_digest,
        fixture_files: input.fixture_files,
        required_manifest_digest: input.required_manifest_digest,
        source_revision: option_env!("MNEME_SOURCE_REVISION").map(str::to_owned),
        binary_version: concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION")).to_owned(),
        generated_at,
        capabilities: assessment.capabilities,
        suites: input.suites,
        totals: assessment.totals,
        satisfied: assessment.is_satisfied,
        reasons: assessment.reasons,
        correctness_gates: assessment.correctness_gates,
        quality_metrics: Vec::new(),
        budgets: Vec::new(),
        latency: Vec::new(),
        comparisons: details.comparisons,
        executed: details.executed,
    }
    .with_metrics(Vec::new(), details.budgets, details.latency)
}
