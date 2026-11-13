//! Staged extraction, retrieval, and reading evaluation.
//!
//! Two kinds of case run here. The `scorer-self-test-*` cases score stage
//! outputs that the fixture authors, so they test the scorer's attribution and
//! the context cap rather than a system under test. The `executed-history-*`
//! cases run the real thing: they commit a synthetic history into a scratch
//! workspace through the production store and memory APIs, ask production
//! recall every history question, score the deterministic reader's answers
//! ([`crate::reader`]), replay the reader against the authored evidence for an
//! oracle run, and compare the measured counts with authored expectations.
//!
//! What every case here also measures is retrieval context against a declared
//! byte cap and the wall time of each pass, so the report carries real budget
//! and latency observations.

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

/// Score one case and price the retrieval context it declares.
fn evaluate(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> Result<
    (
        crate::interpretation::CaseEvaluation,
        Option<crate::summary::BudgetUsage>,
    ),
    String,
> {
    let (spec, history) = load_case_history(root, case)?;
    let evaluation = crate::interpretation::evaluate_case(&history, &spec)?;
    let budget = spec
        .context_budget_bytes
        .map(|limit| crate::summary::BudgetUsage {
            name: "retrieval-context-bytes".to_owned(),
            used: evaluation.retrieval.context_bytes,
            limit,
            unit: "bytes".to_owned(),
        });
    Ok((evaluation, budget))
}

fn run_case(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> (
    Result<(), String>,
    Option<crate::summary::BudgetUsage>,
    Vec<crate::summary::ExecutedObservation>,
) {
    if is_executed_case(&case.id) {
        let (result, executed) = executed_case(root, case);
        return (result, None, executed);
    }
    match evaluate(root, case) {
        Ok((evaluation, budget)) => (score(case, &evaluation), budget, Vec::new()),
        Err(error) => (Err(error), None, Vec::new()),
    }
}

/// Whether a case runs production recall or only scores authored stages.
fn is_executed_case(id: &str) -> bool {
    matches!(
        id,
        "executed-history-measured-accuracy" | "executed-history-scope-confinement"
    )
}

/// Run one executed case: real recall, the deterministic reader, and an oracle
/// replay over the committed history the case declares.
fn executed_case(
    root: &std::path::Path,
    case: &crate::cases::Case,
) -> (Result<(), String>, Vec<crate::summary::ExecutedObservation>) {
    let spec = match decode_executed(case) {
        Ok(spec) => spec,
        Err(error) => return (Err(error), Vec::new()),
    };
    let run = match crate::execution::run(root, &spec.run_spec()) {
        Ok(run) => run,
        Err(error) => return (Err(error), Vec::new()),
    };
    let executed = crate::execution::observations(&case.id, &run);
    (
        crate::execution::check_harness(&run, &spec.expectation),
        executed,
    )
}

/// Decode one executed harness case's run declaration and expectation.
fn decode_executed(case: &crate::cases::Case) -> Result<crate::execution::HarnessSpec, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid executed run spec: {error}",
            case.id
        )
    })
}

fn score(
    case: &crate::cases::Case,
    evaluation: &crate::interpretation::CaseEvaluation,
) -> Result<(), String> {
    match case.id.as_str() {
        "scorer-self-test-retrieval-miss-attribution" => retrieval_miss(evaluation),
        "scorer-self-test-reader-failure-attribution" => reader_failure(evaluation),
        "scorer-self-test-citation-span-failure" => citation_span(evaluation),
        "scorer-self-test-citation-byte-failure" => citation_byte(evaluation),
        "scorer-self-test-unknown-label-unscored" => unknown_label(evaluation),
        "scorer-self-test-extraction-evidence-failure" => extraction_evidence(evaluation),
        "scorer-self-test-long-distractor-within-context-budget" => long_distractor(evaluation),
        "scorer-self-test-over-budget-context" => over_budget_context(evaluation),
        other => Err(format!(
            "unknown evaluation/harness scorer self-test {other:?}"
        )),
    }
}

fn retrieval_miss(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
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
    citation_rejected(evaluation, "unrelated-span citation")
}

fn citation_byte(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    citation_rejected(evaluation, "fabricated citation quote")
}

fn citation_rejected(
    evaluation: &crate::interpretation::CaseEvaluation,
    subject: &str,
) -> Result<(), String> {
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
            "{subject} was not rejected: {:?}",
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
    )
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
    )
}

fn extraction_evidence(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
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
    )
}

/// A distractor inside the context must fit the declared byte cap and must not
/// disturb the supported claim: a larger context is not a free gain.
fn long_distractor(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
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
    if evaluation.retrieval.missed.contains("claim-storage") {
        return Err("the supported claim was not covered".to_owned());
    }
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    if !evaluation.reading.citations_valid {
        return Err("the supported citation was rejected".to_owned());
    }
    Ok(())
}

/// A retrieval context above its declared cap is a retrieval failure, not a
/// reader failure.
///
/// The case passes only while the cap is enforced: if the budget check were
/// dropped the retrieval would pass and this case would fail.
fn over_budget_context(evaluation: &crate::interpretation::CaseEvaluation) -> Result<(), String> {
    require_status(
        "retrieval",
        evaluation.retrieval.stage.status,
        crate::interpretation::StageStatus::Failed,
    )?;
    let reason = evaluation
        .retrieval
        .stage
        .reason
        .as_deref()
        .ok_or_else(|| "the over-budget retrieval reported no reason".to_owned())?;
    if !reason.contains("above the declared cap") {
        return Err(format!(
            "retrieval failed for another reason than the context cap: {reason:?}"
        ));
    }
    require_status(
        "reading",
        evaluation.reading.stage.status,
        crate::interpretation::StageStatus::Passed,
    )?;
    if !evaluation.reading.citations_valid {
        return Err("the supported citation was rejected".to_owned());
    }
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

/// Run one case and report how long it took, in milliseconds.
///
/// This is the suites' single measurement boundary: the clock is read here and
/// nowhere else, so every latency sample and baseline timing is measured the
/// same way.
#[allow(unknown_lints, ambient_clock)] // the suite's single latency measurement boundary
pub(crate) fn measure<T>(run: impl FnOnce() -> T) -> (T, u64) {
    let started = std::time::Instant::now();
    let value = run();
    // A measurement past the counter is reported at the counter maximum: every
    // threshold the summary compares it against is far below that.
    let millis = started.elapsed().as_millis();
    #[allow(unknown_lints, unchecked_narrowing)] // guarded by the explicit `u64::MAX` comparison
    let elapsed = if millis >= u128::from(u64::MAX) {
        u64::MAX
    } else {
        millis as u64
    };
    (value, elapsed)
}

fn load_and_run(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    let mut budgets = Vec::new();
    let mut samples = Vec::new();
    let mut executed = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        samples.reserve(cases.len());
        budgets.reserve(cases.len());
        executed.reserve(cases.len());
        for case in cases {
            let (measured, elapsed) = measure(|| {
                let declared = crate::suites::declared_expectation(&case, &case.id);
                match declared {
                    Ok(()) => run_case(root, &case),
                    Err(mismatch) => (Err(mismatch), None, Vec::new()),
                }
            });
            let (result, budget, rows) = measured;
            samples.push(elapsed);
            executed.extend(rows);
            if let Some(budget) = budget {
                budgets.push(budget);
            }
            outcomes.push(crate::suites::finish(&case, result));
        }
    }
    let mut suite = crate::summary::SuiteOutcome::from_cases(
        "evaluation/harness",
        "memory-evaluation",
        outcomes,
    );
    suite.detail = Some(
        "executed-history cases run production recall with the deterministic reader and an oracle \
         replay; scorer-self-test cases score authored stage outputs and test the scorer"
            .to_owned(),
    );
    let latency = if samples.is_empty() {
        Vec::new()
    } else {
        vec![crate::summary::Latency::from_samples(
            "evaluation-harness-case",
            &samples,
        )]
    };
    Ok(suite
        .with_measurements(budgets, latency)
        .with_executed(executed))
}

/// Extraction, retrieval, reading, and oracle-evidence scorer self-test.
pub fn harness(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
