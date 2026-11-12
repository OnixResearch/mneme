//! Staged extraction, retrieval, reading, and oracle-evidence evaluation.

fn load_case_history(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<
    (
        crate::interpretation::StageCase,
        crate::receipts::SyntheticHistory,
    ),
    String,
> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    let spec: crate::interpretation::StageCase = serde_json::from_value(value.clone())
        .map_err(|error| format!("fixture case {} has invalid stage spec: {error}", case.id))?;
    let path = crate::suites::checked_path(root, &spec.history_file)?;
    let history = crate::receipts::load_history(&path)
        .map_err(|error| format!("fixture case {} history: {error}", case.id))?;
    Ok((spec, history))
}

fn run_case(root: &std::path::Path, case: &crate::cases::Case) -> Result<(), String> {
    let (spec, history) = load_case_history(root, case)?;
    let evaluation = crate::interpretation::evaluate_case(&history, &spec)?;
    match case.expect.as_str() {
        "retrieval-miss-attribution" => retrieval_miss(&evaluation),
        "reader-failure-attribution" => reader_failure(&evaluation),
        "citation-span-failure" => citation_span(&evaluation),
        "citation-byte-failure" => citation_byte(&evaluation),
        "unknown-label-unscored" => unknown_label(&evaluation),
        "extraction-evidence-failure" => extraction_evidence(evaluation),
        other => Err(format!("unknown evaluation/harness expectation {other:?}")),
    }
}

fn retrieval_miss(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "extraction",
        evaluation.extraction.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    require_status(
        "retrieval",
        evaluation.retrieval.stage.status,
        crate::interpretation::StageStatus::Failed,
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
        crate::interpretation::StageStatus::Unscored,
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
    require_status(
        "oracle reading",
        oracle.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    if evaluation.oracle_context.is_empty() {
        return Err("oracle context is empty".to_owned());
    }
    Ok(())
}

fn reader_failure(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "extraction",
        evaluation.extraction.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    require_status(
        "retrieval",
        evaluation.retrieval.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Failed,
    )?;
    if evaluation.reading.answer_correct {
        return Err("wrong reader answer was scored correct".to_owned());
    }
    let oracle = evaluation
        .oracle_reading
        .as_ref()
        .ok_or_else(|| "oracle reading is missing".to_owned())?;
    require_status(
        "oracle reading",
        oracle.stage.status,
        crate::interpretation::StageStatus::Failed,
    )?;
    if !oracle.scored || oracle.answer_correct {
        return Err("oracle reading did not expose the wrong answer".to_owned());
    }
    Ok(())
}

fn citation_span(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "retrieval",
        evaluation.retrieval.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Failed,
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
    require_status(
        "oracle reading",
        oracle.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    Ok(())
}

fn citation_byte(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "retrieval",
        evaluation.retrieval.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Failed,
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
    require_status(
        "oracle reading",
        oracle.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    Ok(())
}

fn unknown_label(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Unscored,
    )?;
    if evaluation.reading.scored {
        return Err("unknown label was scored".to_owned());
    }
    let oracle = evaluation
        .oracle_reading
        .as_ref()
        .ok_or_else(|| "oracle reading is missing".to_owned())?;
    require_status(
        "oracle reading",
        oracle.stage.status,
        crate::interpretation::StageStatus::Unscored,
    )?;
    Ok(())
}

fn extraction_evidence(evaluation: crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "extraction",
        evaluation.extraction.stage.status,
        crate::interpretation::StageStatus::Failed,
    )?;
    if evaluation.extraction.invalid.is_empty() {
        return Err("invalid extraction evidence was not reported".to_owned());
    }
    require_status(
        "retrieval",
        evaluation.retrieval.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    Ok(())
}

fn require_status(
    stage: &str,
    actual: crate::interpretation::StageStatus,
    expected: crate::interpretation::StageStatus,
) -> Result<(), String> {
    if actual != expected {
        return Err(format!("{stage} is {actual:?}, expected {expected:?}"));
    }
    Ok(())
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            outcomes.push(crate::suites::finish(&case, run_case(root, &case)));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        "evaluation/harness",
        "memory-evaluation",
        outcomes,
    ))
}

/// Extraction, retrieval, reading, and oracle-evidence suite.
pub fn harness(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
