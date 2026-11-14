//! Acceptance cases for the bounded, opt-in consolidation model path.

fn synthetic_model_extractor(
    executable: &str,
) -> Result<mneme_consolidation::model_extractor::ModelExtractor, String> {
    let descriptor = mneme_recall::inference::ModelDescriptor {
        adapter_id: "fixture-worker-profile".to_owned(),
        adapter_version: "fixture-v1".to_owned(),
        model_id: "fixture-model".to_owned(),
        model_revision: "fixture-revision".to_owned(),
        artifact_digest: mneme_recall::inference::input_digest(b"fixture-artifact"),
        tokenizer_id: "fixture-tokenizer".to_owned(),
        tokenizer_digest: mneme_recall::inference::input_digest(b"fixture-tokenizer"),
        prompt_template_digest:
            mneme_consolidation::model_extractor::ModelExtractor::prompt_template_digest(),
        output_schema_digest:
            mneme_consolidation::model_extractor::ModelExtractor::output_schema_digest(),
        settings_digest: mneme_consolidation::model_extractor::ModelExtractor::settings_digest(),
    };
    mneme_consolidation::model_extractor::ModelExtractor::new(
        mneme_recall::inference::InvocationConfig {
            descriptor,
            worker: mneme_recall::inference::WorkerCommand {
                executable: std::path::PathBuf::from(executable),
                args: Vec::new(),
            },
        },
        mneme_recall::inference::InvocationLimits {
            max_input_bytes: 16 * 1_024,
            max_output_bytes: 16 * 1_024,
            max_wall_time: std::time::Duration::from_secs(1),
        },
    )
}

fn model_unavailable(case: &crate::cases::Case) -> Result<(), String> {
    let expected = crate::suites::datalog::expectation(case)?;
    let mut harness = crate::suites::consolidation::Harness::new()?;
    let base = harness.current()?;
    let mut job = harness.job("job-model-unavailable", "consolidate-model-unavailable")?;
    job.extractor = Some(mneme_consolidation::ExtractorDescriptor {
        identity: "fixture-model".to_owned(),
        revision: "sha256:fixture-artifact".to_owned(),
        prompt_digest: "sha256:fixture-prompt".to_owned(),
    });
    let receipt = harness.consolidate(&job)?;
    let expected_status = crate::suites::datalog::expected_text(expected, "status", case)?;
    let expected_generation = crate::suites::datalog::expected_text(expected, "generation", case)?;
    let expected_committed = crate::suites::datalog::expected_count(expected, "committed", case)?;
    let expected_workspace = crate::suites::datalog::expected_text(expected, "workspace", case)?;
    let generation = match &receipt.generation {
        mneme_consolidation::adapter::GenerationMode::ModelUnavailable { .. } => {
            "model-unavailable"
        }
        mneme_consolidation::adapter::GenerationMode::Deterministic => "deterministic",
        mneme_consolidation::adapter::GenerationMode::Model { .. } => "model",
    };
    let workspace_state = if harness.current()? == base {
        "unchanged"
    } else {
        "changed"
    };
    if receipt.status != mneme_consolidation::JobStatus::Partial
        || expected_status != "partial"
        || generation != expected_generation
        || receipt.committed.len() != expected_committed
        || receipt.revision != base
        || workspace_state != expected_workspace
        || receipt.replayed
        || !receipt
            .skipped
            .iter()
            .any(|item| item.reason.contains("unavailable"))
    {
        return Err(format!(
            "unavailable model request reported status {:?}, generation {generation:?}, {} commits, and revision {:?}",
            receipt.status,
            receipt.committed.len(),
            receipt.revision
        ));
    }
    Ok(())
}

fn zero_model_call_budget_refuses_before_dispatch(case: &crate::cases::Case) -> Result<(), String> {
    let expected = crate::suites::datalog::expectation(case)?;
    let mut harness = crate::suites::consolidation::Harness::new()?;
    let base = harness.current()?;
    let progress_path = harness._temp.path().join("zero-model-budget-progress.json");
    let progress_store = mneme_consolidation::runner::ProgressStore::new(&progress_path);
    let worker_path = harness._temp.path().join("no-such-model-worker");
    let worker = worker_path
        .to_str()
        .ok_or_else(|| "the fixture worker path is not valid UTF-8".to_owned())?;
    let extractor = synthetic_model_extractor(worker)?;
    let mut job = harness.job("job-zero-model-budget", "consolidate-zero-model-budget")?;
    job.extractor = Some(extractor.extractor_descriptor().clone());
    job.limits.max_model_calls = 0;
    let error = match mneme_consolidation::adapter::consolidate_workspace_with_model(
        &mut harness.workspace,
        &job,
        &extractor,
        &progress_store,
        &mneme_recall::inference::InvocationControl::new(),
    ) {
        Err(error) => error,
        Ok(_) => {
            return Err("zero model-call budget was accepted instead of refused".to_owned());
        }
    };
    let detail = error.to_string();
    let expected_error = crate::suites::datalog::expected_text(expected, "error-contains", case)?;
    let expected_workspace = crate::suites::datalog::expected_text(expected, "workspace", case)?;
    let expected_progress = crate::suites::datalog::expected_text(expected, "progress", case)?;
    let workspace_state = if harness.current()? == base {
        "unchanged"
    } else {
        "changed"
    };
    let progress_state = if progress_store.load()?.is_none() {
        "absent"
    } else {
        "written"
    };
    if !detail.contains(&expected_error)
        || workspace_state != expected_workspace
        || progress_state != expected_progress
    {
        return Err(format!(
            "zero-budget request returned {detail:?}, workspace {workspace_state}, progress {progress_state}"
        ));
    }
    Ok(())
}

const SCENARIOS: &[crate::suites::datalog::Scenario] = &[
    crate::suites::datalog::Scenario {
        id: "declared-model-without-runtime-is-unavailable",
        expect: "model-unavailable",
        run: model_unavailable,
    },
    crate::suites::datalog::Scenario {
        id: "zero-model-call-budget-refuses-before-dispatch",
        expect: "zero-model-budget",
        run: zero_model_call_budget_refuses_before_dispatch,
    },
];

/// Run bounded model-extraction acceptance cases against a temporary workspace.
pub fn bounded_model_extraction(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    crate::suites::datalog::run_scenarios(
        fixtures,
        "consolidation/model-extraction",
        "bounded-model-extraction",
        SCENARIOS,
    )
}
