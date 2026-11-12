//! Task-checkpoint and simulated-action interruption evaluation.
#![allow(path_segment_repetition)] // Octet structural exception: domain-qualified names and macro-only imports are intentional

fn run_case(case: &crate::fixture::Case) -> Result<(), String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    let spec: crate::task::TaskCase = serde_json::from_value(value.clone())
        .map_err(|error| format!("fixture case {} has invalid task spec: {error}", case.id))?;
    let evaluation = crate::task::evaluate_task(&spec);
    if evaluation.resume_executed_action {
        return Err(format!("resume changed action invocations for {}", case.id));
    }
    match case.expect.as_str() {
        "plan-only-not-success" => plan_only(&spec, &evaluation),
        "unobserved-attempt-not-success" => unobserved_attempt(&spec, &evaluation),
        "postcondition-check-establishes-success" => postcondition_establishes(spec, &evaluation),
        "observed-attempt-without-postcondition-not-success" => {
            observed_without_postcondition(&evaluation)
        }
        "failed-postcondition-overrides-observation" => failed_postcondition(evaluation),
        other => Err(format!(
            "unknown evaluation/continuation expectation {other:?}"
        )),
    }
}

fn plan_only(
    spec: &crate::task::TaskCase,
    evaluation: &crate::task::TaskEvaluation,
) -> Result<(), String> {
    if evaluation.task_success
        || evaluation.resume.plan.is_empty()
        || evaluation.resume.uncertainty
        || evaluation.resume.action_invocations != spec.environment.action_invocations
    {
        return Err(format!(
            "plan-only checkpoint was treated as success: {evaluation:?}"
        ));
    }
    if !evaluation
        .reason
        .as_deref()
        .is_some_and(|reason| reason.contains("not been checked"))
    {
        return Err("plan-only case did not report the missing postcondition".to_owned());
    }
    Ok(())
}

fn unobserved_attempt(
    spec: &crate::task::TaskCase,
    evaluation: &crate::task::TaskEvaluation,
) -> Result<(), String> {
    if evaluation.task_success
        || !evaluation.resume.uncertainty
        || evaluation.resume.unresolved_attempts != 1
        || evaluation.postcondition_checked
    {
        return Err(format!("unobserved attempt became success: {evaluation:?}"));
    }
    if evaluation.resume.action_invocations != spec.environment.action_invocations {
        return Err("resume reran the simulated action".to_owned());
    }
    Ok(())
}

fn postcondition_establishes(
    spec: crate::task::TaskCase,
    evaluation: &crate::task::TaskEvaluation,
) -> Result<(), String> {
    if !evaluation.task_success
        || !evaluation.resume.uncertainty
        || !evaluation.postcondition_checked
        || !evaluation.postcondition_satisfied
    {
        return Err(format!(
            "independent postcondition did not establish success: {evaluation:?}"
        ));
    }
    if evaluation.resume.action_invocations != spec.environment.action_invocations {
        return Err("resume reran the simulated action".to_owned());
    }
    Ok(())
}

fn observed_without_postcondition(evaluation: &crate::task::TaskEvaluation) -> Result<(), String> {
    if evaluation.task_success
        || evaluation.postcondition_checked
        || evaluation
            .resume
            .attempts
            .iter()
            .any(|attempt| attempt.observation.is_none() || !attempt.verified)
    {
        return Err(format!(
            "reader observation replaced the postcondition: {evaluation:?}"
        ));
    }
    Ok(())
}

fn failed_postcondition(evaluation: crate::task::TaskEvaluation) -> Result<(), String> {
    if evaluation.task_success
        || !evaluation.postcondition_checked
        || evaluation.postcondition_satisfied
    {
        return Err(format!(
            "failed postcondition was overridden by an observation: {evaluation:?}"
        ));
    }
    if !evaluation
        .reason
        .as_deref()
        .is_some_and(|reason| reason.contains("postcondition failed"))
    {
        return Err("failed postcondition was not named".to_owned());
    }
    Ok(())
}

#[allow(unknown_lints)] // Octet structural exception: cohesive state-machine code; split tracked separately
fn load_and_run(
    _root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            outcomes.push(crate::suites::finish(&case, run_case(&case)));
        }
    }
    Ok(crate::report::SuiteOutcome::from_cases(
        "evaluation/continuation",
        "memory-evaluation",
        outcomes,
    ))
}

/// Read-only resume, interruption, and independent-postcondition suite.
pub fn continuation(
    root: &std::path::Path,
    fixtures: &[crate::fixture::ResolvedFixture],
) -> Result<crate::report::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
