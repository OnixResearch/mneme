//! Controlled baseline, ablation, and external-adapter evaluation.

use serde::Deserialize;

#[derive(Deserialize)]
struct ComparisonFixture {
    runs: Vec<crate::baselines::BaselineRun>,
    expected: Vec<crate::baselines::BaselineFamily>,
}

fn comparison(case: &crate::fixture::Case) -> Result<crate::baselines::BaselineComparison, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    let fixture: ComparisonFixture = serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has invalid baseline spec: {error}",
            case.id
        )
    })?;
    crate::baselines::compare_baselines(&fixture.runs, &fixture.expected)
}

fn adapter(
    case: &crate::fixture::Case,
) -> Result<crate::baselines::ExternalBenchmarkAdapter, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has invalid external adapter: {error}",
            case.id
        )
    })
}

#[allow(unknown_lints, function_length)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn run_case(case: &crate::fixture::Case) -> Result<(), String> {
    match case.expect.as_str() {
        "identical-condition-comparison" => {
            let comparison = comparison(case)?;
            if comparison.groups.len() != 1 {
                return Err(format!(
                    "identical conditions split into {} groups",
                    comparison.groups.len()
                ));
            }
            let group = &comparison.groups[0];
            if group.available.len() != 4 || !group.missing.is_empty() {
                return Err(format!(
                    "unexpected baseline availability: available {:?}, missing {:?}",
                    group.available.keys().collect::<Vec<_>>(),
                    group.missing
                ));
            }
            if group
                .available
                .get("structured-plus-search")
                .is_none_or(|score| score.score != 1.0)
                || group
                    .available
                    .get("no-memory")
                    .is_none_or(|score| score.score != 0.25)
            {
                return Err("baseline scores were not preserved".to_owned());
            }
            Ok(())
        }
        "missing-baseline-declared" => {
            let comparison = comparison(case)?;
            if comparison.groups.len() != 1 {
                return Err("missing-baseline case split conditions".to_owned());
            }
            let group = &comparison.groups[0];
            if group.available.len() != 2
                || !group
                    .missing
                    .contains_key(&crate::baselines::BaselineFamily::Vector)
                || !group
                    .missing
                    .contains_key(&crate::baselines::BaselineFamily::StructuredPlusSearch)
            {
                return Err(format!(
                    "missing baselines were not declared: available {:?}, missing {:?}",
                    group.available.keys().collect::<Vec<_>>(),
                    group.missing
                ));
            }
            if !group.missing[&crate::baselines::BaselineFamily::Vector]
                .contains("dataset not downloaded")
            {
                return Err("unavailable baseline reason was lost".to_owned());
            }
            if group.missing[&crate::baselines::BaselineFamily::StructuredPlusSearch]
                != "baseline not configured"
            {
                return Err("unconfigured baseline was not named".to_owned());
            }
            Ok(())
        }
        "reader-or-context-change-separates-groups" => {
            let comparison = comparison(case)?;
            if comparison.groups.len() != 3 {
                return Err(format!(
                    "reader/context changes produced {} groups instead of 3",
                    comparison.groups.len()
                ));
            }
            if comparison
                .groups
                .iter()
                .any(|group| group.available.len() != 1)
            {
                return Err("different reader conditions were compared together".to_owned());
            }
            Ok(())
        }
        "ablation-keeps-reader-condition" => {
            let comparison = comparison(case)?;
            if comparison.groups.len() != 1 {
                return Err("ablation changed the reader condition".to_owned());
            }
            let group = &comparison.groups[0];
            if group.available.len() != 4 || !group.missing.is_empty() {
                return Err("ablation scores were not recorded".to_owned());
            }
            for suffix in ["remove-extraction", "remove-rules", "remove-vector"] {
                let label = format!("structured-plus-search/{suffix}");
                if !group.available.contains_key(&label) {
                    return Err(format!("ablation {suffix} was not recorded"));
                }
            }
            Ok(())
        }
        "non-held-out-split-rejected" => match comparison(case) {
            Ok(_) => Err("non-held-out baseline was accepted".to_owned()),
            Err(error) if error.contains("held-out") => Ok(()),
            Err(error) => Err(error),
        },
        "external-adapter-unavailable-not-pass" => {
            let adapter = adapter(case)?;
            adapter.validate()?;
            if adapter.non_pass_status() != Some(crate::report::Status::Skipped) {
                return Err("unavailable external adapter was not skipped".to_owned());
            }
            Ok(())
        }
        "external-adapter-unlicensed-is-unimplemented" => {
            let adapter = adapter(case)?;
            adapter.validate()?;
            if adapter.non_pass_status() != Some(crate::report::Status::Unimplemented) {
                return Err("unlicensed external adapter was not unimplemented".to_owned());
            }
            Ok(())
        }
        "external-adapter-requires-pins-and-data-use" => match adapter(case) {
            Ok(adapter) => match adapter.validate() {
                Ok(()) => {
                    Err("external adapter without data-use constraints was accepted".to_owned())
                }
                Err(error) if error.contains("data-use constraints") => Ok(()),
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        },
        "external-adapter-available-is-not-a-result" => {
            let adapter = adapter(case)?;
            adapter.validate()?;
            if adapter.non_pass_status().is_some() {
                return Err("available external adapter was reported as a result".to_owned());
            }
            Ok(())
        }
        other => Err(format!(
            "unknown evaluation/baselines expectation {other:?}"
        )),
    }
}

#[allow(unknown_lints, unbounded_collection_growth)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    _root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in crate::suites::load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(crate::suites::finish(&case, run_case(&case)));
        }
    }
    Ok(crate::report::SuiteOutcome::from_cases(
        "evaluation/baselines",
        "memory-evaluation",
        outcomes,
    ))
}

/// Controlled baselines, ablations, and optional external adapters.
pub fn baselines(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
