//! Task-checkpoint resume evaluation over the production API.
//!
//! Each case seeds a real workspace with the fixture's checkpoint and episodes,
//! drives the production resume command (`mneme_api` resume), and compares the
//! workspace revision, erasure generation and recorded action count before and
//! after. Resume is read-only context retrieval: an action the checkpoint
//! planned must not execute again, so any change to those three facts fails the
//! case.

use serde::Deserialize;

/// The fixture's expected task-execute outcome.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OutcomeExpectation {
    task_success: bool,
    uncertainty: bool,
    unresolved_attempts: usize,
    postcondition_checked: bool,
    postcondition_satisfied: bool,
    reason_contains: Option<String>,
}

/// The fixture's expected production resume payload.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResumeExpectation {
    state: String,
    plan: Vec<String>,
    planned: usize,
    attempts: usize,
    verified_outcomes: usize,
    #[serde(default)]
    expect_precondition_changed: bool,
}

/// One authored continuation case.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CaseSpec {
    scope_class: String,
    scope_local: String,
    task: crate::suites::work::TaskCase,
    outcome: OutcomeExpectation,
    resume: ResumeExpectation,
}

/// The committed facts resume must leave untouched.
struct WorkspaceState {
    revision: mneme_core::WorkspaceRevisionId,
    generation: u64,
    action_count: usize,
}

/// The episodes a checkpoint records.
struct Episodes {
    records: Vec<mneme_store::RecordDraft>,
    references: Vec<mneme_core::Reference>,
    verified: Vec<mneme_core::Reference>,
}

fn decode(case: &crate::cases::Case) -> Result<CaseSpec, String> {
    let value = case
        .value
        .as_ref()
        .ok_or_else(|| format!("fixture case {} is missing value", case.id))?;
    serde_json::from_value(value.clone()).map_err(|error| {
        format!(
            "fixture case {} has an invalid continuation spec: {error}",
            case.id
        )
    })
}

fn scope_with(class: &str, local: &str) -> Result<mneme_core::ScopeId, String> {
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("fixture scope class {class:?} is unknown"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|error| format!("fixture scope {local:?} is invalid: {error}"))
}

fn rid(byte: u8) -> mneme_core::RecordId {
    mneme_core::RecordId::from_bytes([byte; 16])
}

fn rev(byte: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([byte; 16])
}

fn open(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let spec = decode(case)?;
    let scope = scope_with(&spec.scope_class, &spec.scope_local)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join("workspace");
    let checkpoint = seed_workspace(&root, &scope, &spec.task)?;
    let before = workspace_state(&root, &scope)?;
    let payload = run_resume(temp.path(), &root, &scope, checkpoint)?;
    let after = workspace_state(&root, &scope)?;
    if before.revision != after.revision {
        return Err("resume changed the workspace revision".to_owned());
    }
    if before.generation != after.generation {
        return Err("resume changed the erasure generation".to_owned());
    }
    if before.action_count != after.action_count {
        return Err(format!(
            "resume changed the recorded action count from {} to {}",
            before.action_count, after.action_count
        ));
    }
    check_task(&spec)?;
    check_resume_payload(&payload, &spec.resume, checkpoint)
}

/// Seed a workspace from the fixture's checkpoint and return its identity.
fn seed_workspace(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    task: &crate::suites::work::TaskCase,
) -> Result<mneme_core::RecordId, String> {
    let mut workspace = mneme_store::Workspace::create(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let seeded = checkpoint_episodes(scope, task)?;
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "ui-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "continuation-episodes".to_owned(),
            records: seeded.records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(|error| format!("cannot seed the checkpoint episodes: {error}"))?;
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let checkpoint = rid(0x70);
    let draft = mneme_memory::build_checkpoint(
        checkpoint,
        rev(0x71),
        scope,
        mneme_memory::CheckpointOptions {
            goal: &task.goal,
            state: &task.checkpoint.state,
            episodes: &seeded.references,
            verified_outcomes: &seeded.verified,
            revision: base,
            note: Some("read-only resume fixture"),
        },
    );
    mneme_memory::Engine::new(&mut workspace, mneme_memory::Access::Operator)
        .commit(mneme_memory::Batch {
            actor: "ui-eval".to_owned(),
            scope: scope.clone(),
            idempotency_key: "continuation-checkpoint".to_owned(),
            records: vec![draft],
            source_blobs: Vec::new(),
            publications: Vec::new(),
        })
        .map_err(|error| format!("cannot seed the checkpoint: {error}"))?;
    Ok(checkpoint)
}

/// Plan, attempt, observation and verified-outcome episodes for one task.
fn checkpoint_episodes(
    scope: &mneme_core::ScopeId,
    task: &crate::suites::work::TaskCase,
) -> Result<Episodes, String> {
    if task.environment.action_invocations != task.checkpoint.attempts.len() {
        return Err(format!(
            "the fixture records {} attempts but declares {} action invocations",
            task.checkpoint.attempts.len(),
            task.environment.action_invocations
        ));
    }
    let mut episodes = Episodes {
        records: Vec::new(),
        references: Vec::new(),
        verified: Vec::new(),
    };
    let mut index = 0_usize;
    for plan in &task.checkpoint.plan {
        push_episode(&mut episodes, scope, index, "intent", plan)?;
        index += 1;
    }
    for attempt in &task.checkpoint.attempts {
        push_episode(&mut episodes, scope, index, "attempt", &attempt.action)?;
        index += 1;
        let Some(observation) = attempt.observation.as_deref() else {
            continue;
        };
        push_episode(&mut episodes, scope, index, "observation", observation)?;
        index += 1;
        if attempt.verified {
            push_episode(&mut episodes, scope, index, "outcome", observation)?;
            let last = episodes
                .references
                .last()
                .ok_or_else(|| "the verified outcome episode is missing".to_owned())?;
            episodes.verified.push(last.clone());
            index += 1;
        }
    }
    Ok(episodes)
}

fn push_episode(
    episodes: &mut Episodes,
    scope: &mneme_core::ScopeId,
    index: usize,
    kind: &str,
    summary: &str,
) -> Result<(), String> {
    let byte = u8::try_from(0x20 + index)
        .map_err(|_| "the fixture declares more episodes than the suite supports".to_owned())?;
    let record = rid(byte);
    let occurred = mneme_core::Timestamp::from_nanos(20 + index as i64);
    episodes.records.push(mneme_memory::build_episode(
        record,
        rev(byte),
        scope,
        mneme_memory::EpisodeOptions {
            actor: "ui-eval",
            episode_type: kind,
            occurred: mneme_core::ValidTime::since(occurred),
            summary,
            source: None,
            related: &[],
        },
    ));
    episodes.references.push(mneme_core::Reference::local(
        record,
        mneme_core::RecordKind::Episode,
    ));
    Ok(())
}

fn workspace_state(
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
) -> Result<WorkspaceState, String> {
    let workspace = open(root)?;
    let revision = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let generation = workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?;
    let snapshot = workspace.snapshot().map_err(|error| error.to_string())?;
    let action_count = snapshot
        .records
        .iter()
        .filter(|record| {
            record.kind == mneme_core::RecordKind::Episode
                && &record.scope == scope
                && episode_type(record) == Some("attempt")
        })
        .count();
    Ok(WorkspaceState {
        revision,
        generation,
        action_count,
    })
}

fn episode_type(record: &mneme_core::RecordEnvelope) -> Option<&str> {
    record
        .payload
        .get("episode-type")
        .and_then(mneme_core::Value::as_symbol)
        .map(mneme_core::Symbol::as_str)
}

fn run_resume(
    temp: &std::path::Path,
    root: &std::path::Path,
    scope: &mneme_core::ScopeId,
    checkpoint: mneme_core::RecordId,
) -> Result<mneme_core::Value, String> {
    let session = temp.join("session.json");
    let document = serde_json::json!({
        "principal": "agent-cedar",
        "workspace_root": root,
        "scopes": [format!("{}:{}", scope.class().symbol(), scope.local())],
    });
    let bytes = serde_json::to_vec(&document)
        .map_err(|error| format!("cannot encode the session document: {error}"))?;
    std::fs::write(&session, bytes)
        .map_err(|error| format!("cannot write the session: {error}"))?;
    let loaded =
        mneme_api::LocalSession::load(&session).map_err(|error| format!("session: {error}"))?;
    let service = mneme_api::ApiService::new(loaded);
    let command = mneme_api::ApiCommand::Resume {
        request_id: "resume".to_owned(),
        scope: scope.clone(),
        checkpoint,
    };
    let response = service.execute(&command);
    if !response.ok {
        return Err(format!(
            "the production resume failed: {:?}",
            response.value
        ));
    }
    Ok(response.value)
}

fn check_task(spec: &CaseSpec) -> Result<(), String> {
    let evaluation = crate::suites::work::evaluate_task(&spec.task);
    let expectation = &spec.outcome;
    check_task_success(&evaluation, expectation)?;
    check_task_uncertainty(&evaluation, expectation)?;
    check_task_unresolved_attempts(&evaluation, expectation)?;
    check_task_postcondition_checked(&evaluation, expectation)?;
    check_task_postcondition_satisfied(&evaluation, expectation)?;
    check_reason(
        expectation.reason_contains.as_deref(),
        evaluation.reason.as_deref(),
    )
}

fn check_task_success(
    evaluation: &crate::suites::work::TaskEvaluation,
    expectation: &OutcomeExpectation,
) -> Result<(), String> {
    if evaluation.task_success != expectation.task_success {
        return Err(format!(
            "task success is {} but the fixture declares {} (check performed {}, environment satisfies the expected value {}, unresolved attempts {}, reason {:?})",
            evaluation.task_success,
            expectation.task_success,
            evaluation.postcondition_checked,
            evaluation.postcondition_satisfied,
            evaluation.resume.unresolved_attempts,
            evaluation.reason,
        ));
    }
    Ok(())
}

fn check_task_uncertainty(
    evaluation: &crate::suites::work::TaskEvaluation,
    expectation: &OutcomeExpectation,
) -> Result<(), String> {
    if evaluation.resume.uncertainty != expectation.uncertainty {
        return Err(format!(
            "resume uncertainty is {} but the fixture declares {} (unresolved attempts {}, attempts {:?})",
            evaluation.resume.uncertainty,
            expectation.uncertainty,
            evaluation.resume.unresolved_attempts,
            evaluation.resume.attempts,
        ));
    }
    Ok(())
}

fn check_task_unresolved_attempts(
    evaluation: &crate::suites::work::TaskEvaluation,
    expectation: &OutcomeExpectation,
) -> Result<(), String> {
    if evaluation.resume.unresolved_attempts != expectation.unresolved_attempts {
        return Err(format!(
            "unresolved attempts are {} but the fixture declares {} (attempts {:?})",
            evaluation.resume.unresolved_attempts,
            expectation.unresolved_attempts,
            evaluation.resume.attempts,
        ));
    }
    Ok(())
}

fn check_task_postcondition_checked(
    evaluation: &crate::suites::work::TaskEvaluation,
    expectation: &OutcomeExpectation,
) -> Result<(), String> {
    if evaluation.postcondition_checked != expectation.postcondition_checked {
        return Err(format!(
            "the postcondition check was performed={} but the fixture declares {} (environment satisfies the expected value {}, task success {}, reason {:?})",
            evaluation.postcondition_checked,
            expectation.postcondition_checked,
            evaluation.postcondition_satisfied,
            evaluation.task_success,
            evaluation.reason,
        ));
    }
    Ok(())
}

fn check_task_postcondition_satisfied(
    evaluation: &crate::suites::work::TaskEvaluation,
    expectation: &OutcomeExpectation,
) -> Result<(), String> {
    if evaluation.postcondition_satisfied != expectation.postcondition_satisfied {
        return Err(format!(
            "the environment satisfies the expected value={} but the fixture declares {} (check performed {}, task success {}, reason {:?})",
            evaluation.postcondition_satisfied,
            expectation.postcondition_satisfied,
            evaluation.postcondition_checked,
            evaluation.task_success,
            evaluation.reason,
        ));
    }
    Ok(())
}

fn check_reason(expected: Option<&str>, observed: Option<&str>) -> Result<(), String> {
    match (expected, observed) {
        (Some(needle), Some(reason)) if reason.contains(needle) => Ok(()),
        (Some(needle), _) => Err(format!(
            "the task outcome does not report {needle:?}: {observed:?}"
        )),
        (None, Some(reason)) => Err(format!(
            "the task outcome reported an unexpected {reason:?}"
        )),
        (None, None) => Ok(()),
    }
}

fn check_resume_payload(
    payload: &mneme_core::Value,
    expectation: &ResumeExpectation,
    checkpoint: mneme_core::RecordId,
) -> Result<(), String> {
    let data = field(payload, "data")?;
    if field(data, "checkpoint")? != &checkpoint.to_value() {
        return Err("resume reported a different checkpoint".to_owned());
    }
    if symbol_text(field(data, "state")?)? != expectation.state {
        return Err(format!(
            "resume reported state {:?} instead of {:?}",
            symbol_text(field(data, "state")?)?,
            expectation.state
        ));
    }
    if boolean(field(data, "revision-changed")?)? {
        return Err(
            "resume reported a revision change immediately after the checkpoint".to_owned(),
        );
    }
    if field(data, "current-revision")? != field(data, "checkpoint-commit-revision")? {
        return Err("resume read from a revision other than the checkpoint's commit".to_owned());
    }
    if boolean(field(data, "precondition-changed")?)? != expectation.expect_precondition_changed {
        return Err("the resume precondition change flag differs from the fixture".to_owned());
    }
    let planned = sequence(field(data, "planned")?)?;
    if planned.len() != expectation.planned {
        return Err(format!(
            "resume reported {} planned actions instead of {}",
            planned.len(),
            expectation.planned
        ));
    }
    let mut summaries = Vec::with_capacity(planned.len());
    for entry in planned {
        summaries.push(text(field(entry, "summary")?)?);
    }
    let declared: Vec<&str> = expectation.plan.iter().map(String::as_str).collect();
    if summaries != declared {
        return Err(format!(
            "resume reported the plan {summaries:?} instead of {declared:?}"
        ));
    }
    check_collection(data, "attempts", expectation.attempts)?;
    check_collection(data, "verified-outcomes", expectation.verified_outcomes)
}

fn check_collection(data: &mneme_core::Value, name: &str, expected: usize) -> Result<(), String> {
    let recorded = sequence(field(data, name)?)?.len();
    if recorded != expected {
        return Err(format!(
            "resume reported {recorded} {name} instead of {expected}"
        ));
    }
    Ok(())
}

fn field<'a>(value: &'a mneme_core::Value, name: &str) -> Result<&'a mneme_core::Value, String> {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .ok_or_else(|| format!("the resume payload has no {name:?} member"))
}

fn text(value: &mneme_core::Value) -> Result<&str, String> {
    value
        .as_string()
        .ok_or_else(|| "the resume payload member is not text".to_owned())
}

fn symbol_text(value: &mneme_core::Value) -> Result<&str, String> {
    value
        .as_symbol()
        .map(mneme_core::Symbol::as_str)
        .ok_or_else(|| "the resume payload member is not a symbol".to_owned())
}

fn boolean(value: &mneme_core::Value) -> Result<bool, String> {
    value
        .as_boolean()
        .ok_or_else(|| "the resume payload member is not a boolean".to_owned())
}

fn sequence(value: &mneme_core::Value) -> Result<&[mneme_core::Value], String> {
    value
        .as_sequence()
        .ok_or_else(|| "the resume payload member is not a sequence".to_owned())
}

fn load_and_run(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    let mut outcomes = Vec::new();
    for fixture in fixtures {
        let cases = crate::suites::load_cases(&fixture.path, &fixture.entry.suite)?;
        outcomes.reserve(cases.len());
        for case in cases {
            let result =
                crate::suites::declared_expectation(&case, &case.id).and_then(|()| run_case(&case));
            outcomes.push(crate::suites::finish(&case, result));
        }
    }
    Ok(crate::summary::SuiteOutcome::from_cases(
        "evaluation/continuation",
        "memory-evaluation",
        outcomes,
    ))
}

/// Read-only resume, interruption, and independent-postcondition suite.
pub fn execute(
    root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    load_and_run(root, fixtures)
}
