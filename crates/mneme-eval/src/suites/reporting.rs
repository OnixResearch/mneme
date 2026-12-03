//! Report gates, metrics, budgets, and latency over real harness runs.
//!
//! Every case writes a scratch fixture root, runs the real harness over it with
//! [`crate::entry::run`], and compares the report's machine fields, its human rendering
//! and its on-disk artifact with expectations authored in its fixture. No
//! [`crate::summary::Report`] is built by hand here, so a defect in aggregation,
//! digest binding, skip resolution or rendering makes a case fail.

use serde::Deserialize;

/// One inline fixture file written into a scratch fixture root.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ScratchFixture {
    id: String,
    suite: String,
    path: String,
    #[serde(default = "String::new")]
    description: String,
    /// The exact fixture-file body.
    file: serde_json::Value,
}

/// What one scratch run must observe.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunExpectation {
    satisfied: bool,
    #[serde(default = "Vec::new")]
    human_contains: Vec<String>,
    #[serde(default = "Vec::new")]
    human_lacks: Vec<String>,
    #[serde(default = "std::collections::BTreeMap::new")]
    case_status: std::collections::BTreeMap<String, String>,
    #[serde(default = "std::collections::BTreeMap::new")]
    suite_status: std::collections::BTreeMap<String, String>,
    #[serde(default = "std::collections::BTreeMap::new")]
    capability_status: std::collections::BTreeMap<String, String>,
    /// Texts the report's own reason list must contain.
    #[serde(default = "Vec::new")]
    reasons_contain: Vec<String>,
    #[serde(default = "Vec::new")]
    budget_gates: Vec<String>,
    #[serde(default)]
    expect_budgets: bool,
    #[serde(default)]
    expect_latency: bool,
    #[serde(default)]
    expect_manifest_digest_bound: bool,
    /// Latency summaries the report must carry, with declared expectations.
    #[serde(default = "Vec::new")]
    latency_samples: Vec<LatencySpec>,
    /// Quality metrics the report must carry.
    #[serde(default = "Vec::new")]
    quality_metrics: Vec<QualitySpec>,
}

/// One latency summary and the values it must summarize to.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LatencySpec {
    name: String,
    /// Raw millisecond samples fed to the production summary.
    samples: Vec<u64>,
    expect_samples: usize,
    expect_total_ms: u64,
    expect_min_ms: Option<u64>,
    expect_max_ms: Option<u64>,
    expect_p50_ms: Option<u64>,
    expect_p95_ms: Option<u64>,
}

/// One quality observation the report must carry.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct QualitySpec {
    name: String,
    value: f64,
    unit: String,
    samples: usize,
}

/// One scratch harness run and the expectation its report must meet.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RunSpec {
    #[serde(default = "Vec::new")]
    required: Vec<ScratchRequirement>,
    #[serde(default = "Vec::new")]
    fixtures: Vec<ScratchFixture>,
    /// Support files copied from the real fixture root into the scratch root.
    #[serde(default = "Vec::new")]
    support_files: Vec<String>,
    expectation: RunExpectation,
}

/// One required capability the scratch run loads, before the case lists it must
/// declare are derived from the fixtures the scratch root holds.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScratchRequirement {
    capability: String,
    change: String,
    suites: Vec<String>,
}

fn decode(case: &crate::cases::Case) -> Result<RunSpec, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid run specification: {error}",
            case.id
        )
    })
}

fn run_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let spec = decode(case)?;
    let scratch =
        tempfile::tempdir().map_err(|error| format!("cannot create a scratch root: {error}"))?;
    let (report, written) = write_and_run(root, scratch.path(), &spec)?;
    let report = apply_metrics(report, &spec.expectation)?;
    check_fixture_inventory(&report, &written)?;
    check_report(&report, &spec.expectation)?;
    check_machine_report(&report, &spec.expectation)?;
    check_human_report(&report.render_human(), &spec.expectation)?;
    check_report_artifact(scratch.path(), &report, &spec.expectation)
}

/// Attach the declared latency and quality observations to the real run.
///
/// The report comes from `crate::entry::run`; the observations are produced by the
/// production summary functions (`Latency::from_samples`) and attached by the
/// production `Report::with_metrics` path, so nothing here is a hand-built
/// report. The declared summary values are checked against the observed ones
/// before rendering.
fn apply_metrics(
    report: crate::summary::Report,
    expectation: &RunExpectation,
) -> Result<crate::summary::Report, String> {
    if expectation.quality_metrics.is_empty() && expectation.latency_samples.is_empty() {
        return Ok(report);
    }
    let quality = expectation
        .quality_metrics
        .iter()
        .map(|spec| crate::summary::QualityMetric {
            name: spec.name.clone(),
            value: spec.value,
            unit: spec.unit.clone(),
            samples: spec.samples,
        })
        .collect();
    let mut latency = Vec::with_capacity(expectation.latency_samples.len());
    for spec in &expectation.latency_samples {
        let observed = crate::summary::Latency::from_samples(spec.name.clone(), &spec.samples);
        check_latency_summary(&observed, spec)?;
        latency.push(observed);
    }
    Ok(report.with_metrics(quality, Vec::new(), latency))
}

fn check_latency_summary(
    observed: &crate::summary::Latency,
    spec: &LatencySpec,
) -> Result<(), String> {
    if observed.samples != spec.expect_samples
        || observed.total_ms != spec.expect_total_ms
        || observed.min_ms != spec.expect_min_ms
        || observed.max_ms != spec.expect_max_ms
        || observed.p50_ms != spec.expect_p50_ms
        || observed.p95_ms != spec.expect_p95_ms
    {
        return Err(format!(
            "latency {} summarized {:?} instead of the declared samples {:?}: {} samples, {} ms total, min {:?}, max {:?}, p50 {:?}, p95 {:?}",
            spec.name,
            observed,
            spec.samples,
            spec.expect_samples,
            spec.expect_total_ms,
            spec.expect_min_ms,
            spec.expect_max_ms,
            spec.expect_p50_ms,
            spec.expect_p95_ms
        ));
    }
    Ok(())
}

fn write_and_run(
    real_root: &std::path::Path,
    scratch_root: &std::path::Path,
    spec: &RunSpec,
) -> Result<(crate::summary::Report, Vec<String>), String> {
    let (manifest_bytes, written) = write_scratch_root(real_root, scratch_root, spec)?;
    let required = required_capabilities(real_root, scratch_root, &spec.required)?;
    let report = crate::entry::run(scratch_root, &required, None)
        .map_err(|error| format!("the harness run failed: {error}"))?;
    check_manifest_digest(&report, &manifest_bytes, spec)?;
    Ok((report, written))
}

/// Check the report bound the exact manifest bytes the scratch root loaded.
fn check_manifest_digest(
    report: &crate::summary::Report,
    manifest_bytes: &[u8],
    spec: &RunSpec,
) -> Result<(), String> {
    let digest = manifest_digest(manifest_bytes);
    if spec.expectation.expect_manifest_digest_bound && report.fixture_manifest_digest != digest {
        return Err(format!(
            "the report bound {} instead of the manifest bytes it loaded ({digest})",
            report.fixture_manifest_digest
        ));
    }
    if !report.fixture_manifest_digest.starts_with("sha256:") {
        return Err(format!(
            "the report carries a fixture digest without the sha256: prefix: {:?}",
            report.fixture_manifest_digest
        ));
    }
    Ok(())
}

fn manifest_digest(manifest_bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(
            manifest_bytes,
            mneme_core::HashAlgorithm::Sha256,
        )
        .to_hex()
    )
}

/// Build the required capabilities the scratch run loads, naming the cases each
/// required suite's fixtures hold.
///
/// The required file must declare its case lists, and a list derived from the
/// scratch fixtures cannot drift from the files the run reads. A suite the
/// scratch run writes no fixture for borrows the real fixture root's
/// identifiers, which keeps the declaration honest for a suite the harness
/// reports unimplemented.
fn required_capabilities(
    real_root: &std::path::Path,
    scratch_root: &std::path::Path,
    requirements: &[ScratchRequirement],
) -> Result<crate::cases::RequiredCapabilities, String> {
    let mut capabilities = Vec::with_capacity(requirements.len());
    for requirement in requirements {
        capabilities.push(crate::cases::RequiredCapability {
            capability: requirement.capability.clone(),
            change: requirement.change.clone(),
            suites: requirement.suites.clone(),
            cases: declared_cases(real_root, scratch_root, &requirement.suites)?,
        });
    }
    Ok(crate::cases::RequiredCapabilities {
        format: crate::cases::REQUIRED_FORMAT.to_owned(),
        version: crate::cases::FIXTURE_SCHEMA_VERSION,
        capabilities,
    })
}

/// The case identifiers each suite's fixtures declare.
fn declared_cases(
    real_root: &std::path::Path,
    scratch_root: &std::path::Path,
    suites: &[String],
) -> Result<std::collections::BTreeMap<String, Vec<String>>, String> {
    suites
        .iter()
        .map(|suite| {
            let scratch_ids = suite_case_ids(scratch_root, suite)?;
            let ids = if scratch_ids.is_empty() {
                suite_case_ids(real_root, suite)?
            } else {
                scratch_ids
            };
            Ok((suite.clone(), ids))
        })
        .collect()
}

/// The case identifiers the fixtures of one suite declare under `root`.
fn suite_case_ids(root: &std::path::Path, suite: &str) -> Result<Vec<String>, String> {
    let path = root.join("manifest.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let manifest: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("cannot decode {}: {error}", path.display()))?;
    let mut ids = Vec::new();
    let Some(entries) = manifest["fixtures"].as_array() else {
        return Ok(ids);
    };
    for entry in entries {
        if entry["suite"].as_str() != Some(suite) {
            continue;
        }
        let Some(relative) = entry["path"].as_str() else {
            continue;
        };
        let file = root.join(relative);
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        let document: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("cannot decode {}: {error}", file.display()))?;
        let Some(declared) = document["cases"].as_array() else {
            continue;
        };
        ids.reserve(declared.len());
        for case in declared {
            let Some(id) = case["id"].as_str() else {
                continue;
            };
            if !ids.iter().any(|existing| existing.as_str() == id) {
                ids.push(id.to_owned());
            }
        }
    }
    Ok(ids)
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn write_scratch_root(
    real_root: &std::path::Path,
    scratch_root: &std::path::Path,
    spec: &RunSpec,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut written = Vec::with_capacity(spec.fixtures.len() + spec.support_files.len() + 1);
    for support in &spec.support_files {
        let source = crate::suites::checked_path(real_root, support)?;
        let bytes = std::fs::read(&source)
            .map_err(|error| format!("cannot read {}: {error}", source.display()))?;
        write_scratch_file(scratch_root, support, &bytes)?;
        written.push(support.clone());
    }
    let mut entries = Vec::with_capacity(spec.fixtures.len());
    for fixture in &spec.fixtures {
        let body = serde_json::to_vec_pretty(&fixture.file)
            .map_err(|error| format!("cannot encode scratch fixture {}: {error}", fixture.id))?;
        write_scratch_file(scratch_root, &fixture.path, &body)?;
        written.push(fixture.path.clone());
        entries.push(serde_json::json!({
            "id": fixture.id.as_str(),
            "suite": fixture.suite.as_str(),
            "path": fixture.path.as_str(),
            "description": fixture.description.as_str(),
        }));
    }
    let manifest = serde_json::json!({
        "format": crate::cases::MANIFEST_FORMAT,
        "version": crate::cases::FIXTURE_SCHEMA_VERSION,
        "fixtures": entries,
    });
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| format!("cannot encode the scratch manifest: {error}"))?;
    write_scratch_file(scratch_root, "manifest.json", &manifest_bytes)?;
    written.push("manifest.json".to_owned());
    Ok((manifest_bytes, written))
}

fn write_scratch_file(
    scratch_root: &std::path::Path,
    relative: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let path = crate::suites::checked_path(scratch_root, relative)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    std::fs::write(&path, bytes)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn check_fixture_inventory(
    report: &crate::summary::Report,
    written: &[String],
) -> Result<(), String> {
    if report.fixture_files.is_empty() {
        return Err("the report lists no fixture files".to_owned());
    }
    for path in written {
        if !report.fixture_files.iter().any(|file| &file.path == path) {
            return Err(format!("the report inventory is missing {path}"));
        }
    }
    Ok(())
}

fn check_report(
    report: &crate::summary::Report,
    expectation: &RunExpectation,
) -> Result<(), String> {
    if report.satisfied != expectation.satisfied {
        return Err(format!(
            "the report is satisfied={} but the fixture declares {}: {:?}",
            report.satisfied, expectation.satisfied, report.reasons
        ));
    }
    check_declared_statuses(report, expectation)?;
    for gate in &expectation.budget_gates {
        if !report
            .correctness_gates
            .iter()
            .any(|observed| &observed.name == gate)
        {
            return Err(format!("the report carries no correctness gate {gate}"));
        }
    }
    for required in &expectation.reasons_contain {
        if !report
            .reasons
            .iter()
            .any(|reason| reason.contains(required.as_str()))
        {
            return Err(format!(
                "the report's reasons lack {required:?}: {:?}",
                report.reasons
            ));
        }
    }
    if expectation.expect_budgets && report.budgets.is_empty() {
        return Err("the report carries no measured budget".to_owned());
    }
    if expectation.expect_latency && report.latency.is_empty() {
        return Err("the report carries no measured latency".to_owned());
    }
    Ok(())
}

/// Every case, suite and capability status the fixture declares must be the
/// status the report recorded for it.
fn check_declared_statuses(
    report: &crate::summary::Report,
    expectation: &RunExpectation,
) -> Result<(), String> {
    for (id, status) in &expectation.case_status {
        let observed = report
            .suites
            .iter()
            .flat_map(|suite| suite.cases.iter())
            .find(|case| &case.id == id)
            .ok_or_else(|| format!("the report has no case {id}"))?;
        if observed.status.as_str() != status {
            return Err(format!(
                "case {id} is {} but the fixture declares {status}",
                observed.status
            ));
        }
    }
    for (id, status) in &expectation.suite_status {
        let observed = report
            .suites
            .iter()
            .find(|suite| &suite.id == id)
            .ok_or_else(|| format!("the report has no suite {id}"))?;
        if observed.status.as_str() != status {
            return Err(format!(
                "suite {id} is {} but the fixture declares {status}",
                observed.status
            ));
        }
    }
    for (id, status) in &expectation.capability_status {
        let observed = report
            .capabilities
            .iter()
            .find(|capability| &capability.capability == id)
            .ok_or_else(|| format!("the report has no capability {id}"))?;
        if observed.status.as_str() != status {
            return Err(format!(
                "capability {id} is {} but the fixture declares {status}",
                observed.status
            ));
        }
    }
    Ok(())
}

fn check_machine_report(
    report: &crate::summary::Report,
    expectation: &RunExpectation,
) -> Result<(), String> {
    let json = serde_json::to_value(report)
        .map_err(|error| format!("the report does not serialize: {error}"))?;
    if json["satisfied"] != serde_json::Value::Bool(expectation.satisfied) {
        return Err(format!(
            "the machine report lost the satisfaction decision: {json}"
        ));
    }
    for (id, status) in &expectation.case_status {
        let recorded = json["suites"]
            .as_array()
            .and_then(|suites| {
                suites
                    .iter()
                    .flat_map(|suite| suite["cases"].as_array().into_iter().flatten())
                    .find(|case| case["id"] == serde_json::Value::String(id.clone()))
            })
            .map(|case| case["status"].clone())
            .ok_or_else(|| format!("the machine report has no case {id}"))?;
        if recorded != serde_json::Value::String(status.clone()) {
            return Err(format!(
                "the machine report records case {id} as {recorded} instead of {status}"
            ));
        }
    }
    if expectation.expect_budgets
        && json["budgets"]
            .as_array()
            .is_none_or(|values| values.is_empty())
    {
        return Err(format!("the machine report lost its budgets: {json}"));
    }
    if expectation.expect_latency
        && json["latency"]
            .as_array()
            .is_none_or(|values| values.is_empty())
    {
        return Err(format!("the machine report lost its latency: {json}"));
    }
    check_machine_latency(&json, expectation)?;
    check_machine_quality(&json, expectation)
}

/// The machine report's latency summaries must carry the declared samples.
fn check_machine_latency(
    json: &serde_json::Value,
    expectation: &RunExpectation,
) -> Result<(), String> {
    for (index, spec) in expectation.latency_samples.iter().enumerate() {
        let recorded = json["latency"].get(index).ok_or_else(|| {
            format!(
                "the machine report carries no latency summary {}",
                spec.name
            )
        })?;
        if recorded["name"] != serde_json::json!(spec.name.as_str())
            || recorded["samples"] != serde_json::json!(spec.expect_samples)
            || recorded["total_ms"] != serde_json::json!(spec.expect_total_ms)
            || recorded.get("min_ms").and_then(serde_json::Value::as_u64) != spec.expect_min_ms
            || recorded.get("max_ms").and_then(serde_json::Value::as_u64) != spec.expect_max_ms
            || recorded.get("p50_ms").and_then(serde_json::Value::as_u64) != spec.expect_p50_ms
            || recorded.get("p95_ms").and_then(serde_json::Value::as_u64) != spec.expect_p95_ms
        {
            return Err(format!(
                "the machine report records latency {} as {recorded} instead of the declared summary",
                spec.name
            ));
        }
    }
    Ok(())
}

/// The machine report's quality metrics must carry the declared observations.
fn check_machine_quality(
    json: &serde_json::Value,
    expectation: &RunExpectation,
) -> Result<(), String> {
    for (index, spec) in expectation.quality_metrics.iter().enumerate() {
        let recorded = json["quality_metrics"]
            .get(index)
            .ok_or_else(|| format!("the machine report carries no quality metric {}", spec.name))?;
        if recorded["name"] != serde_json::json!(spec.name.as_str())
            || recorded["value"] != serde_json::json!(spec.value)
            || recorded["unit"] != serde_json::json!(spec.unit.as_str())
            || recorded["samples"] != serde_json::json!(spec.samples)
        {
            return Err(format!(
                "the machine report records quality metric {} as {recorded} instead of the declared observation",
                spec.name
            ));
        }
    }
    Ok(())
}

fn check_human_report(human: &str, expectation: &RunExpectation) -> Result<(), String> {
    for required in &expectation.human_contains {
        if !human.contains(required.as_str()) {
            return Err(format!("the human report lacks {required:?}: {human}"));
        }
    }
    for refused in &expectation.human_lacks {
        if human.contains(refused.as_str()) {
            return Err(format!("the human report claims {refused:?}: {human}"));
        }
    }
    Ok(())
}

fn check_report_artifact(
    scratch_root: &std::path::Path,
    report: &crate::summary::Report,
    expectation: &RunExpectation,
) -> Result<(), String> {
    let path = scratch_root.join("report.json");
    report
        .write_atomic(&path)
        .map_err(|error| format!("cannot write the report artifact: {error}"))?;
    let text = std::fs::read_to_string(&path)
        .map_err(|error| format!("cannot read the report artifact: {error}"))?;
    let decoded: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("the report artifact is not JSON: {error}"))?;
    if decoded["satisfied"] != serde_json::Value::Bool(expectation.satisfied) {
        return Err("the report artifact lost the satisfaction decision".to_owned());
    }
    crate::summary::invalidate_report(&path)
        .map_err(|error| format!("cannot invalidate the report artifact: {error}"))?;
    if path.exists() {
        return Err("invalidating the report left the previous artifact in place".to_owned());
    }
    Ok(())
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            let result = crate::suites::declared_expectation(&case, &case.id)
                .and_then(|()| run_case(root, &case));
            outcomes.push(crate::suites::finish(&case, result));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        "evaluation/reporting",
        "memory-evaluation",
        outcomes,
    ))
}

/// Report gates, metrics, budgets, latency, and honesty suite.
pub fn render(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
