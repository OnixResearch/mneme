//! Reproducible staged memory evaluation.
//!
//! The harness loads versioned fixture manifests, runs every registered suite,
//! and produces a report that distinguishes passed, failed, skipped, and
//! unimplemented behavior. A required suite without a runner or without fixture
//! files is unimplemented, never passing. The report is the evidence source for
//! `just acceptance`; the acceptance recipe decides whether completion is
//! required or whether a development run may proceed with honest gaps.
//!
//! The required-capability manifest also names the case identifiers each
//! required suite's fixtures must hold, so a required suite that loses a case,
//! or gains one the manifest does not declare, fails instead of passing.

#![allow(unknown_lints, module_file_count)] // intentional evaluation module layout
#![forbid(unsafe_code)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod benchmark;
mod branching;
pub mod capture;
pub mod cases;
pub mod comparisons;
pub mod entry;
mod execution;
pub mod fleettrace;
pub mod inet;
pub mod interpretation;
pub mod reader;
mod receipts;
pub mod runmanifest;
mod standin;
pub mod suites;
pub mod summary;

/// The detail of a declared case a required suite's fixture no longer holds.
const REQUIRED_CASE_MISSING: &str = "required case is missing from the fixture";

/// The detail of a fixture case the required-capabilities file does not declare.
const UNDECLARED_CASE: &str = "case is not declared in the required-capabilities file";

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

/// Load the fixture manifest and the digest of its exact bytes.
fn read_manifest(root: &std::path::Path) -> Result<(cases::FixtureManifest, String), HarnessError> {
    let path = root.join("manifest.json");
    let bytes = std::fs::read(&path).map_err(|error| HarnessError::Io {
        path: path.clone(),
        message: error.to_string(),
    })?;
    let manifest: cases::FixtureManifest =
        serde_json::from_slice(&bytes).map_err(|error| HarnessError::Json {
            path: path.clone(),
            message: error.to_string(),
        })?;
    manifest
        .validate()
        .map_err(|message| HarnessError::Fixture {
            path: path.clone(),
            message,
        })?;
    Ok((manifest, digest_bytes(&bytes)))
}

fn validate_generated_at(generated_at: Option<&str>) -> Result<(), HarnessError> {
    match generated_at {
        Some(value) if !summary::is_rfc3339(value) => Err(HarnessError::Input {
            subject: "--generated-at".to_owned(),
            message: format!("{value:?} is not an RFC 3339 timestamp"),
        }),
        _ => Ok(()),
    }
}

fn digest_bytes(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    )
}

fn required_digest(required: &cases::RequiredCapabilities) -> Result<String, HarnessError> {
    let bytes = serde_json::to_vec(required).map_err(|error| HarnessError::Input {
        subject: "required capabilities".to_owned(),
        message: error.to_string(),
    })?;
    Ok(digest_bytes(&bytes))
}

/// Every regular file under the fixture root, so a report names exactly the
/// bytes a run could have read.
fn fixture_file_digests(
    root: &std::path::Path,
) -> Result<Vec<summary::FixtureFileDigest>, HarnessError> {
    let mut pending = vec![std::path::PathBuf::new()];
    let mut files = Vec::new();
    collect_file_digests(root, &mut pending, &mut files)?;
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(files)
}

/// Walk the pending directories, recording every regular file under the root.
///
/// The worklist is bounded by the tree's own entries: the fixture root holds the
/// authored fixture files and their support files, so no count is known before
/// the walk and none is invented.
fn collect_file_digests(
    root: &std::path::Path,
    pending: &mut Vec<std::path::PathBuf>,
    files: &mut Vec<summary::FixtureFileDigest>,
) -> Result<(), HarnessError> {
    while let Some(relative) = pending.pop() {
        let directory = root.join(&relative);
        let entries =
            std::fs::read_dir(&directory).map_err(|error| io_failure(&directory, &error))?;
        for entry in entries {
            let entry = entry.map_err(|error| io_failure(&directory, &error))?;
            let path = entry.path();
            let child = relative.join(entry.file_name());
            let metadata =
                std::fs::symlink_metadata(&path).map_err(|error| io_failure(&path, &error))?;
            if metadata.is_dir() {
                pending.push(child);
            } else if metadata.is_file() {
                let bytes = std::fs::read(&path).map_err(|error| io_failure(&path, &error))?;
                files.push(summary::FixtureFileDigest {
                    path: canonical_relative_text(&child)?,
                    digest: digest_bytes(&bytes),
                });
            } else {
                return Err(HarnessError::Fixture {
                    path,
                    message: "fixture root entries must be regular files or directories".to_owned(),
                });
            }
        }
    }
    Ok(())
}

fn io_failure(path: &std::path::Path, error: &std::io::Error) -> HarnessError {
    HarnessError::Io {
        path: path.to_path_buf(),
        message: error.to_string(),
    }
}

fn canonical_relative_text(path: &std::path::Path) -> Result<String, HarnessError> {
    let mut text = String::new();
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(HarnessError::Fixture {
                path: path.to_path_buf(),
                message: "fixture path must be a plain relative path".to_owned(),
            });
        };
        let Some(part) = part.to_str() else {
            return Err(HarnessError::Fixture {
                path: path.to_path_buf(),
                message: "fixture path must be UTF-8".to_owned(),
            });
        };
        if !text.is_empty() {
            text.push('/');
        }
        text.push_str(part);
    }
    if !mneme_kernel::text::is_canonical_relative_path(text.as_bytes()) {
        return Err(HarnessError::Fixture {
            path: path.to_path_buf(),
            message: "fixture path must be canonical relative".to_owned(),
        });
    }
    Ok(text)
}

fn group_fixtures(
    fixtures_root: &std::path::Path,
    manifest: &cases::FixtureManifest,
) -> std::collections::BTreeMap<String, Vec<cases::ResolvedFixture>> {
    let mut by_suite: std::collections::BTreeMap<String, Vec<cases::ResolvedFixture>> =
        std::collections::BTreeMap::new();
    for entry in &manifest.fixtures {
        by_suite
            .entry(entry.suite.clone())
            .or_default()
            .push(cases::ResolvedFixture {
                entry: entry.clone(),
                path: fixtures_root.join(&entry.path),
            });
    }
    by_suite
}

fn all_suite_ids(
    required: &cases::RequiredCapabilities,
    manifest: &cases::FixtureManifest,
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
    required: &cases::RequiredCapabilities,
    by_suite: &std::collections::BTreeMap<String, Vec<cases::ResolvedFixture>>,
    suite_ids: std::collections::BTreeSet<String>,
) -> Result<Vec<summary::SuiteOutcome>, HarnessError> {
    let mut suites = Vec::with_capacity(suite_ids.len());
    for suite_id in suite_ids {
        suites.push(run_suite(fixtures_root, required, by_suite, &suite_id)?);
    }
    Ok(suites)
}

/// The requirement a suite id belongs to, if the required file declares it.
fn suite_requirement<'a>(
    required: &'a cases::RequiredCapabilities,
    suite_id: &str,
) -> Option<&'a cases::RequiredCapability> {
    required
        .capabilities
        .iter()
        .find(|capability| capability.suites.iter().any(|id| id == suite_id))
}

/// The capability a suite evidences, or `unassigned` off the required file.
fn capability_name(requirement: Option<&cases::RequiredCapability>) -> String {
    requirement
        .map(|capability| capability.capability.clone())
        .unwrap_or_else(|| "unassigned".to_owned())
}

/// The identity a suite outcome is recorded under.
struct SuiteIdentity<'a> {
    id: &'a str,
    capability: String,
}

/// Run one suite named by the required file or the manifest, then reconcile it.
fn run_suite(
    fixtures_root: &std::path::Path,
    required: &cases::RequiredCapabilities,
    by_suite: &std::collections::BTreeMap<String, Vec<cases::ResolvedFixture>>,
    suite_id: &str,
) -> Result<summary::SuiteOutcome, HarnessError> {
    let requirement = suite_requirement(required, suite_id);
    let identity = SuiteIdentity {
        id: suite_id,
        capability: capability_name(requirement),
    };
    let entries = by_suite.get(suite_id).map(Vec::as_slice);
    let declared = requirement
        .and_then(|capability| capability.cases.get(suite_id))
        .map(Vec::as_slice);
    let declared_ids = fixture_case_ids(entries)?;
    let mut outcome = execute_suite(fixtures_root, entries, &declared_ids, &identity)?;
    // The required file, not a runner literal, decides which capability a
    // suite evidences and which id it is recorded under.
    outcome.id = identity.id.to_owned();
    outcome.capability = identity.capability;
    reject_duplicate_case_ids(fixtures_root, &outcome)?;
    // A required suite's case set is declared, so a fixture that lost a case
    // it must hold, or gained one the required file does not name, cannot
    // pass. Suites outside the required file are not checked.
    Ok(enforce_declared(declared, &declared_ids, outcome))
}

/// Run a suite's registered executor, or say why it cannot supply evidence.
fn execute_suite(
    fixtures_root: &std::path::Path,
    entries: Option<&[cases::ResolvedFixture]>,
    declared_ids: &std::collections::BTreeSet<String>,
    identity: &SuiteIdentity<'_>,
) -> Result<summary::SuiteOutcome, HarnessError> {
    let Some(runner) = suites::runner_for(identity.id) else {
        let detail =
            if !cfg!(feature = "desktop-ui") && suites::DESKTOP_UI_SUITES.contains(&identity.id) {
                "requires the `desktop-ui` feature (`mneme-desktop` + `iced`)"
            } else {
                "no implemented runner for this required suite"
            };
        return absent_suite(identity, detail);
    };
    let Some(entries) = entries else {
        return absent_suite(identity, "required suite has no registered fixture files");
    };
    if declared_ids.is_empty() {
        return absent_suite(identity, "suite has no cases");
    }
    runner(fixtures_root, entries)
}

/// An unimplemented outcome, never a failure verdict about the implementation.
fn absent_suite(
    identity: &SuiteIdentity<'_>,
    detail: &str,
) -> Result<summary::SuiteOutcome, HarnessError> {
    Ok(summary::SuiteOutcome::unimplemented(
        identity.id.to_owned(),
        identity.capability.clone(),
        detail,
    ))
}

/// The case identifiers the suite's fixture files declare.
///
/// A suite the fixtures do not cover declares none, which is what makes its
/// outcome unimplemented rather than empty.
fn fixture_case_ids(
    fixtures: Option<&[cases::ResolvedFixture]>,
) -> Result<std::collections::BTreeSet<String>, HarnessError> {
    let mut ids = std::collections::BTreeSet::new();
    let Some(fixtures) = fixtures else {
        return Ok(ids);
    };
    for fixture in fixtures {
        for case in suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            ids.insert(case.id);
        }
    }
    Ok(ids)
}

/// Refuse a required suite whose outcome does not carry its declared cases.
///
/// A declared case the fixture lost is missing evidence, and a fixture case the
/// required file does not name is unrecorded coverage; both are failed cases, so
/// the suite and its capability fail through the ordinary status aggregation.
/// The suite is rebuilt through its constructor to keep the totals consistent.
fn enforce_declared_cases(
    declared: &[String],
    fixture_ids: &std::collections::BTreeSet<String>,
    mut outcome: summary::SuiteOutcome,
) -> summary::SuiteOutcome {
    if outcome.cases.is_empty() {
        return outcome;
    }
    let missing = mark_declared_cases(declared, fixture_ids, &mut outcome.cases);
    fail_undeclared_cases(declared, &mut outcome.cases);
    outcome.cases.extend(missing);
    rebuild_suite(outcome)
}

/// Apply the declared-case rule only when the required file names the suite.
fn enforce_declared(
    declared: Option<&[String]>,
    fixture_ids: &std::collections::BTreeSet<String>,
    outcome: summary::SuiteOutcome,
) -> summary::SuiteOutcome {
    match declared {
        Some(declared) => enforce_declared_cases(declared, fixture_ids, outcome),
        None => outcome,
    }
}

/// Fail each declared case the fixture lost, returning rows for unrecorded ids.
fn mark_declared_cases(
    declared: &[String],
    fixture_ids: &std::collections::BTreeSet<String>,
    cases: &mut [summary::CaseOutcome],
) -> Vec<summary::CaseOutcome> {
    let mut missing = Vec::with_capacity(declared.len());
    for id in declared {
        // A runner that pins its own case set already refused a case its
        // fixture lost: keep its refusal, and name the declared-case rule in
        // front of it instead of recording the same identifier twice.
        let Some(index) = cases.iter().position(|case| &case.id == id) else {
            // No outcome row carries the identifier, so the case is missing
            // even if the fixture still declares it.
            missing.push(summary::CaseOutcome::failed(
                id.clone(),
                REQUIRED_CASE_MISSING,
            ));
            continue;
        };
        if fixture_ids.contains(id) {
            continue;
        }
        let detail = missing_detail(cases[index].detail.as_deref());
        cases[index] = summary::CaseOutcome::failed(id.clone(), detail);
    }
    missing
}

/// Fail each fixture case the required file does not declare.
fn fail_undeclared_cases(declared: &[String], cases: &mut [summary::CaseOutcome]) {
    for case in cases {
        if !declared.contains(&case.id) {
            let detail = undeclared_detail(case.detail.as_deref());
            *case = summary::CaseOutcome::failed(case.id.clone(), detail);
        }
    }
}

/// Rebuild the suite through its constructor so the totals stay consistent.
fn rebuild_suite(outcome: summary::SuiteOutcome) -> summary::SuiteOutcome {
    let summary::SuiteOutcome {
        id,
        capability,
        detail,
        cases,
        budgets,
        latency,
        comparisons,
        executed,
        ..
    } = outcome;
    let mut suite = summary::SuiteOutcome::from_cases(id, capability, cases)
        .with_measurements(budgets, latency)
        .with_comparisons(comparisons)
        .with_executed(executed);
    suite.detail = detail;
    suite
}

/// The detail of a declared case the fixture no longer holds.
fn missing_detail(refusal: Option<&str>) -> String {
    match refusal {
        Some(refusal) => format!("{REQUIRED_CASE_MISSING}; {refusal}"),
        None => REQUIRED_CASE_MISSING.to_owned(),
    }
}

/// The detail of a fixture case the required file does not declare.
fn undeclared_detail(detail: Option<&str>) -> String {
    match detail {
        Some(detail) => format!("{UNDECLARED_CASE}; {detail}"),
        None => UNDECLARED_CASE.to_owned(),
    }
}

fn reject_duplicate_case_ids(
    fixtures_root: &std::path::Path,
    outcome: &summary::SuiteOutcome,
) -> Result<(), HarnessError> {
    let mut seen = std::collections::BTreeSet::new();
    for case in &outcome.cases {
        if !seen.insert(case.id.as_str()) {
            return Err(HarnessError::Fixture {
                path: fixtures_root.join("manifest.json"),
                message: format!(
                    "suite {} records duplicate case id {:?}",
                    outcome.id, case.id
                ),
            });
        }
    }
    Ok(())
}

fn totals_for_suites(suites: &[summary::SuiteOutcome]) -> summary::Totals {
    let mut totals = summary::Totals::default();
    for suite in suites {
        if suite.cases.is_empty() {
            // A suite that produced no cases is unimplemented work; counting
            // only cases would report it as zero.
            totals.add(suite.status);
        } else {
            for case in &suite.cases {
                totals.add(case.status);
            }
        }
    }
    totals
}

fn suite_budgets(suites: &[summary::SuiteOutcome]) -> Vec<summary::BudgetUsage> {
    suites
        .iter()
        .flat_map(|suite| suite.budgets.iter().cloned())
        .collect()
}

fn suite_latency(suites: &[summary::SuiteOutcome]) -> Vec<summary::Latency> {
    suites
        .iter()
        .flat_map(|suite| suite.latency.iter().cloned())
        .collect()
}

fn suite_comparisons(suites: &[summary::SuiteOutcome]) -> Vec<comparisons::BaselineComparison> {
    suites
        .iter()
        .flat_map(|suite| suite.comparisons.iter().cloned())
        .collect()
}

fn suite_executed(suites: &[summary::SuiteOutcome]) -> Vec<summary::ExecutedObservation> {
    suites
        .iter()
        .flat_map(|suite| suite.executed.iter().cloned())
        .collect()
}

fn capability_outcomes(
    required: &cases::RequiredCapabilities,
    suites: &[summary::SuiteOutcome],
) -> (Vec<summary::CapabilityOutcome>, Vec<String>) {
    let mut reasons = Vec::with_capacity(required.capabilities.len());
    let mut capabilities = Vec::with_capacity(required.capabilities.len());
    if required.capabilities.is_empty() {
        reasons.push(
            "no required capabilities are declared: strict acceptance needs at least one capability"
                .to_owned(),
        );
    }
    for requirement in &required.capabilities {
        let (status, details) = capability_status(requirement, suites);
        if status != summary::Status::Passed {
            reasons.push(capability_refusal(requirement, status, &details));
        }
        capabilities.push(capability_outcome(requirement, status, details));
    }
    (capabilities, reasons)
}

/// The reason line a failed capability contributes to the report.
fn capability_refusal(
    requirement: &cases::RequiredCapability,
    status: summary::Status,
    details: &[String],
) -> String {
    let evidence = if details.is_empty() {
        "no suites declared".to_owned()
    } else {
        details.join("; ")
    };
    format!("{}: {status} ({evidence})", requirement.capability)
}

/// The report row for one required capability.
fn capability_outcome(
    requirement: &cases::RequiredCapability,
    status: summary::Status,
    details: Vec<String>,
) -> summary::CapabilityOutcome {
    let detail = if details.is_empty() {
        None
    } else {
        Some(details.join("; "))
    };
    summary::CapabilityOutcome {
        capability: requirement.capability.clone(),
        change: requirement.change.clone(),
        status,
        suites: requirement.suites.clone(),
        detail,
    }
}

fn capability_status(
    requirement: &cases::RequiredCapability,
    suites: &[summary::SuiteOutcome],
) -> (summary::Status, Vec<String>) {
    let mut observed = Vec::with_capacity(requirement.suites.len());
    let mut details = Vec::with_capacity(requirement.suites.len());
    if requirement.suites.is_empty() {
        details.push("capability declares no required suites".to_owned());
    }
    for suite_id in &requirement.suites {
        let suite = suites.iter().find(|suite| &suite.id == suite_id);
        observed.push(suite_kernel_status(suite));
        if let Some(detail) = suite_refusal(suite_id, suite) {
            details.push(detail);
        }
    }
    let status = summary::Status::from_kernel(mneme_kernel::verdict::aggregate(&observed));
    (status, details)
}

/// The kernel status a suite contributes, or unimplemented when absent.
fn suite_kernel_status(suite: Option<&summary::SuiteOutcome>) -> mneme_kernel::verdict::Status {
    match suite {
        Some(suite) => suite.status.to_kernel(),
        None => mneme_kernel::verdict::Status::Unimplemented,
    }
}

/// The detail line a suite contributes when it did not pass.
fn suite_refusal(suite_id: &str, suite: Option<&summary::SuiteOutcome>) -> Option<String> {
    match suite {
        Some(suite) if suite.status == summary::Status::Passed => None,
        Some(suite) => Some(match &suite.detail {
            Some(detail) => format!("suite {suite_id} is {} ({detail})", suite.status),
            None => format!("suite {suite_id} is {}", suite.status),
        }),
        None => Some(format!("suite {suite_id} has no outcome")),
    }
}

fn capability_kernel_statuses(
    capabilities: &[summary::CapabilityOutcome],
) -> Vec<mneme_kernel::verdict::Status> {
    capabilities
        .iter()
        .map(|capability| capability.status.to_kernel())
        .collect()
}

fn unassigned_failure_reasons(
    required: &cases::RequiredCapabilities,
    suites: &[summary::SuiteOutcome],
) -> Vec<String> {
    suites
        .iter()
        .filter(|suite| {
            !required
                .capabilities
                .iter()
                .any(|capability| capability.suites.contains(&suite.id))
                && suite.status == summary::Status::Failed
        })
        .map(|suite| format!("unassigned suite {} failed", suite.id))
        .collect()
}

fn capability_gates(capabilities: &[summary::CapabilityOutcome]) -> Vec<summary::GateResult> {
    capabilities
        .iter()
        .map(|capability| summary::GateResult {
            name: format!("capability:{}", capability.capability),
            status: capability.status,
            detail: capability.detail.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn kernel_status_mapping_roundtrips_every_variant() {
        for status in [
            crate::summary::Status::Passed,
            crate::summary::Status::Failed,
            crate::summary::Status::Skipped,
            crate::summary::Status::Unimplemented,
        ] {
            assert_eq!(
                crate::summary::Status::from_kernel(status.to_kernel()),
                status
            );
        }
        assert_eq!(
            crate::summary::Status::from_kernel(mneme_kernel::verdict::aggregate(&[])),
            crate::summary::Status::Unimplemented
        );
        assert_eq!(
            crate::summary::Status::from_kernel(mneme_kernel::verdict::merge(
                crate::summary::Status::Skipped.to_kernel(),
                crate::summary::Status::Failed.to_kernel()
            )),
            crate::summary::Status::Failed
        );
    }
}
