//! Controlled baselines, ablations, and optional external adapters.
//!
//! The `comparator-self-test-*` cases author their run metrics in the fixture:
//! they exercise the comparator's grouping, missing-baseline reporting and
//! refusals, not a system under test. The `executed-baseline-*` case measures
//! instead: it commits a synthetic history into a scratch workspace, runs
//! production recall in every declared mode with the deterministic reader, and
//! builds one `BaselineRun` per mode from measured counts, context bytes and
//! wall time. Its run manifests carry the workspace revision, eligibility
//! generation, history digest and reader identity, the comparator checks them,
//! and the resulting comparison is attached to the report.

use serde::Deserialize;

/// One comparison case: the runs, the expected families and the expectation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ComparisonSpec {
    runs: Vec<crate::comparisons::BaselineRun>,
    expected: Vec<crate::comparisons::BaselineFamily>,
    expectation: ComparisonExpectation,
}

/// What one comparison must produce.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ComparisonExpectation {
    /// Number of distinct condition groups.
    groups: usize,
    /// Available runs each group must hold, when declared.
    available_per_group: Option<usize>,
    #[serde(default = "Vec::new")]
    labels: Vec<String>,
    #[serde(default = "Vec::new")]
    missing: Vec<String>,
    #[serde(default = "std::collections::BTreeMap::new")]
    scores: std::collections::BTreeMap<String, f64>,
    /// Missing families whose reason must equal the declared text.
    #[serde(default = "std::collections::BTreeMap::new")]
    missing_reasons_exact: std::collections::BTreeMap<String, String>,
    /// Missing families whose reason must contain the declared fragment.
    #[serde(default = "std::collections::BTreeMap::new")]
    missing_reasons: std::collections::BTreeMap<String, String>,
    /// Fragment the comparator's refusal must contain, for rejected inputs.
    rejected_contains: Option<String>,
}

/// One external-adapter case.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdapterSpec {
    adapter: crate::comparisons::ExternalBenchmarkAdapter,
    expectation: AdapterExpectation,
}

/// What one external adapter declaration must observe.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct AdapterExpectation {
    /// Non-pass status name, or `available` when presence alone is not a result.
    status: Option<String>,
    /// Fragment the validation refusal must contain, for invalid declarations.
    invalid_contains: Option<String>,
}

fn decode<T: serde::de::DeserializeOwned>(case: &crate::cases::Case) -> Result<T, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid baseline spec: {error}",
            case.id
        )
    })
}

/// `sha256:` of the manifest bytes this run is bound to.
///
/// This is the same digest the report records for the manifest it loaded, so a
/// run whose recorded digest is a placeholder can never be accepted.
fn manifest_digest(root: &std::path::Path) -> Result<String, String> {
    let path = root.join("manifest.json");
    let bytes =
        std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(&bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    ))
}

fn run_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    match case.id.as_str() {
        "comparator-self-test-identical-condition"
        | "comparator-self-test-missing-baseline"
        | "comparator-self-test-reader-or-context-groups"
        | "comparator-self-test-ablation-condition"
        | "comparator-self-test-non-held-out-rejected" => comparison_case(root, case),
        "comparator-self-test-external-unavailable"
        | "comparator-self-test-external-unlicensed"
        | "comparator-self-test-external-requires-pins"
        | "comparator-self-test-external-available-is-not-a-result" => adapter_case(case),
        other => Err(format!(
            "unknown evaluation/baselines comparator self-test {other:?}"
        )),
    }
}

/// Run one executed baseline case: measured runs, a real comparison, and the
/// token to serialize it into the report.
fn executed_comparison(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> (
    Result<(), String>,
    Option<crate::comparisons::BaselineComparison>,
    Option<u64>,
    Vec<crate::summary::ExecutedObservation>,
) {
    let (measured, elapsed) =
        crate::suites::evaluation::measure(|| measured_comparison(root, case));
    match measured {
        Ok((comparison, executed)) => (Ok(()), Some(comparison), Some(elapsed), executed),
        Err(error) => (Err(error), None, Some(elapsed), Vec::new()),
    }
}

/// The comparison one executed baseline case measures.
fn measured_comparison(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<
    (
        crate::comparisons::BaselineComparison,
        Vec<crate::summary::ExecutedObservation>,
    ),
    String,
> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    let spec: crate::execution::BaselineSpec =
        serde_json::from_value(value.clone()).map_err(|error| {
            format!(
                "fixture case {} has an invalid executed baseline spec: {error}",
                case.id
            )
        })?;
    let run = crate::execution::run(root, &spec.run_spec())?;
    let baselines = run.baseline_runs()?;
    let digest = manifest_digest(root)?;
    for baseline in &baselines {
        baseline.validate_against_fixture(&digest)?;
    }
    let comparison = crate::comparisons::compare_baselines(&baselines, &spec.expected)?;
    crate::execution::check_baselines(&run, &baselines, &comparison, &spec.expectation)?;
    let executed = crate::execution::observations(&case.id, &run);
    Ok((comparison, executed))
}

fn comparison_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let spec: ComparisonSpec = decode(case)?;
    let digest = manifest_digest(root)?;
    for run in &spec.runs {
        run.validate_against_fixture(&digest)?;
    }
    check_comparison(
        &spec,
        crate::comparisons::compare_baselines(&spec.runs, &spec.expected),
    )
}

fn check_comparison(
    spec: &ComparisonSpec,
    comparison: Result<crate::comparisons::BaselineComparison, String>,
) -> Result<(), String> {
    let expectation = &spec.expectation;
    let comparison = match (expectation.rejected_contains.as_ref(), comparison) {
        (Some(fragment), Err(error)) if error.contains(fragment.as_str()) => return Ok(()),
        (Some(fragment), Err(error)) => {
            return Err(format!(
                "the comparator refused with {error:?} instead of naming {fragment:?}"
            ));
        }
        (Some(_), Ok(_)) => {
            return Err("the comparator accepted a comparison it may not make".to_owned());
        }
        (None, Err(error)) => return Err(error),
        (None, Ok(comparison)) => comparison,
    };
    if comparison.groups.len() != expectation.groups {
        return Err(format!(
            "the comparison holds {} groups instead of {}",
            comparison.groups.len(),
            expectation.groups
        ));
    }
    if let Some(per_group) = expectation.available_per_group {
        for (index, group) in comparison.groups.iter().enumerate() {
            if group.available.len() != per_group {
                return Err(format!(
                    "group {index} holds {} available runs instead of {per_group}",
                    group.available.len()
                ));
            }
        }
    }
    check_labels(&comparison, &expectation.labels)?;
    check_missing(&comparison, &expectation.missing)?;
    check_scores(&comparison, &expectation.scores)?;
    check_exact_missing_reasons(&comparison, &expectation.missing_reasons_exact)?;
    check_missing_reasons(&comparison, &expectation.missing_reasons)
}

fn check_labels(
    comparison: &crate::comparisons::BaselineComparison,
    expected: &[String],
) -> Result<(), String> {
    let observed: std::collections::BTreeSet<&str> = comparison
        .groups
        .iter()
        .flat_map(|group| group.available.keys().map(String::as_str))
        .collect();
    let declared: std::collections::BTreeSet<&str> = expected.iter().map(String::as_str).collect();
    if observed != declared {
        return Err(format!(
            "the comparison recorded labels {observed:?} instead of {declared:?}"
        ));
    }
    Ok(())
}

fn check_missing(
    comparison: &crate::comparisons::BaselineComparison,
    expected: &[String],
) -> Result<(), String> {
    let observed: std::collections::BTreeSet<&str> = comparison
        .groups
        .iter()
        .flat_map(|group| group.missing.keys().map(|family| family.name()))
        .collect();
    let declared: std::collections::BTreeSet<&str> = expected.iter().map(String::as_str).collect();
    if observed != declared {
        return Err(format!(
            "the comparison declares missing families {observed:?} instead of {declared:?}"
        ));
    }
    Ok(())
}

fn check_scores(
    comparison: &crate::comparisons::BaselineComparison,
    expected: &std::collections::BTreeMap<String, f64>,
) -> Result<(), String> {
    for (label, score) in expected {
        let recorded = comparison
            .groups
            .iter()
            .find_map(|group| group.available.get(label))
            .ok_or_else(|| format!("the comparison holds no run labelled {label}"))?;
        if recorded.score != *score {
            return Err(format!(
                "run {label} scored {} instead of {score}",
                recorded.score
            ));
        }
    }
    Ok(())
}

fn check_missing_reasons(
    comparison: &crate::comparisons::BaselineComparison,
    expected: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    for (family, fragment) in expected {
        let reasons = missing_reasons(comparison, family);
        if !reasons
            .iter()
            .any(|reason| reason.contains(fragment.as_str()))
        {
            return Err(format!(
                "the missing family {family} does not report {fragment:?}: {reasons:?}"
            ));
        }
    }
    Ok(())
}

fn check_exact_missing_reasons(
    comparison: &crate::comparisons::BaselineComparison,
    expected: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    for (family, declared) in expected {
        let reasons = missing_reasons(comparison, family);
        if !reasons.iter().any(|reason| reason == declared) {
            return Err(format!(
                "the missing family {family} reports {reasons:?} instead of {declared:?}"
            ));
        }
    }
    Ok(())
}

/// Every reason the comparison gives for one missing family.
fn missing_reasons(
    comparison: &crate::comparisons::BaselineComparison,
    family: &str,
) -> Vec<String> {
    comparison
        .groups
        .iter()
        .filter_map(|group| {
            group
                .missing
                .iter()
                .find_map(|(missing, reason)| (missing.name() == family).then(|| reason.clone()))
        })
        .collect()
}

fn adapter_case(case: &crate::cases::Case) -> Result<(), String> {
    let spec: AdapterSpec = decode(case)?;
    let expectation = &spec.expectation;
    if let Some(fragment) = expectation.invalid_contains.as_ref() {
        return match spec.adapter.validate() {
            Ok(()) => Err(format!(
                "an invalid external adapter was accepted instead of reporting {fragment:?}"
            )),
            Err(error) if error.contains(fragment.as_str()) => Ok(()),
            Err(error) => Err(format!(
                "the external adapter failed with {error:?} instead of naming {fragment:?}"
            )),
        };
    }
    spec.adapter.validate()?;
    let observed = spec
        .adapter
        .non_pass_status()
        .map_or("available", crate::summary::Status::as_str);
    match expectation.status.as_deref() {
        Some(declared) if declared == observed => Ok(()),
        Some(declared) => Err(format!(
            "the external adapter is {observed} instead of {declared}"
        )),
        None => Err(format!(
            "fixture case {} declares no external adapter status",
            case.id
        )),
    }
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    let mut comparisons = Vec::new();
    let mut samples = Vec::new();
    let mut executed = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        comparisons.reserve(cases.len());
        samples.reserve(cases.len());
        executed.reserve(cases.len());
        for case in cases {
            let (result, comparison, elapsed, rows) = case_outcome(root, &case);
            executed.extend(rows);
            if let Some(comparison) = comparison {
                comparisons.push(comparison);
            }
            if let Some(elapsed) = elapsed {
                samples.push(elapsed);
            }
            outcomes.push(crate::suites::finish(&case, result));
        }
    }
    let mut suite = crate::summary::SuiteOutcome::from_cases(
        "evaluation/baselines",
        "memory-evaluation",
        outcomes,
    );
    suite.detail = Some(
        "executed-baseline cases measure production recall and attach the comparison; \
         comparator-self-test cases exercise the comparator over authored run metrics and \
         adapter pins, and no external benchmark executes here"
            .to_owned(),
    );
    let latency = if samples.is_empty() {
        Vec::new()
    } else {
        vec![crate::summary::Latency::from_samples(
            "evaluation-baselines-executed-mode",
            &samples,
        )]
    };
    Ok(suite
        .with_measurements(Vec::new(), latency)
        .with_comparisons(comparisons)
        .with_executed(executed))
}

/// Run one case, keeping a measured comparison and its timing when it has one.
fn case_outcome(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> (
    Result<(), String>,
    Option<crate::comparisons::BaselineComparison>,
    Option<u64>,
    Vec<crate::summary::ExecutedObservation>,
) {
    if let Err(mismatch) = crate::suites::declared_expectation(case, &case.id) {
        return (Err(mismatch), None, None, Vec::new());
    }
    if case.id == "executed-baseline-measured-comparison" {
        return executed_comparison(root, case);
    }
    (run_case(root, case), None, None, Vec::new())
}

/// Controlled baselines, ablations, and optional external adapters.
pub fn baselines(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
