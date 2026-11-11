//! Staged extraction, retrieval, reading, and oracle-evidence evaluation.

use std::path::Path;

use crate::HarnessError;
use crate::evaluation::{StageCase, StageStatus, evaluate_case};
use crate::fixture::{Case, ResolvedFixture};
use crate::history::{SyntheticHistory, load_history};
use crate::report::SuiteOutcome;
use crate::suites::{checked_path, finish, load_cases};

fn load_case_history(root: &Path, case: &Case) -> Result<(StageCase, SyntheticHistory), String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    let spec: StageCase = serde_json::from_value(value.clone())
        .map_err(|error| format!("fixture case {} has invalid stage spec: {error}", case.id))?;
    let path = checked_path(root, &spec.history_file)?;
    let history = load_history(&path)
        .map_err(|error| format!("fixture case {} history: {error}", case.id))?;
    Ok((spec, history))
}

fn run_case(root: &Path, case: &Case) -> Result<(), String> {
    let (spec, history) = load_case_history(root, case)?;
    let evaluation = evaluate_case(&history, &spec)?;
    match case.expect.as_str() {
        "retrieval-miss-attribution" => {
            require_status(
                "extraction",
                evaluation.extraction.stage.status,
                StageStatus::Passed,
            )?;
            require_status(
                "retrieval",
                evaluation.retrieval.stage.status,
                StageStatus::Failed,
            )?;
            if !evaluation.retrieval.missed.contains("claim-storage") {
                return Err(format!(
                    "retrieval miss did not name claim-storage: {:?}",
                    evaluation.retrieval.missed
                ));
            }
            require_status(
                "reading",
                evaluation.reading.stage.status,
                StageStatus::Unscored,
            )?;
            if evaluation.reading.scored
                || !evaluation
                    .reading
                    .stage
                    .reason
                    .as_deref()
                    .is_some_and(|reason| reason.contains("retrieval missed"))
            {
                return Err(format!(
                    "reading was not blocked by the retrieval miss: {:?}",
                    evaluation.reading
                ));
            }
            let oracle = evaluation
                .oracle_reading
                .as_ref()
                .ok_or_else(|| "oracle reading is missing".to_owned())?;
            require_status("oracle reading", oracle.stage.status, StageStatus::Passed)?;
            if evaluation.oracle_context.is_empty() {
                return Err("oracle context is empty".to_owned());
            }
            Ok(())
        }
        "reader-failure-attribution" => {
            require_status(
                "extraction",
                evaluation.extraction.stage.status,
                StageStatus::Passed,
            )?;
            require_status(
                "retrieval",
                evaluation.retrieval.stage.status,
                StageStatus::Passed,
            )?;
            require_status(
                "reading",
                evaluation.reading.stage.status,
                StageStatus::Failed,
            )?;
            if evaluation.reading.answer_correct {
                return Err("wrong reader answer was scored correct".to_owned());
            }
            let oracle = evaluation
                .oracle_reading
                .as_ref()
                .ok_or_else(|| "oracle reading is missing".to_owned())?;
            require_status("oracle reading", oracle.stage.status, StageStatus::Failed)?;
            if !oracle.scored || oracle.answer_correct {
                return Err("oracle reading did not expose the wrong answer".to_owned());
            }
            Ok(())
        }
        "citation-span-failure" => {
            require_status(
                "retrieval",
                evaluation.retrieval.stage.status,
                StageStatus::Passed,
            )?;
            require_status(
                "reading",
                evaluation.reading.stage.status,
                StageStatus::Failed,
            )?;
            if !evaluation.reading.answer_correct || evaluation.reading.citations_valid {
                return Err(format!(
                    "unrelated-span citation was not rejected: {:?}",
                    evaluation.reading
                ));
            }
            let oracle = evaluation
                .oracle_reading
                .as_ref()
                .ok_or_else(|| "oracle reading is missing".to_owned())?;
            require_status("oracle reading", oracle.stage.status, StageStatus::Passed)?;
            Ok(())
        }
        "citation-byte-failure" => {
            require_status(
                "retrieval",
                evaluation.retrieval.stage.status,
                StageStatus::Passed,
            )?;
            require_status(
                "reading",
                evaluation.reading.stage.status,
                StageStatus::Failed,
            )?;
            if !evaluation.reading.answer_correct || evaluation.reading.citations_valid {
                return Err(format!(
                    "fabricated citation quote was not rejected: {:?}",
                    evaluation.reading
                ));
            }
            let oracle = evaluation
                .oracle_reading
                .as_ref()
                .ok_or_else(|| "oracle reading is missing".to_owned())?;
            require_status("oracle reading", oracle.stage.status, StageStatus::Passed)?;
            Ok(())
        }
        "unknown-label-unscored" => {
            require_status(
                "reading",
                evaluation.reading.stage.status,
                StageStatus::Unscored,
            )?;
            if evaluation.reading.scored {
                return Err("unknown label was scored".to_owned());
            }
            let oracle = evaluation
                .oracle_reading
                .as_ref()
                .ok_or_else(|| "oracle reading is missing".to_owned())?;
            require_status("oracle reading", oracle.stage.status, StageStatus::Unscored)?;
            Ok(())
        }
        "extraction-evidence-failure" => {
            require_status(
                "extraction",
                evaluation.extraction.stage.status,
                StageStatus::Failed,
            )?;
            if evaluation.extraction.invalid.is_empty() {
                return Err("invalid extraction evidence was not reported".to_owned());
            }
            require_status(
                "retrieval",
                evaluation.retrieval.stage.status,
                StageStatus::Passed,
            )?;
            require_status(
                "reading",
                evaluation.reading.stage.status,
                StageStatus::Passed,
            )?;
            Ok(())
        }
        other => Err(format!("unknown evaluation/harness expectation {other:?}")),
    }
}

fn require_status(stage: &str, actual: StageStatus, expected: StageStatus) -> Result<(), String> {
    if actual != expected {
        return Err(format!("{stage} is {actual:?}, expected {expected:?}"));
    }
    Ok(())
}

fn load_and_run(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        for case in load_cases(&fixture.path, &fixture.entry.suite)? {
            outcomes.push(finish(&case, run_case(root, &case)));
        }
    }
    Ok(SuiteOutcome::from_cases(
        "evaluation/harness",
        "memory-evaluation",
        outcomes,
    ))
}

/// Extraction, retrieval, reading, and oracle-evidence suite.
pub fn harness(root: &Path, fixtures: &[ResolvedFixture]) -> Result<SuiteOutcome, HarnessError> {
    load_and_run(root, fixtures)
}
