//! Controlled downstream comparison of source-only and production
//! consolidation arms. Reports contain identities, digests, counts and
//! measurements only; question answers, source text and model output bytes
//! remain ephemeral.

use serde::Serialize;

const REVIEW_POLICY: &str = "pending-only/no-autoaccept-v1";
const CONSOLIDATION_POLICY: &str = "consolidation-experiment/pending-only-v1";
const MAX_ARM_COUNT: usize = 3;

/// The three controlled workspace conditions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Arm {
    /// Raw visible source history recalled lexically; this is not a no-memory
    /// condition.
    SourceOnlyLexical,
    /// Production deterministic extractive consolidation.
    Deterministic,
    /// Production workspace consolidation using the configured extractor.
    Model,
}

/// Controls held constant across the comparison. `extractor` and its limits
/// are both absent for an explicit unavailable model arm.
pub struct Options<'a> {
    pub reader_limits: super::runner::Limits,
    pub extractor: Option<&'a mneme_recall::inference::InvocationConfig>,
    pub extractor_limits: Option<super::extractor::Limits>,
    /// Finite resource limits for each production consolidation job.
    pub job_limits: mneme_consolidation::JobLimits,
}

/// The lexical and supervised reader identities shared by all arms.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub adapter_id: String,
    pub adapter_version: String,
    pub model_id: String,
    pub model_revision: String,
    pub artifact_digest: String,
    pub tokenizer_id: String,
    pub tokenizer_digest: String,
    pub prompt_template_digest: String,
    pub output_schema_digest: String,
    pub settings_digest: String,
    pub configuration_digest: String,
}

/// Configured budget values, not measured resource use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    pub max_inputs: usize,
    pub max_proposals: usize,
    pub max_time_ms: u64,
    pub max_model_calls_per_job: u32,
    pub max_model_calls_per_experiment: Option<usize>,
    pub max_model_input_bytes: Option<usize>,
    pub max_model_output_bytes: Option<usize>,
    pub max_model_wall_time_ms: Option<u128>,
}

/// Finite lexical-reader and recall limits bound to every arm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetObservation {
    pub max_items: usize,
    pub max_context_bytes: usize,
    pub max_quote_bytes: usize,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    pub max_wall_time_ms: u128,
    pub recall_max_time_ms: u128,
}

/// Full source-visible input, private scoring-key binding, reader identity and
/// all three comparison outcomes.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub experiment_id: String,
    pub split: super::schema::Split,
    pub seed: u64,
    pub run_kind: crate::runmanifest::RunKind,
    pub task_input_digest: String,
    pub fixture_file_digest: String,
    pub fixture_manifest_digest: String,
    pub authorized_corpus_digest: String,
    /// A digest of evaluator-private labels/evidence; never part of an adapter
    /// request.
    pub scoring_key_digest: String,
    pub reader: Identity,
    pub extractor: Option<super::extractor::Identity>,
    pub review_policy: String,
    pub lexical_limits: BudgetObservation,
    pub job_budget: Budget,
    pub arms: Vec<ArmReport>,
    pub missing_arms: Vec<MissingArm>,
}

/// One arm's aggregate quality and complete resource/lifecycle receipt.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmReport {
    pub arm: Arm,
    /// Whether every question's bounded operation and reader observation was
    /// measured. A nested consolidation job may still report `partial` because
    /// ranked recall does not claim an exhaustive source extent.
    pub status: String,
    pub failure_code: Option<String>,
    pub configuration_digest: String,
    pub full_elapsed_micros: u64,
    pub lexical_reader_elapsed_micros: u64,
    pub consolidation_declared_work_ms: Option<u64>,
    /// Host-measured wall time around every production consolidation call.
    pub consolidation_observed_elapsed_ns: u64,
    /// Model-worker time measured by the production job ledger; deterministic
    /// work is not represented as inference time.
    pub consolidation_model_elapsed_ns: Option<u64>,
    pub reader_input_bytes: u64,
    pub reader_context_bytes: u64,
    pub reader_context_serialized_bytes: u64,
    pub reader_retrieval_omissions: usize,
    pub reader_retrieval_truncated_questions: usize,
    pub reader_usage: super::adapter::UsageObservation,
    pub extractor_usage: super::adapter::UsageObservation,
    pub metrics: Option<Metrics>,
    pub questions: Vec<QuestionObservation>,
    pub committed_proposals: Vec<ProposalCommitObservation>,
    pub lifecycle: ProposalLifecycleObservation,
    pub source_preservation: SourcePreservationObservation,
    pub commit_set_digest: String,
}

/// Private evaluator score totals. No expected value or raw reader answer is
/// retained.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub question_count: usize,
    pub scored_questions: usize,
    pub known_questions: usize,
    pub known_correct: usize,
    pub correct: usize,
    pub incorrect: usize,
    pub unknown_questions: usize,
    pub unknown_correct: usize,
    pub unscored_questions: usize,
    pub missing_questions: usize,
    pub invalid_citations: usize,
    pub reader_abstentions: usize,
    pub uncertainty_reports: usize,
}

/// One time-cut question's content-free execution and score receipt.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionObservation {
    pub question_id: String,
    pub known_by_ns: i64,
    pub valid_at_ns: i64,
    pub status: String,
    pub failure_code: Option<String>,
    pub full_elapsed_micros: u64,
    /// This digest binds only the time-eligible visible source identities and
    /// content digests; the bytes are not retained in the report.
    pub visible_source_digest: String,
    pub workspace_revision_before: String,
    pub workspace_revision_after: String,
    pub eligibility_generation_before: u64,
    pub eligibility_generation_after: u64,
    pub consolidation: Option<JobObservation>,
    pub reader: Option<ReadingObservation>,
    pub reader_failure: Option<ReadingFailureObservation>,
    pub expected_label_kind: String,
    pub verdict: String,
    pub answer_correct: Option<bool>,
}

/// The production consolidation receipt, or the content-free durable model
/// progress after a refused/failed model request.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobObservation {
    pub job_id: String,
    pub idempotency_key: String,
    pub policy_version: String,
    /// The engine's job outcome. `partial` with no skipped inputs is a valid
    /// bounded ranked-recall result, not an execution failure.
    pub status: String,
    pub generation_mode: String,
    /// Execution failure; absent for a successfully processed partial recall
    /// extent, whose limitation remains visible in `status`.
    pub failure_code: Option<String>,
    /// Digest of the underlying error detail; raw worker/source-bearing text
    /// is not retained in the experiment report.
    pub failure_detail_digest: Option<String>,
    pub base_revision: Option<String>,
    pub revision: String,
    pub eligibility_generation: u64,
    pub replayed: bool,
    pub operation_elapsed_ns: u64,
    pub declared_work_ms: Option<u64>,
    pub observed_elapsed_ns: Option<u64>,
    pub effective_max_model_calls: u32,
    pub invocations: Vec<InvocationObservation>,
    pub observed_proposal_ids: Vec<String>,
    pub committed_proposal_ids: Vec<String>,
    pub committed_proposals: Vec<ProposalCommitObservation>,
    /// `complete` means the exact commit set was observed; `partial` means
    /// proposal ids are known but record revisions are not; `unresolved` means
    /// a failed/interrupted attempt may have committed without a durable receipt.
    pub commit_observation_status: String,
    pub skipped_inputs: Vec<SkippedInputObservation>,
    pub lifecycle: ProposalLifecycleObservation,
    pub commit_set_digest: String,
}

/// Content-free record of an input skipped by the production consolidation
/// adapter. A digest binds the diagnostic without retaining arbitrary text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedInputObservation {
    pub source_event_id: Option<String>,
    pub input_record_id: String,
    pub input_revision_id: String,
    pub reason_digest: String,
}

/// Content-free receipt for one supervised model invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvocationObservation {
    pub source_event_id: Option<String>,
    pub status: String,
    pub phase: String,
    pub input_digest: String,
    pub input_bytes: u64,
    pub configuration_digest: String,
    pub observed_output_digest: Option<String>,
    pub output_bytes: Option<u64>,
    pub reserved_output_bytes: u64,
    pub reserved_wall_ms: u64,
    pub elapsed_ns: u64,
    pub usage: super::adapter::UsageObservation,
    pub committed_proposal_count: usize,
}

/// Workspace commit identity. Assertion/evidence ids are not source text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalCommitObservation {
    pub proposal_id: String,
    pub assertion_id: String,
    pub assertion_revision: String,
    pub evidence_id: String,
    pub evidence_revision: String,
    pub lifecycle: String,
}

/// Observed state of assertions in the isolated question workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalLifecycleObservation {
    pub proposed: usize,
    pub accepted: usize,
    pub disputed: usize,
    pub superseded: usize,
    pub retracted: usize,
    pub hypothesis_stance: usize,
    pub denial_stance: usize,
    pub explicit_valid_time: usize,
    pub unknown_valid_time: usize,
    pub uncertainty_annotations: usize,
    pub acceptance_attempts: usize,
}

/// Verifiable source-history preservation across the workspace commit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePreservationObservation {
    pub visible_source_count: usize,
    pub digest_before_consolidation: String,
    pub digest_after_consolidation: String,
    pub unchanged: bool,
}

/// An arm that was not measured completely remains explicit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingArm {
    pub arm: Arm,
    pub reason: String,
}

/// Run raw-source lexical recall, deterministic production consolidation, and
/// optionally model-backed production consolidation against identical
/// time-filtered workspaces. Pending proposals are never accepted or
/// presented as reader truth.
pub fn run(
    root: &std::path::Path,
    fixture_file: &str,
    reader_config: &mneme_recall::inference::InvocationConfig,
    options: &Options<'_>,
    control: &mneme_recall::inference::InvocationControl,
) -> Result<Report, String> {
    validate_options(options)?;
    let (fixture, fixture_file_digest) =
        crate::reader::experiment::schema::Fixture::load_with_digest(root, fixture_file)?;
    let reader_invocation_limits = options.reader_limits.invocation();
    super::runner::validate_config(reader_config, reader_invocation_limits)?;
    let task_input_digest = fixture.task_input_digest()?;
    let authorized_corpus_digest = fixture.authorized_corpus_digest();
    let fixture_manifest_digest = super::runner::fixture_manifest_digest(root)?;
    let scoring_key_digest = scoring_key_digest(&fixture)?;
    let reader = identity(reader_config, reader_invocation_limits);
    let extractor = model_extractor(options)?;
    let extractor_identity = options
        .extractor
        .zip(options.extractor_limits)
        .zip(extractor.as_ref())
        .map(|((config, limits), model)| extractor_identity(config, limits, model));
    let budget = budget_observation(options);
    let mut arms = Vec::with_capacity(MAX_ARM_COUNT);
    for arm in [Arm::SourceOnlyLexical, Arm::Deterministic, Arm::Model] {
        arms.push(run_arm(RunArmInput {
            fixture: &fixture,
            arm,
            reader_config,
            options,
            model: extractor.as_ref(),
            control,
        })?);
    }
    let missing_arms =
        arms.iter()
            .filter(|arm| arm.status != "complete")
            .map(|arm| MissingArm {
                arm: arm.arm,
                reason: arm.failure_code.clone().unwrap_or_else(|| {
                    "the arm did not produce a complete measured result".to_owned()
                }),
            })
            .collect();
    Ok(Report {
        format: "mneme.consolidation-experiment-report".to_owned(),
        version: 1,
        experiment_id: fixture.experiment_id.clone(),
        split: fixture.split,
        seed: fixture.seed,
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        task_input_digest,
        fixture_file_digest,
        fixture_manifest_digest,
        authorized_corpus_digest,
        scoring_key_digest,
        reader,
        extractor: extractor_identity,
        review_policy: REVIEW_POLICY.to_owned(),
        lexical_limits: recall_budget_observation(options.reader_limits),
        job_budget: budget,
        arms,
        missing_arms,
    })
}

fn validate_options(options: &Options<'_>) -> Result<(), String> {
    options.reader_limits.validate()?;
    options.job_limits.validate()?;
    if options.job_limits.max_model_calls > mneme_consolidation::runner::MAX_MODEL_CALLS_PER_JOB {
        return Err(format!(
            "per-job model-call budget exceeds the production cap of {}",
            mneme_consolidation::runner::MAX_MODEL_CALLS_PER_JOB
        ));
    }
    match (options.extractor, options.extractor_limits) {
        (None, None) => Ok(()),
        (Some(_), None) => Err("model extractor requires explicit finite limits".to_owned()),
        (None, Some(_)) => Err("extractor limits were supplied without a model worker".to_owned()),
        (Some(_), Some(limits)) if limits.max_model_calls == 0 => {
            Err("experiment model-call budget must be positive".to_owned())
        }
        (Some(_), Some(_)) if options.job_limits.max_model_calls == 0 => {
            Err("per-job model-call budget must be positive for a model arm".to_owned())
        }
        (Some(_), Some(_)) => Ok(()),
    }
}

fn model_extractor(
    options: &Options<'_>,
) -> Result<Option<mneme_consolidation::model_extractor::ModelExtractor>, String> {
    options
        .extractor
        .zip(options.extractor_limits)
        .map(|(config, limits)| {
            mneme_consolidation::model_extractor::ModelExtractor::new(
                config.clone(),
                limits.invocation,
            )
        })
        .transpose()
}

struct RunArmInput<'a, 'extractor> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    arm: Arm,
    reader_config: &'a mneme_recall::inference::InvocationConfig,
    options: &'a Options<'extractor>,
    model: Option<&'a mneme_consolidation::model_extractor::ModelExtractor>,
    control: &'a mneme_recall::inference::InvocationControl,
}

fn run_arm(input: RunArmInput<'_, '_>) -> Result<ArmReport, String> {
    let started = super::measure::start();
    let arm_config_digest =
        arm_configuration_digest(input.arm, input.reader_config, input.options, input.model)?;
    let is_model_unavailable = input.arm == Arm::Model && input.model.is_none();
    let mut state = RunArmState::new(&input, is_model_unavailable);
    run_arm_questions(&input, &mut state, is_model_unavailable)?;
    finish_arm(
        input,
        state,
        started,
        arm_config_digest,
        is_model_unavailable,
    )
}

struct RunArmState {
    remaining_model_calls: usize,
    questions: Vec<QuestionObservation>,
    commits: Vec<ProposalCommitObservation>,
    lifecycle: ProposalLifecycleObservation,
    reader_usage: UsageAccumulator,
    extractor_usage: UsageAccumulator,
    reader_input_bytes: u64,
    reader_context_bytes: u64,
    reader_context_serialized_bytes: u64,
    reader_retrieval_omissions: usize,
    reader_retrieval_truncated_questions: usize,
    reader_elapsed_micros: u64,
    consolidation_declared_work_ms: Option<u64>,
    consolidation_observed_elapsed_ns: u64,
    consolidation_model_elapsed_ns: Option<u64>,
    is_all_complete: bool,
    failure_code: Option<String>,
    source_digests_before: Vec<String>,
    source_digests_after: Vec<String>,
    is_source_unchanged: bool,
    source_count: usize,
}

impl RunArmState {
    fn new(input: &RunArmInput<'_, '_>, is_model_unavailable: bool) -> Self {
        let question_count = input.fixture.visible.questions.len();
        Self {
            remaining_model_calls: if input.arm == Arm::Model {
                input
                    .options
                    .extractor_limits
                    .map_or(0, |limits| limits.max_model_calls)
            } else {
                0
            },
            questions: Vec::with_capacity(question_count),
            commits: Vec::with_capacity(
                question_count.saturating_mul(input.options.job_limits.max_proposals),
            ),
            lifecycle: ProposalLifecycleObservation::default(),
            reader_usage: UsageAccumulator::default(),
            extractor_usage: UsageAccumulator::default(),
            reader_input_bytes: 0,
            reader_context_bytes: 0,
            reader_context_serialized_bytes: 0,
            reader_retrieval_omissions: 0,
            reader_retrieval_truncated_questions: 0,
            reader_elapsed_micros: 0,
            consolidation_declared_work_ms: (input.arm != Arm::SourceOnlyLexical
                && !is_model_unavailable)
                .then_some(0),
            consolidation_observed_elapsed_ns: 0,
            consolidation_model_elapsed_ns: (input.arm != Arm::SourceOnlyLexical
                && !is_model_unavailable)
                .then_some(0),
            is_all_complete: !is_model_unavailable,
            failure_code: is_model_unavailable.then(|| "model-extractor-not-configured".to_owned()),
            source_digests_before: Vec::with_capacity(question_count),
            source_digests_after: Vec::with_capacity(question_count),
            is_source_unchanged: true,
            source_count: 0,
        }
    }
}

fn run_arm_questions(
    input: &RunArmInput<'_, '_>,
    state: &mut RunArmState,
    is_model_unavailable: bool,
) -> Result<(), String> {
    for question in &input.fixture.visible.questions {
        run_arm_question(RunArmQuestionInput {
            fixture: input.fixture,
            arm: input.arm,
            reader_config: input.reader_config,
            options: input.options,
            model: input.model,
            control: input.control,
            is_model_unavailable,
            remaining_model_calls: &mut state.remaining_model_calls,
            questions: &mut state.questions,
            commits: &mut state.commits,
            lifecycle: &mut state.lifecycle,
            reader_usage: &mut state.reader_usage,
            extractor_usage: &mut state.extractor_usage,
            reader_input_bytes: &mut state.reader_input_bytes,
            reader_context_bytes: &mut state.reader_context_bytes,
            reader_context_serialized_bytes: &mut state.reader_context_serialized_bytes,
            reader_retrieval_omissions: &mut state.reader_retrieval_omissions,
            reader_retrieval_truncated_questions: &mut state.reader_retrieval_truncated_questions,
            reader_elapsed_micros: &mut state.reader_elapsed_micros,
            consolidation_declared_work_ms: &mut state.consolidation_declared_work_ms,
            consolidation_observed_elapsed_ns: &mut state.consolidation_observed_elapsed_ns,
            consolidation_model_elapsed_ns: &mut state.consolidation_model_elapsed_ns,
            is_all_complete: &mut state.is_all_complete,
            failure_code: &mut state.failure_code,
            source_digests_before: &mut state.source_digests_before,
            source_digests_after: &mut state.source_digests_after,
            is_source_unchanged: &mut state.is_source_unchanged,
            source_count: &mut state.source_count,
            question,
        })?;
    }
    Ok(())
}

fn finish_arm(
    input: RunArmInput<'_, '_>,
    mut state: RunArmState,
    started: std::time::Instant,
    arm_config_digest: String,
    is_model_unavailable: bool,
) -> Result<ArmReport, String> {
    let metrics = metrics_for(&state.questions);
    let source_digest_before = digest_joined(&state.source_digests_before);
    let source_digest_after = digest_joined(&state.source_digests_after);
    let source_preservation = SourcePreservationObservation {
        visible_source_count: state.source_count,
        digest_before_consolidation: source_digest_before,
        digest_after_consolidation: source_digest_after,
        unchanged: state.is_source_unchanged,
    };
    let commit_set_digest = commit_digest(&state.commits)?;
    let status = if is_model_unavailable {
        "unavailable"
    } else if state.is_all_complete
        && state
            .questions
            .iter()
            .all(|question| question.status == "complete")
    {
        "complete"
    } else {
        "incomplete"
    };
    if status != "complete" {
        state.failure_code.get_or_insert_with(|| {
            if is_model_unavailable {
                "model-extractor-not-configured".to_owned()
            } else {
                "one-or-more-questions-incomplete".to_owned()
            }
        });
    }
    let complete_metrics = (status == "complete").then_some(metrics);
    Ok(ArmReport {
        arm: input.arm,
        status: status.to_owned(),
        failure_code: state.failure_code,
        configuration_digest: arm_config_digest,
        full_elapsed_micros: super::measure::micros(super::measure::since(started)),
        lexical_reader_elapsed_micros: state.reader_elapsed_micros,
        consolidation_declared_work_ms: state.consolidation_declared_work_ms,
        consolidation_observed_elapsed_ns: state.consolidation_observed_elapsed_ns,
        consolidation_model_elapsed_ns: state.consolidation_model_elapsed_ns,
        reader_input_bytes: state.reader_input_bytes,
        reader_context_bytes: state.reader_context_bytes,
        reader_context_serialized_bytes: state.reader_context_serialized_bytes,
        reader_retrieval_omissions: state.reader_retrieval_omissions,
        reader_retrieval_truncated_questions: state.reader_retrieval_truncated_questions,
        reader_usage: state.reader_usage.finish(),
        extractor_usage: state.extractor_usage.finish(),
        metrics: complete_metrics,
        questions: state.questions,
        committed_proposals: state.commits,
        lifecycle: state.lifecycle,
        source_preservation,
        commit_set_digest,
    })
}

struct RunArmQuestionInput<'a, 'options> {
    fixture: &'a super::schema::Fixture,
    arm: Arm,
    reader_config: &'a mneme_recall::inference::InvocationConfig,
    options: &'a Options<'options>,
    model: Option<&'a mneme_consolidation::model_extractor::ModelExtractor>,
    control: &'a mneme_recall::inference::InvocationControl,
    is_model_unavailable: bool,
    remaining_model_calls: &'a mut usize,
    questions: &'a mut Vec<QuestionObservation>,
    commits: &'a mut Vec<ProposalCommitObservation>,
    lifecycle: &'a mut ProposalLifecycleObservation,
    reader_usage: &'a mut UsageAccumulator,
    extractor_usage: &'a mut UsageAccumulator,
    reader_input_bytes: &'a mut u64,
    reader_context_bytes: &'a mut u64,
    reader_context_serialized_bytes: &'a mut u64,
    reader_retrieval_omissions: &'a mut usize,
    reader_retrieval_truncated_questions: &'a mut usize,
    reader_elapsed_micros: &'a mut u64,
    consolidation_declared_work_ms: &'a mut Option<u64>,
    consolidation_observed_elapsed_ns: &'a mut u64,
    consolidation_model_elapsed_ns: &'a mut Option<u64>,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    source_digests_before: &'a mut Vec<String>,
    source_digests_after: &'a mut Vec<String>,
    is_source_unchanged: &'a mut bool,
    source_count: &'a mut usize,
    question: &'a super::schema::VisibleQuestion,
}

struct ArmQuestionObservation {
    question_started: std::time::Instant,
    before_revision: String,
    before_generation: u64,
    source_input_digest: String,
    consolidation: Option<JobObservation>,
    question_failure: Option<String>,
    after_revision: String,
    after_generation: u64,
}

fn run_arm_question(mut input: RunArmQuestionInput<'_, '_>) -> Result<(), String> {
    let question_started = super::measure::start();
    let mut session =
        super::runner::QuestionWorkspace::open_for_consolidation(input.fixture, input.question)?;
    let before_revision = session.revision.to_hex();
    let before_generation = session.generation;
    let source_input_digest = workspace_source_digest(&mut session)?;
    *input.source_count = input.source_count.saturating_add(session.events.len());
    input
        .source_digests_before
        .push(source_input_digest.clone());
    let (consolidation, mut question_failure) = apply_question_arm(QuestionArmInput {
        fixture: input.fixture,
        arm: input.arm,
        options: input.options,
        model: input.model,
        control: input.control,
        remaining_model_calls: input.remaining_model_calls,
        commits: input.commits,
        lifecycle: input.lifecycle,
        extractor_usage: input.extractor_usage,
        consolidation_declared_work_ms: input.consolidation_declared_work_ms,
        consolidation_observed_elapsed_ns: input.consolidation_observed_elapsed_ns,
        consolidation_model_elapsed_ns: input.consolidation_model_elapsed_ns,
        is_all_complete: input.is_all_complete,
        failure_code: input.failure_code,
        question: input.question,
        session: &mut session,
        before_revision: &before_revision,
    })?;
    let (after_revision, after_generation) = verify_question_sources(
        &mut input,
        &mut session,
        &source_input_digest,
        &mut question_failure,
    )?;
    record_arm_question_observation(
        input,
        &mut session,
        ArmQuestionObservation {
            question_started,
            before_revision,
            before_generation,
            source_input_digest,
            consolidation,
            question_failure,
            after_revision,
            after_generation,
        },
    )
}

fn record_arm_question_observation(
    input: RunArmQuestionInput<'_, '_>,
    session: &mut super::runner::QuestionWorkspace,
    outcome: ArmQuestionObservation,
) -> Result<(), String> {
    let (reader, reader_error, reader_failure) = run_lexical_question(QuestionReadingInput {
        fixture: input.fixture,
        reader_config: input.reader_config,
        options: input.options,
        control: input.control,
        is_model_unavailable: input.is_model_unavailable,
        reader_usage: input.reader_usage,
        reader_input_bytes: input.reader_input_bytes,
        reader_context_bytes: input.reader_context_bytes,
        reader_context_serialized_bytes: input.reader_context_serialized_bytes,
        reader_retrieval_omissions: input.reader_retrieval_omissions,
        reader_retrieval_truncated_questions: input.reader_retrieval_truncated_questions,
        reader_elapsed_micros: input.reader_elapsed_micros,
        is_all_complete: input.is_all_complete,
        failure_code: input.failure_code,
        question: input.question,
        session,
    })?;
    record_question_observation(QuestionObservationInput {
        fixture: input.fixture,
        is_model_unavailable: input.is_model_unavailable,
        questions: input.questions,
        is_all_complete: input.is_all_complete,
        failure_code: input.failure_code,
        question: input.question,
        question_started: outcome.question_started,
        before_revision: outcome.before_revision,
        before_generation: outcome.before_generation,
        source_input_digest: outcome.source_input_digest,
        consolidation: outcome.consolidation,
        question_failure: outcome.question_failure,
        after_revision: outcome.after_revision,
        after_generation: outcome.after_generation,
        reader,
        reader_error,
        reader_failure,
    })?;
    Ok(())
}

fn verify_question_sources(
    input: &mut RunArmQuestionInput<'_, '_>,
    session: &mut super::runner::QuestionWorkspace,
    source_input_digest: &str,
    question_failure: &mut Option<String>,
) -> Result<(String, u64), String> {
    let after_revision = session.revision.to_hex();
    let after_generation = session.generation;
    let after_source_digest = workspace_source_digest(session)?;
    let is_question_source_unchanged = source_input_digest == after_source_digest;
    *input.is_source_unchanged &= is_question_source_unchanged;
    input.source_digests_after.push(after_source_digest);
    if !is_question_source_unchanged {
        *input.is_all_complete = false;
        let code = "visible-source-changed-during-consolidation".to_owned();
        input.failure_code.get_or_insert_with(|| code.clone());
        question_failure.get_or_insert(code);
    }
    Ok((after_revision, after_generation))
}

struct QuestionObservationInput<'a> {
    fixture: &'a super::schema::Fixture,
    is_model_unavailable: bool,
    questions: &'a mut Vec<QuestionObservation>,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    question: &'a super::schema::VisibleQuestion,
    question_started: std::time::Instant,
    before_revision: String,
    before_generation: u64,
    source_input_digest: String,
    consolidation: Option<JobObservation>,
    question_failure: Option<String>,
    after_revision: String,
    after_generation: u64,
    reader: Option<ReadingObservation>,
    reader_error: Option<String>,
    reader_failure: Option<ReadingFailureObservation>,
}

fn record_question_observation(input: QuestionObservationInput<'_>) -> Result<(), String> {
    let QuestionObservationInput {
        fixture,
        is_model_unavailable,
        questions,
        is_all_complete,
        failure_code,
        question,
        question_started,
        before_revision,
        before_generation,
        source_input_digest,
        consolidation,
        question_failure,
        after_revision,
        after_generation,
        reader,
        mut reader_error,
        reader_failure,
    } = input;
    let (label_kind, verdict, answer_correct) =
        question_verdict(fixture, question, reader.as_ref())?;
    let is_reader_incomplete = reader
        .as_ref()
        .is_some_and(|observation| observation.status != "complete");
    if is_reader_incomplete {
        *is_all_complete = false;
        let code = reader
            .as_ref()
            .map_or("lexical-reader-incomplete", |observation| {
                status_failure_code(&observation.status)
            })
            .to_owned();
        failure_code.get_or_insert_with(|| code.clone());
        reader_error.get_or_insert(code);
    }
    let row_status = if is_model_unavailable {
        "unavailable".to_owned()
    } else if reader_error.is_some() || is_reader_incomplete || question_failure.is_some() {
        "incomplete".to_owned()
    } else {
        "complete".to_owned()
    };
    let failure = question_failure.or(reader_error);
    questions.push(QuestionObservation {
        question_id: question.id.clone(),
        known_by_ns: question.known_by_ns,
        valid_at_ns: question.valid_at_ns,
        status: row_status,
        failure_code: failure,
        full_elapsed_micros: super::measure::micros(super::measure::since(question_started)),
        visible_source_digest: source_input_digest.clone(),
        workspace_revision_before: before_revision,
        workspace_revision_after: after_revision,
        eligibility_generation_before: before_generation,
        eligibility_generation_after: after_generation,
        consolidation,
        reader,
        reader_failure,
        expected_label_kind: label_kind,
        verdict,
        answer_correct,
    });
    Ok(())
}

fn question_verdict(
    fixture: &super::schema::Fixture,
    question: &super::schema::VisibleQuestion,
    reader: Option<&ReadingObservation>,
) -> Result<(String, String, Option<bool>), String> {
    let expected = super::runner::expectation_for(fixture, &question.id)?;
    let label_kind = expected_label_kind(&expected.label);
    let (verdict, answer_correct) = reader.map_or_else(
        || {
            (
                if label_kind == "unscored" {
                    "unscored"
                } else {
                    "missing"
                }
                .to_owned(),
                None,
            )
        },
        |observation| {
            let correct = observation.answer_correct;
            let verdict = if label_kind == "unscored" {
                "unscored"
            } else if observation.status != "complete" {
                "missing"
            } else if correct == Some(true) {
                "correct"
            } else if correct == Some(false) {
                "incorrect"
            } else {
                "missing"
            };
            (verdict.to_owned(), correct)
        },
    );
    Ok((label_kind, verdict, answer_correct))
}

struct QuestionReadingInput<'a, 'options> {
    fixture: &'a super::schema::Fixture,
    reader_config: &'a mneme_recall::inference::InvocationConfig,
    options: &'a Options<'options>,
    control: &'a mneme_recall::inference::InvocationControl,
    is_model_unavailable: bool,
    reader_usage: &'a mut UsageAccumulator,
    reader_input_bytes: &'a mut u64,
    reader_context_bytes: &'a mut u64,
    reader_context_serialized_bytes: &'a mut u64,
    reader_retrieval_omissions: &'a mut usize,
    reader_retrieval_truncated_questions: &'a mut usize,
    reader_elapsed_micros: &'a mut u64,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    question: &'a super::schema::VisibleQuestion,
    session: &'a mut super::runner::QuestionWorkspace,
}

/// One question's reader outcome: the observation, failure code and failure record.
type QuestionReading = (
    Option<ReadingObservation>,
    Option<String>,
    Option<ReadingFailureObservation>,
);

fn run_lexical_question(input: QuestionReadingInput<'_, '_>) -> Result<QuestionReading, String> {
    let QuestionReadingInput {
        fixture,
        reader_config,
        options,
        control,
        is_model_unavailable,
        reader_usage,
        reader_input_bytes,
        reader_context_bytes,
        reader_context_serialized_bytes,
        reader_retrieval_omissions,
        reader_retrieval_truncated_questions,
        reader_elapsed_micros,
        is_all_complete,
        failure_code,
        question,
        session,
    } = input;
    let (reader, reader_error, reader_failure) = if is_model_unavailable {
        (None, None, None)
    } else {
        let started = super::measure::start();
        let expected = super::runner::expectation_for(fixture, &question.id)?;
        match super::runner::run_memory_question(super::runner::MemoryQuestionInput {
            config: reader_config,
            question,
            claim_id: &expected.claim_id,
            session,
            mode: super::runner::Mode::Lexical,
            semantic: None,
            limits: options.reader_limits,
            control,
        }) {
            Ok(measurement) => successful_observation(SuccessfulObservationInput {
                fixture,
                options,
                reader_usage,
                reader_input_bytes,
                reader_context_bytes,
                reader_context_serialized_bytes,
                reader_retrieval_omissions,
                reader_retrieval_truncated_questions,
                reader_elapsed_micros,
                question,
                started,
                expected,
                measurement,
            })?,
            Err(failure) => lexical_failure_observation(
                failure,
                is_all_complete,
                failure_code,
                reader_elapsed_micros,
            ),
        }
    };
    Ok((reader, reader_error, reader_failure))
}

fn lexical_failure_observation(
    failure: Box<super::runner::QuestionFailure>,
    is_all_complete: &mut bool,
    failure_code: &mut Option<String>,
    reader_elapsed_micros: &mut u64,
) -> QuestionReading {
    *is_all_complete = false;
    let code = status_failure_code(&failure.status).to_owned();
    let elapsed_micros = super::measure::saturate(failure.elapsed_ms.saturating_mul(1_000));
    *reader_elapsed_micros = reader_elapsed_micros.saturating_add(elapsed_micros);
    failure_code.get_or_insert_with(|| code.clone());
    let reader_failure = ReadingFailureObservation {
        status: failure.status.clone(),
        retrieval_status: failure.retrieval_status.clone(),
        failure_code: code.clone(),
        detail_digest: super::runner::digest_text(failure.detail.as_bytes()),
        elapsed_micros,
        retrieval_omissions: failure.retrieval_omissions,
        retrieval_truncated: failure.retrieval_truncated,
        index_versions: failure.index_versions,
        fusion_policies: failure.fusion_policies,
        semantic_configuration_digest: failure.semantic_configuration_digest,
        semantic: failure.semantic,
    };
    (None, Some(code), Some(reader_failure))
}

struct QuestionArmInput<'a, 'options> {
    fixture: &'a super::schema::Fixture,
    arm: Arm,
    options: &'a Options<'options>,
    model: Option<&'a mneme_consolidation::model_extractor::ModelExtractor>,
    control: &'a mneme_recall::inference::InvocationControl,
    remaining_model_calls: &'a mut usize,
    commits: &'a mut Vec<ProposalCommitObservation>,
    lifecycle: &'a mut ProposalLifecycleObservation,
    extractor_usage: &'a mut UsageAccumulator,
    consolidation_declared_work_ms: &'a mut Option<u64>,
    consolidation_observed_elapsed_ns: &'a mut u64,
    consolidation_model_elapsed_ns: &'a mut Option<u64>,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    question: &'a super::schema::VisibleQuestion,
    session: &'a mut super::runner::QuestionWorkspace,
    before_revision: &'a str,
}

fn apply_question_arm(
    input: QuestionArmInput<'_, '_>,
) -> Result<(Option<JobObservation>, Option<String>), String> {
    let QuestionArmInput {
        fixture,
        arm,
        options,
        model,
        control,
        remaining_model_calls,
        commits,
        lifecycle,
        extractor_usage,
        consolidation_declared_work_ms,
        consolidation_observed_elapsed_ns,
        consolidation_model_elapsed_ns,
        is_all_complete,
        failure_code,
        question,
        session,
        before_revision,
    } = input;
    let mut consolidation = None;
    let mut question_failure = None;
    match arm {
        Arm::SourceOnlyLexical => {}
        Arm::Deterministic => {
            run_deterministic_arm(DeterministicArmInput {
                fixture,
                arm,
                options,
                commits,
                lifecycle,
                consolidation_declared_work_ms,
                consolidation_observed_elapsed_ns,
                consolidation_model_elapsed_ns,
                is_all_complete,
                failure_code,
                question,
                session,
                before_revision,
                consolidation: &mut consolidation,
                question_failure: &mut question_failure,
            })?;
        }
        Arm::Model => {
            run_model_arm(ModelArmInput {
                fixture,
                arm,
                options,
                model,
                control,
                remaining_model_calls,
                commits,
                lifecycle,
                extractor_usage,
                consolidation_declared_work_ms,
                consolidation_observed_elapsed_ns,
                consolidation_model_elapsed_ns,
                is_all_complete,
                failure_code,
                question,
                session,
                before_revision,
                consolidation: &mut consolidation,
                question_failure: &mut question_failure,
            })?;
        }
    }
    Ok((consolidation, question_failure))
}

struct SuccessfulObservationInput<'a, 'options> {
    fixture: &'a super::schema::Fixture,
    options: &'a Options<'options>,
    reader_usage: &'a mut UsageAccumulator,
    reader_input_bytes: &'a mut u64,
    reader_context_bytes: &'a mut u64,
    reader_context_serialized_bytes: &'a mut u64,
    reader_retrieval_omissions: &'a mut usize,
    reader_retrieval_truncated_questions: &'a mut usize,
    reader_elapsed_micros: &'a mut u64,
    question: &'a super::schema::VisibleQuestion,
    started: std::time::Instant,
    expected: &'a super::schema::QuestionExpectation,
    measurement: super::runner::QuestionMeasurement,
}

fn successful_observation(
    input: SuccessfulObservationInput<'_, '_>,
) -> Result<QuestionReading, String> {
    let SuccessfulObservationInput {
        fixture,
        options,
        reader_usage,
        reader_input_bytes,
        reader_context_bytes,
        reader_context_serialized_bytes,
        reader_retrieval_omissions,
        reader_retrieval_truncated_questions,
        reader_elapsed_micros,
        question,
        started,
        expected,
        measurement,
    } = input;
    let score_history = crate::reader::experiment::schema::scoring_history(fixture, question)?;
    let retrieval = crate::interpretation::evaluate_reader_retrieval(
        &score_history,
        &measurement.retrieval_citations,
        Some(super::measure::count(
            options.reader_limits.max_context_bytes,
        )),
    )?;
    let reading = if matches!(
        expected.label,
        crate::receipts::ExpectedLabel::Unscored { .. }
    ) {
        None
    } else {
        measurement
            .call
            .answer
            .as_ref()
            .map(|answer| {
                crate::interpretation::evaluate_reader_answer(&score_history, answer)
                    .map(|evaluation| evaluation.reading)
            })
            .transpose()?
    };
    let elapsed = super::measure::micros(super::measure::since(started));
    *reader_elapsed_micros = reader_elapsed_micros.saturating_add(elapsed);
    *reader_input_bytes =
        reader_input_bytes.saturating_add(super::measure::count(measurement.reader_input_bytes));
    *reader_context_bytes = reader_context_bytes.saturating_add(measurement.context_text_bytes);
    *reader_context_serialized_bytes = reader_context_serialized_bytes
        .saturating_add(super::measure::count(measurement.context_serialized_bytes));
    *reader_retrieval_omissions =
        reader_retrieval_omissions.saturating_add(measurement.retrieval_omissions);
    if measurement.retrieval_truncated {
        *reader_retrieval_truncated_questions =
            reader_retrieval_truncated_questions.saturating_add(1);
    }
    reader_usage.add(&measurement.call.observation.usage);
    let observation = lexical_observation(
        measurement,
        retrieval.stage.status.name(),
        reading.as_ref().map(report_answer_correct),
        reading.as_ref().map(|reading| reading.citations_valid),
        elapsed,
    );
    Ok((Some(observation), None, None))
}

struct ModelArmInput<'a, 'options> {
    fixture: &'a super::schema::Fixture,
    arm: Arm,
    options: &'a Options<'options>,
    model: Option<&'a mneme_consolidation::model_extractor::ModelExtractor>,
    control: &'a mneme_recall::inference::InvocationControl,
    remaining_model_calls: &'a mut usize,
    commits: &'a mut Vec<ProposalCommitObservation>,
    lifecycle: &'a mut ProposalLifecycleObservation,
    extractor_usage: &'a mut UsageAccumulator,
    consolidation_declared_work_ms: &'a mut Option<u64>,
    consolidation_observed_elapsed_ns: &'a mut u64,
    consolidation_model_elapsed_ns: &'a mut Option<u64>,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    question: &'a super::schema::VisibleQuestion,
    session: &'a mut super::runner::QuestionWorkspace,
    before_revision: &'a str,
    consolidation: &'a mut Option<JobObservation>,
    question_failure: &'a mut Option<String>,
}

fn run_model_arm(input: ModelArmInput<'_, '_>) -> Result<(), String> {
    let Some(model) = input.model else {
        *input.question_failure = Some("model-extractor-not-configured".to_owned());
        return Ok(());
    };
    if *input.remaining_model_calls == 0 {
        *input.is_all_complete = false;
        input
            .failure_code
            .get_or_insert_with(|| "experiment-model-call-budget-exhausted".to_owned());
        *input.question_failure = Some("experiment-model-call-budget-exhausted".to_owned());
        return Ok(());
    }
    execute_model_job(input, model)
}

fn execute_model_job(
    input: ModelArmInput<'_, '_>,
    model: &mneme_consolidation::model_extractor::ModelExtractor,
) -> Result<(), String> {
    let mut limits = input.options.job_limits;
    limits.max_model_calls = limits
        .max_model_calls
        .min(saturating_u32_from_usize(*input.remaining_model_calls));
    let extractor_digest = model.configuration_digest();
    let job = workspace_job(WorkspaceJobInput {
        fixture: input.fixture,
        question: input.question,
        session: &*input.session,
        arm: input.arm,
        reader_limits: input.options.reader_limits,
        limits,
        extractor: Some(model.extractor_descriptor().clone()),
        extractor_configuration_digest: Some(&extractor_digest),
    })?;
    let (operation, elapsed_ns, progress, progress_unreadable) =
        model_invocation(input.session, &job, model, input.control);
    let attempts =
        model_attempt_observations(progress.as_ref(), operation.as_ref().ok(), input.session);
    account_model_attempts(ModelAttemptAccountingInput {
        attempts: &attempts,
        progress: progress.as_ref(),
        progress_unreadable,
        operation_failed: operation.is_err(),
        extractor_usage: input.extractor_usage,
        remaining_model_calls: input.remaining_model_calls,
    });
    record_model_result(ModelResultInput {
        arm: input,
        limits,
        job,
        elapsed_ns,
        progress,
        progress_unreadable,
        attempts,
        operation,
    })
}

struct ModelResultInput<'a, 'options> {
    arm: ModelArmInput<'a, 'options>,
    limits: mneme_consolidation::JobLimits,
    job: mneme_consolidation::adapter::WorkspaceJob,
    elapsed_ns: u64,
    progress: Option<mneme_consolidation::runner::JobProgress>,
    progress_unreadable: bool,
    attempts: Vec<InvocationObservation>,
    operation: Result<
        mneme_consolidation::adapter::WorkspaceReceipt,
        mneme_consolidation::adapter::Failure,
    >,
}

fn record_model_result(input: ModelResultInput<'_, '_>) -> Result<(), String> {
    let ModelResultInput {
        arm,
        limits,
        job,
        elapsed_ns,
        progress,
        progress_unreadable,
        attempts,
        operation,
    } = input;
    let mut state = ModelJobState {
        commits: arm.commits,
        lifecycle: arm.lifecycle,
        consolidation_declared_work_ms: arm.consolidation_declared_work_ms,
        consolidation_observed_elapsed_ns: arm.consolidation_observed_elapsed_ns,
        consolidation_model_elapsed_ns: arm.consolidation_model_elapsed_ns,
        is_all_complete: arm.is_all_complete,
        failure_code: arm.failure_code,
        session: arm.session,
        consolidation: arm.consolidation,
        question_failure: arm.question_failure,
    };
    match operation {
        Ok(receipt) => model_job_receipt(ModelReceiptInput {
            state: &mut state,
            limits,
            job: &job,
            elapsed_ns,
            progress_unreadable,
            attempts,
            receipt,
        }),
        Err(error) => model_job_failure(ModelFailureInput {
            state: &mut state,
            before_revision: arm.before_revision,
            limits,
            job,
            elapsed_ns,
            progress,
            progress_unreadable,
            attempts,
            error,
        }),
    }
}

fn model_invocation(
    session: &mut super::runner::QuestionWorkspace,
    job: &mneme_consolidation::adapter::WorkspaceJob,
    model: &mneme_consolidation::model_extractor::ModelExtractor,
    control: &mneme_recall::inference::InvocationControl,
) -> (
    Result<mneme_consolidation::adapter::WorkspaceReceipt, mneme_consolidation::adapter::Failure>,
    u64,
    Option<mneme_consolidation::runner::JobProgress>,
    bool,
) {
    let progress_store = session.consolidation_progress_store();
    let operation_started = super::measure::start();
    let operation = mneme_consolidation::adapter::consolidate_workspace_with_model(
        &mut session.workspace,
        job,
        model,
        &progress_store,
        control,
    );
    let elapsed_ns = super::measure::nanos(super::measure::since(operation_started));
    let (progress, progress_unreadable) = match progress_store.load() {
        Ok(progress) => (progress, false),
        Err(_) => (None, true),
    };
    (operation, elapsed_ns, progress, progress_unreadable)
}

struct ModelAttemptAccountingInput<'a> {
    attempts: &'a [InvocationObservation],
    progress: Option<&'a mneme_consolidation::runner::JobProgress>,
    progress_unreadable: bool,
    operation_failed: bool,
    extractor_usage: &'a mut UsageAccumulator,
    remaining_model_calls: &'a mut usize,
}

fn model_attempt_observations(
    progress: Option<&mneme_consolidation::runner::JobProgress>,
    receipt: Option<&mneme_consolidation::adapter::WorkspaceReceipt>,
    session: &super::runner::QuestionWorkspace,
) -> Vec<InvocationObservation> {
    if let Some(progress) = progress {
        progress
            .model_attempts
            .iter()
            .map(|attempt| attempt_observation_from_progress(attempt, session))
            .collect()
    } else if let Some(receipt) = receipt {
        match &receipt.generation {
            mneme_consolidation::adapter::GenerationMode::Model { attempts } => attempts
                .iter()
                .map(|attempt| invocation_observation(attempt, session))
                .collect(),
            _ => Vec::new(),
        }
    } else {
        Vec::new()
    }
}

fn account_model_attempts(input: ModelAttemptAccountingInput<'_>) {
    for attempt in input.attempts {
        input.extractor_usage.add(&attempt.usage);
    }
    let attempted = input.progress.map_or(input.attempts.len(), |progress| {
        progress.model_attempts.len()
    });
    if input.progress_unreadable && input.operation_failed {
        // Do not dispatch more work after losing the durable reservation ledger.
        *input.remaining_model_calls = 0;
    } else {
        *input.remaining_model_calls = input.remaining_model_calls.saturating_sub(attempted);
    }
}

struct ModelJobState<'a> {
    commits: &'a mut Vec<ProposalCommitObservation>,
    lifecycle: &'a mut ProposalLifecycleObservation,
    consolidation_declared_work_ms: &'a mut Option<u64>,
    consolidation_observed_elapsed_ns: &'a mut u64,
    consolidation_model_elapsed_ns: &'a mut Option<u64>,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    session: &'a mut super::runner::QuestionWorkspace,
    consolidation: &'a mut Option<JobObservation>,
    question_failure: &'a mut Option<String>,
}

struct ModelReceiptInput<'a, 'state> {
    state: &'a mut ModelJobState<'state>,
    limits: mneme_consolidation::JobLimits,
    job: &'a mneme_consolidation::adapter::WorkspaceJob,
    elapsed_ns: u64,
    progress_unreadable: bool,
    attempts: Vec<InvocationObservation>,
    receipt: mneme_consolidation::adapter::WorkspaceReceipt,
}

fn model_job_receipt(input: ModelReceiptInput<'_, '_>) -> Result<(), String> {
    let ModelReceiptInput {
        state,
        limits,
        job,
        elapsed_ns,
        progress_unreadable,
        attempts,
        receipt,
    } = input;
    add_optional_total(
        state.consolidation_declared_work_ms,
        Some(receipt.declared_work_ms),
    );
    *state.consolidation_observed_elapsed_ns = state
        .consolidation_observed_elapsed_ns
        .saturating_add(elapsed_ns);
    add_optional_total(
        state.consolidation_model_elapsed_ns,
        Some(receipt.observed_elapsed_ns),
    );
    let observation = job_observation(JobObservationInput {
        session: &mut *state.session,
        job,
        receipt: &receipt,
        effective_max_model_calls: limits.max_model_calls,
        operation_elapsed_ns: elapsed_ns,
        progress_attempts: Some(attempts),
    })?;
    let mut observation = observation;
    if progress_unreadable {
        observation.failure_code = Some("consolidation-progress-unreadable".to_owned());
        observation.failure_detail_digest = Some(super::runner::digest_text(
            b"cannot read content-free consolidation progress",
        ));
        *state.is_all_complete = false;
        *state.question_failure = Some("consolidation-progress-unreadable".to_owned());
        state
            .failure_code
            .get_or_insert_with(|| "consolidation-progress-unreadable".to_owned());
    }
    if let Some(code) =
        job_observation_failure(&observation, "model", "model-consolidation-incomplete")
    {
        *state.is_all_complete = false;
        state.question_failure.get_or_insert_with(|| code.clone());
        state.failure_code.get_or_insert(code);
    }
    merge_lifecycle(state.lifecycle, observation.lifecycle);
    state
        .commits
        .extend(observation.committed_proposals.iter().cloned());
    *state.consolidation = Some(observation);
    Ok(())
}

struct ModelFailureInput<'a, 'state> {
    state: &'a mut ModelJobState<'state>,
    before_revision: &'a str,
    limits: mneme_consolidation::JobLimits,
    job: mneme_consolidation::adapter::WorkspaceJob,
    elapsed_ns: u64,
    progress: Option<mneme_consolidation::runner::JobProgress>,
    progress_unreadable: bool,
    attempts: Vec<InvocationObservation>,
    error: mneme_consolidation::adapter::Failure,
}

fn model_job_failure(input: ModelFailureInput<'_, '_>) -> Result<(), String> {
    let ModelFailureInput {
        state,
        before_revision,
        limits,
        job,
        elapsed_ns,
        progress,
        progress_unreadable,
        attempts,
        error,
    } = input;
    *state.consolidation_observed_elapsed_ns = state
        .consolidation_observed_elapsed_ns
        .saturating_add(elapsed_ns);
    if let Some(progress) = progress.as_ref() {
        add_optional_total(
            state.consolidation_model_elapsed_ns,
            Some(progress.observed_elapsed_ns),
        );
        add_optional_total(
            state.consolidation_declared_work_ms,
            Some(progress.declared_work_ms),
        );
    } else {
        *state.consolidation_model_elapsed_ns = None;
        *state.consolidation_declared_work_ms = None;
    }
    *state.is_all_complete = false;
    let code = if progress_unreadable {
        "consolidation-progress-unreadable".to_owned()
    } else {
        failure_code_for(&error).to_owned()
    };
    state.failure_code.get_or_insert_with(|| code.clone());
    *state.question_failure = Some(code);
    state.session.refresh_head()?;
    let observed = lifecycle_observation(state.session)?;
    merge_lifecycle(state.lifecycle, observed);
    *state.consolidation = Some(job_failure_observation(JobFailureObservationInput {
        session: state.session,
        job: &job,
        error: &error,
        effective_max_model_calls: limits.max_model_calls,
        invocations: attempts,
        progress: progress.as_ref(),
        progress_unreadable,
        operation_elapsed_ns: elapsed_ns,
        before_revision,
    })?);
    Ok(())
}

struct DeterministicArmInput<'a, 'options> {
    fixture: &'a super::schema::Fixture,
    arm: Arm,
    options: &'a Options<'options>,
    commits: &'a mut Vec<ProposalCommitObservation>,
    lifecycle: &'a mut ProposalLifecycleObservation,
    consolidation_declared_work_ms: &'a mut Option<u64>,
    consolidation_observed_elapsed_ns: &'a mut u64,
    consolidation_model_elapsed_ns: &'a mut Option<u64>,
    is_all_complete: &'a mut bool,
    failure_code: &'a mut Option<String>,
    question: &'a super::schema::VisibleQuestion,
    session: &'a mut super::runner::QuestionWorkspace,
    before_revision: &'a str,
    consolidation: &'a mut Option<JobObservation>,
    question_failure: &'a mut Option<String>,
}

fn run_deterministic_arm(mut input: DeterministicArmInput<'_, '_>) -> Result<(), String> {
    let job = workspace_job(WorkspaceJobInput {
        fixture: input.fixture,
        question: input.question,
        session: &*input.session,
        arm: input.arm,
        reader_limits: input.options.reader_limits,
        limits: input.options.job_limits,
        extractor: None,
        extractor_configuration_digest: None,
    })?;
    let operation_started = super::measure::start();
    let operation =
        mneme_consolidation::adapter::consolidate_workspace(&mut input.session.workspace, &job);
    let elapsed_ns = super::measure::nanos(super::measure::since(operation_started));
    match operation {
        Ok(receipt) => deterministic_receipt(&mut input, &job, &receipt, elapsed_ns),
        Err(error) => deterministic_failure(&mut input, &job, &error, elapsed_ns),
    }
}

fn deterministic_receipt(
    input: &mut DeterministicArmInput<'_, '_>,
    job: &mneme_consolidation::adapter::WorkspaceJob,
    receipt: &mneme_consolidation::adapter::WorkspaceReceipt,
    elapsed_ns: u64,
) -> Result<(), String> {
    add_optional_total(
        input.consolidation_declared_work_ms,
        Some(receipt.declared_work_ms),
    );
    *input.consolidation_observed_elapsed_ns = input
        .consolidation_observed_elapsed_ns
        .saturating_add(elapsed_ns);
    add_optional_total(
        input.consolidation_model_elapsed_ns,
        Some(receipt.observed_elapsed_ns),
    );
    let observation = job_observation(JobObservationInput {
        session: &mut *input.session,
        job,
        receipt,
        effective_max_model_calls: job.limits.max_model_calls,
        operation_elapsed_ns: elapsed_ns,
        progress_attempts: None,
    })?;
    if let Some(code) =
        job_observation_failure(&observation, "deterministic", "consolidation-incomplete")
    {
        *input.is_all_complete = false;
        *input.question_failure = Some(code.clone());
        input.failure_code.get_or_insert(code);
    }
    merge_lifecycle(input.lifecycle, observation.lifecycle);
    input
        .commits
        .extend(observation.committed_proposals.iter().cloned());
    *input.consolidation = Some(observation);
    Ok(())
}

fn deterministic_failure(
    input: &mut DeterministicArmInput<'_, '_>,
    job: &mneme_consolidation::adapter::WorkspaceJob,
    error: &mneme_consolidation::adapter::Failure,
    elapsed_ns: u64,
) -> Result<(), String> {
    *input.consolidation_observed_elapsed_ns = input
        .consolidation_observed_elapsed_ns
        .saturating_add(elapsed_ns);
    *input.is_all_complete = false;
    *input.consolidation_declared_work_ms = None;
    let code = failure_code_for(error).to_owned();
    input.failure_code.get_or_insert_with(|| code.clone());
    *input.question_failure = Some(code);
    input.session.refresh_head()?;
    let observed = lifecycle_observation(input.session)?;
    merge_lifecycle(input.lifecycle, observed);
    *input.consolidation = Some(job_failure_observation(JobFailureObservationInput {
        session: input.session,
        job,
        error,
        effective_max_model_calls: job.limits.max_model_calls,
        invocations: Vec::new(),
        progress: None,
        progress_unreadable: false,
        operation_elapsed_ns: elapsed_ns,
        before_revision: input.before_revision,
    })?);
    Ok(())
}

fn job_observation_failure(
    observation: &JobObservation,
    expected_generation_mode: &str,
    incomplete_code: &str,
) -> Option<String> {
    let has_failure = observation.failure_code.is_some()
        || !matches!(observation.status.as_str(), "complete" | "partial")
        || observation.generation_mode != expected_generation_mode;
    if !has_failure {
        return None;
    }
    let code = if observation.generation_mode != expected_generation_mode {
        "consolidation-generation-mode-mismatch"
    } else {
        observation
            .failure_code
            .as_deref()
            .unwrap_or(incomplete_code)
    };
    Some(code.to_owned())
}

struct WorkspaceJobInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    session: &'a super::runner::QuestionWorkspace,
    arm: Arm,
    reader_limits: super::runner::Limits,
    limits: mneme_consolidation::JobLimits,
    extractor: Option<mneme_consolidation::ExtractorDescriptor>,
    extractor_configuration_digest: Option<&'a str>,
}

fn workspace_job(
    input: WorkspaceJobInput<'_>,
) -> Result<mneme_consolidation::adapter::WorkspaceJob, String> {
    let WorkspaceJobInput {
        fixture,
        question,
        session,
        arm,
        reader_limits,
        limits,
        extractor,
        extractor_configuration_digest,
    } = input;
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct RequestIdentity<'a> {
        experiment_id: &'a str,
        question_id: &'a str,
        arm: Arm,
        task_input_digest: String,
        extractor_configuration_digest: Option<&'a str>,
    }
    let identity = serde_json::to_vec(&RequestIdentity {
        experiment_id: &fixture.experiment_id,
        question_id: &question.id,
        arm,
        task_input_digest: fixture.task_input_digest()?,
        extractor_configuration_digest,
    })
    .map_err(|error| format!("cannot encode consolidation request identity: {error}"))?;
    let digest = super::runner::digest_text(&identity);
    let id = format!("consolidation-experiment-{}", &digest[7..]);
    let mut job = mneme_consolidation::adapter::WorkspaceJob::new(
        session.scope.clone(),
        mneme_memory::Access::Operator,
        mneme_consolidation::adapter::JobRequest {
            actor: "evaluation-consolidation",
            job_id: &id,
            idempotency_key: &digest,
            query: &question.query,
            at: mneme_core::Timestamp::from_nanos(question.valid_at_ns),
            recorded_at: mneme_core::Timestamp::from_nanos(question.known_by_ns),
        },
    );
    job.policy_version = CONSOLIDATION_POLICY.to_owned();
    job.extractor = extractor;
    job.limits = limits;
    job.recall = mneme_consolidation::adapter::RecallBounds {
        max_items: reader_limits.max_items,
        max_context_bytes: reader_limits.max_context_bytes,
        max_quote_bytes: reader_limits.max_quote_bytes,
        max_time_ms: reader_limits.recall_max_time_ms,
    };
    Ok(job)
}

struct JobObservationInput<'a> {
    session: &'a mut super::runner::QuestionWorkspace,
    job: &'a mneme_consolidation::adapter::WorkspaceJob,
    receipt: &'a mneme_consolidation::adapter::WorkspaceReceipt,
    effective_max_model_calls: u32,
    operation_elapsed_ns: u64,
    progress_attempts: Option<Vec<InvocationObservation>>,
}

fn job_observation(input: JobObservationInput<'_>) -> Result<JobObservation, String> {
    let JobObservationInput {
        session,
        job,
        receipt,
        effective_max_model_calls,
        operation_elapsed_ns,
        progress_attempts,
    } = input;
    session.refresh_head()?;
    let lifecycle = lifecycle_observation(session)?;
    let commits = committed_proposals(session, receipt);
    let (generation_mode, invocations) =
        generation_observations(session, receipt, progress_attempts);
    let status = job_status_name(receipt.status);
    let commit_set_digest = commit_digest(&commits)?;
    let skipped_inputs = receipt
        .skipped
        .iter()
        .map(|skipped| skipped_input_observation(session, skipped))
        .collect();
    let expected_generation_mode = if job.extractor.is_some() {
        "model"
    } else {
        "deterministic"
    };
    let failure_code = job_failure_code(
        status,
        generation_mode,
        expected_generation_mode,
        !receipt.skipped.is_empty(),
    );
    Ok(JobObservation {
        job_id: receipt.job_id.clone(),
        idempotency_key: job.idempotency_key.clone(),
        policy_version: job.policy_version.clone(),
        status: status.to_owned(),
        generation_mode: generation_mode.to_owned(),
        failure_code,
        failure_detail_digest: None,
        base_revision: Some(receipt.base_revision.to_hex()),
        revision: receipt.revision.to_hex(),
        eligibility_generation: session.generation,
        replayed: receipt.replayed,
        operation_elapsed_ns,
        declared_work_ms: Some(receipt.declared_work_ms),
        observed_elapsed_ns: Some(receipt.observed_elapsed_ns),
        effective_max_model_calls,
        invocations,
        observed_proposal_ids: commits
            .iter()
            .map(|commit| commit.proposal_id.clone())
            .collect(),
        committed_proposal_ids: commits
            .iter()
            .map(|commit| commit.proposal_id.clone())
            .collect(),
        committed_proposals: commits,
        commit_observation_status: "complete".to_owned(),
        skipped_inputs,
        lifecycle,
        commit_set_digest,
    })
}

fn committed_proposals(
    session: &mut super::runner::QuestionWorkspace,
    receipt: &mneme_consolidation::adapter::WorkspaceReceipt,
) -> Vec<ProposalCommitObservation> {
    receipt
        .committed
        .iter()
        .map(|commit| ProposalCommitObservation {
            proposal_id: commit.proposal_id.clone(),
            assertion_id: commit.assertion.to_hex(),
            assertion_revision: commit.assertion_revision.to_hex(),
            evidence_id: commit.evidence.to_hex(),
            evidence_revision: commit.evidence_revision.to_hex(),
            lifecycle: assertion_lifecycle_name(session, commit.assertion),
        })
        .collect()
}

fn generation_observations(
    session: &super::runner::QuestionWorkspace,
    receipt: &mneme_consolidation::adapter::WorkspaceReceipt,
    progress_attempts: Option<Vec<InvocationObservation>>,
) -> (&'static str, Vec<InvocationObservation>) {
    match &receipt.generation {
        mneme_consolidation::adapter::GenerationMode::Deterministic => {
            ("deterministic", Vec::new())
        }
        mneme_consolidation::adapter::GenerationMode::ModelUnavailable { .. } => {
            ("model-unavailable", Vec::new())
        }
        mneme_consolidation::adapter::GenerationMode::Model { attempts } => {
            let observations = attempts
                .iter()
                .map(|attempt| invocation_observation(attempt, session))
                .collect::<Vec<_>>();
            ("model", progress_attempts.unwrap_or(observations))
        }
    }
}

fn job_failure_code(
    status: &str,
    generation_mode: &str,
    expected_generation_mode: &str,
    has_skipped_inputs: bool,
) -> Option<String> {
    if !matches!(status, "complete" | "partial") {
        Some(format!("consolidation-{status}"))
    } else if generation_mode == "model-unavailable" {
        Some("model-extractor-unavailable".to_owned())
    } else if generation_mode != expected_generation_mode {
        Some("consolidation-generation-mode-mismatch".to_owned())
    } else if has_skipped_inputs {
        Some("consolidation-inputs-skipped".to_owned())
    } else {
        None
    }
}

fn skipped_input_observation(
    session: &super::runner::QuestionWorkspace,
    skipped: &mneme_consolidation::adapter::SkippedUnit,
) -> SkippedInputObservation {
    SkippedInputObservation {
        source_event_id: session
            .sources
            .get(&(skipped.key.record_id, skipped.key.revision_id))
            .map(|source| source.event_id.clone()),
        input_record_id: skipped.key.record_id.to_hex(),
        input_revision_id: skipped.key.revision_id.to_hex(),
        reason_digest: super::runner::digest_text(skipped.reason.as_bytes()),
    }
}

struct JobFailureObservationInput<'a> {
    session: &'a mut super::runner::QuestionWorkspace,
    job: &'a mneme_consolidation::adapter::WorkspaceJob,
    error: &'a mneme_consolidation::adapter::Failure,
    effective_max_model_calls: u32,
    invocations: Vec<InvocationObservation>,
    progress: Option<&'a mneme_consolidation::runner::JobProgress>,
    progress_unreadable: bool,
    operation_elapsed_ns: u64,
    before_revision: &'a str,
}

fn job_failure_observation(
    input: JobFailureObservationInput<'_>,
) -> Result<JobObservation, String> {
    let JobFailureObservationInput {
        session,
        job,
        error,
        effective_max_model_calls,
        invocations,
        progress,
        progress_unreadable,
        operation_elapsed_ns,
        before_revision,
    } = input;
    let lifecycle = lifecycle_observation(session)?;
    let commits = Vec::new();
    let (proposal_ids, committed_proposal_ids) = progress_proposal_ids(progress);
    let commit_set_digest = commit_digest(&commits)?;
    let is_unresolved_commit = progress_unreadable || has_prepared_model_attempt(progress);
    let commit_observation_status = if is_unresolved_commit {
        "unresolved"
    } else if committed_proposal_ids.is_empty() {
        "complete"
    } else {
        "partial"
    };
    let observed_elapsed_ns = failure_observed_elapsed_ns(progress, job, &invocations);
    Ok(JobObservation {
        job_id: job.job_id.clone(),
        idempotency_key: job.idempotency_key.clone(),
        policy_version: job.policy_version.clone(),
        status: progress
            .map_or("failed", |progress| job_status_name(progress.status))
            .to_owned(),
        generation_mode: if job.extractor.is_some() {
            "model"
        } else {
            "deterministic"
        }
        .to_owned(),
        failure_code: Some(failure_code_for(error).to_owned()),
        failure_detail_digest: Some(super::runner::digest_text(error.detail().as_bytes())),
        base_revision: Some(progress.map_or_else(
            || before_revision.to_owned(),
            |progress| progress.identity.input_revision.to_hex(),
        )),
        revision: session.revision.to_hex(),
        eligibility_generation: session.generation,
        replayed: false,
        operation_elapsed_ns,
        declared_work_ms: progress.map(|progress| progress.declared_work_ms),
        observed_elapsed_ns,
        effective_max_model_calls,
        invocations,
        observed_proposal_ids: proposal_ids,
        committed_proposal_ids,
        committed_proposals: commits,
        commit_observation_status: commit_observation_status.to_owned(),
        skipped_inputs: Vec::new(),
        lifecycle,
        commit_set_digest,
    })
}

fn progress_proposal_ids(
    progress: Option<&mneme_consolidation::runner::JobProgress>,
) -> (Vec<String>, Vec<String>) {
    let Some(progress) = progress else {
        return (Vec::new(), Vec::new());
    };
    let proposal_ids = progress.proposal_ids.iter().cloned().collect();
    let committed_ids = progress
        .model_attempts
        .iter()
        .filter(|attempt| {
            attempt.phase == mneme_consolidation::runner::ModelAttemptPhase::Committed
        })
        .flat_map(|attempt| attempt.proposal_ids.iter().cloned())
        .collect();
    (proposal_ids, committed_ids)
}

fn has_prepared_model_attempt(progress: Option<&mneme_consolidation::runner::JobProgress>) -> bool {
    progress.is_some_and(|progress| {
        progress.model_attempts.iter().any(|attempt| {
            attempt.phase == mneme_consolidation::runner::ModelAttemptPhase::Prepared
        })
    })
}

fn failure_observed_elapsed_ns(
    progress: Option<&mneme_consolidation::runner::JobProgress>,
    job: &mneme_consolidation::adapter::WorkspaceJob,
    invocations: &[InvocationObservation],
) -> Option<u64> {
    progress
        .map(|progress| progress.observed_elapsed_ns)
        .or_else(|| {
            if job.extractor.is_none() {
                Some(0)
            } else if !invocations.is_empty() {
                Some(invocations.iter().fold(0_u64, |sum, invocation| {
                    sum.saturating_add(invocation.elapsed_ns)
                }))
            } else {
                None
            }
        })
}

fn invocation_observation(
    attempt: &mneme_consolidation::adapter::InvocationReceipt,
    session: &super::runner::QuestionWorkspace,
) -> InvocationObservation {
    let source_event_id = session
        .sources
        .get(&(attempt.input.record_id, attempt.input.revision_id))
        .map(|source| source.event_id.clone());
    InvocationObservation {
        source_event_id,
        status: attempt.status.map_or_else(
            || "unresolved".to_owned(),
            |status| super::adapter::invocation_status_name(status).to_owned(),
        ),
        phase: "committed-receipt".to_owned(),
        input_digest: attempt.input_digest.clone(),
        input_bytes: attempt.input_bytes,
        configuration_digest: attempt.configuration_digest.clone(),
        observed_output_digest: attempt.observed_output_digest.clone(),
        output_bytes: attempt.output_bytes.map(super::measure::count),
        reserved_output_bytes: super::measure::count(attempt.reserved_output_bytes),
        reserved_wall_ms: attempt.reserved_wall_ms,
        elapsed_ns: attempt.elapsed_ns,
        usage: usage_observation(&attempt.usage),
        committed_proposal_count: 0,
    }
}

fn attempt_observation_from_progress(
    attempt: &mneme_consolidation::runner::ModelAttempt,
    session: &super::runner::QuestionWorkspace,
) -> InvocationObservation {
    let source_event_id = session
        .sources
        .get(&(attempt.input.record_id, attempt.input.revision_id))
        .map(|source| source.event_id.clone());
    let phase = match attempt.phase {
        mneme_consolidation::runner::ModelAttemptPhase::Reserved => "reserved",
        mneme_consolidation::runner::ModelAttemptPhase::Invoked => "invoked",
        mneme_consolidation::runner::ModelAttemptPhase::Prepared => "prepared",
        mneme_consolidation::runner::ModelAttemptPhase::Committed => "committed",
    };
    InvocationObservation {
        source_event_id,
        status: attempt.status.map_or_else(
            || "unresolved".to_owned(),
            |status| super::adapter::invocation_status_name(status).to_owned(),
        ),
        phase: phase.to_owned(),
        input_digest: attempt.input_digest.clone(),
        input_bytes: attempt.input_bytes,
        configuration_digest: attempt.configuration_digest.clone(),
        observed_output_digest: attempt.observed_output_digest.clone(),
        output_bytes: attempt.output_bytes,
        reserved_output_bytes: attempt.reserved_output_bytes,
        reserved_wall_ms: attempt.reserved_wall_ms,
        elapsed_ns: attempt.elapsed_ns,
        usage: usage_observation(&attempt.usage),
        committed_proposal_count: attempt.proposal_ids.len(),
    }
}

fn lifecycle_observation(
    session: &mut super::runner::QuestionWorkspace,
) -> Result<ProposalLifecycleObservation, String> {
    let view = mneme_memory::Engine::new(&mut session.workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|_| "cannot inspect isolated consolidation workspace".to_owned())?;
    let assertions = view
        .assertions()
        .map_err(|_| "cannot read isolated assertion lifecycle".to_owned())?;
    let mut result = ProposalLifecycleObservation::default();
    for assertion in assertions {
        match assertion.lifecycle {
            mneme_core::Lifecycle::Proposed => result.proposed = result.proposed.saturating_add(1),
            mneme_core::Lifecycle::Accepted => result.accepted = result.accepted.saturating_add(1),
            mneme_core::Lifecycle::Disputed => result.disputed = result.disputed.saturating_add(1),
            mneme_core::Lifecycle::Superseded => {
                result.superseded = result.superseded.saturating_add(1)
            }
            mneme_core::Lifecycle::Retracted => {
                result.retracted = result.retracted.saturating_add(1)
            }
        }
        match assertion.stance {
            mneme_memory::Stance::Affirm => {}
            mneme_memory::Stance::Deny => {
                result.denial_stance = result.denial_stance.saturating_add(1)
            }
            mneme_memory::Stance::Hypothesis => {
                result.hypothesis_stance = result.hypothesis_stance.saturating_add(1)
            }
        }
        match assertion.valid_time {
            mneme_core::ValidTime::Unknown => {
                result.unknown_valid_time = result.unknown_valid_time.saturating_add(1)
            }
            mneme_core::ValidTime::Bounded { .. } => {
                result.explicit_valid_time = result.explicit_valid_time.saturating_add(1)
            }
        }
        if assertion.record.payload.get("uncertainty").is_some() {
            result.uncertainty_annotations = result.uncertainty_annotations.saturating_add(1);
        }
    }
    Ok(result)
}

fn assertion_lifecycle_name(
    session: &mut super::runner::QuestionWorkspace,
    record_id: mneme_core::RecordId,
) -> String {
    let Ok(view) =
        mneme_memory::Engine::new(&mut session.workspace, mneme_memory::Access::Operator).view()
    else {
        return "unresolved".to_owned();
    };
    view.assertions()
        .ok()
        .and_then(|assertions| {
            assertions
                .into_iter()
                .find(|assertion| assertion.record_id() == record_id)
        })
        .map_or_else(
            || "unresolved".to_owned(),
            |assertion| lifecycle_name(assertion.lifecycle).to_owned(),
        )
}

fn lifecycle_name(lifecycle: mneme_core::Lifecycle) -> &'static str {
    match lifecycle {
        mneme_core::Lifecycle::Proposed => "proposed",
        mneme_core::Lifecycle::Accepted => "accepted",
        mneme_core::Lifecycle::Disputed => "disputed",
        mneme_core::Lifecycle::Superseded => "superseded",
        mneme_core::Lifecycle::Retracted => "retracted",
    }
}

fn merge_lifecycle(total: &mut ProposalLifecycleObservation, next: ProposalLifecycleObservation) {
    total.proposed = total.proposed.saturating_add(next.proposed);
    total.accepted = total.accepted.saturating_add(next.accepted);
    total.disputed = total.disputed.saturating_add(next.disputed);
    total.superseded = total.superseded.saturating_add(next.superseded);
    total.retracted = total.retracted.saturating_add(next.retracted);
    total.hypothesis_stance = total
        .hypothesis_stance
        .saturating_add(next.hypothesis_stance);
    total.denial_stance = total.denial_stance.saturating_add(next.denial_stance);
    total.explicit_valid_time = total
        .explicit_valid_time
        .saturating_add(next.explicit_valid_time);
    total.unknown_valid_time = total
        .unknown_valid_time
        .saturating_add(next.unknown_valid_time);
    total.uncertainty_annotations = total
        .uncertainty_annotations
        .saturating_add(next.uncertainty_annotations);
    total.acceptance_attempts = total
        .acceptance_attempts
        .saturating_add(next.acceptance_attempts);
}

fn lexical_observation(
    measurement: super::runner::QuestionMeasurement,
    retrieval_status: &str,
    answer_correct: Option<bool>,
    citations_valid: Option<bool>,
    elapsed_micros: u64,
) -> ReadingObservation {
    let status = measurement.call.observation.status.clone();
    let failure_code = (status != "complete").then(|| status_failure_code(&status).to_owned());
    let failure_detail_digest = measurement
        .call
        .observation
        .detail
        .as_deref()
        .filter(|_| status != "complete")
        .map(|detail| super::runner::digest_text(detail.as_bytes()));
    ReadingObservation {
        status,
        retrieval_status: retrieval_status.to_owned(),
        failure_code,
        failure_detail_digest,
        input_digest: measurement.call.observation.input_digest.clone(),
        output_digest: measurement.call.observation.observed_output_digest.clone(),
        input_bytes: super::measure::count(measurement.reader_input_bytes),
        context_bytes: measurement.context_text_bytes,
        context_serialized_bytes: super::measure::count(measurement.context_serialized_bytes),
        retrieval_omissions: measurement.retrieval_omissions,
        retrieval_truncated: measurement.retrieval_truncated,
        index_versions: measurement.index_versions,
        fusion_policies: measurement.fusion_policies,
        semantic_configuration_digest: measurement.semantic_configuration_digest,
        semantic: measurement.semantic,
        elapsed_micros,
        model_elapsed_micros: measurement.call.observation.elapsed_micros,
        usage: measurement.call.observation.usage.clone(),
        answer_present: measurement
            .call
            .answer
            .as_ref()
            .is_some_and(|answer| answer.value.is_some()),
        uncertainty_reported: measurement.call.uncertainty_reported,
        citation_count: measurement
            .call
            .answer
            .as_ref()
            .map(|answer| answer.citations.len()),
        citations_valid,
        answer_correct,
    }
}

fn report_answer_correct(reading: &crate::interpretation::MeasuredReading) -> bool {
    reading.scored && reading.stage.status == crate::interpretation::StageStatus::Passed
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingObservation {
    pub status: String,
    pub retrieval_status: String,
    pub failure_code: Option<String>,
    pub failure_detail_digest: Option<String>,
    pub input_digest: String,
    pub output_digest: Option<String>,
    pub input_bytes: u64,
    pub context_bytes: u64,
    pub context_serialized_bytes: u64,
    pub retrieval_omissions: usize,
    pub retrieval_truncated: bool,
    pub index_versions: Vec<String>,
    pub fusion_policies: Vec<String>,
    pub semantic_configuration_digest: Option<String>,
    pub semantic: Option<super::runner::SemanticObservation>,
    pub elapsed_micros: u64,
    pub model_elapsed_micros: u64,
    pub usage: super::adapter::UsageObservation,
    pub answer_present: bool,
    pub uncertainty_reported: bool,
    pub citation_count: Option<usize>,
    pub citations_valid: Option<bool>,
    pub answer_correct: Option<bool>,
}

/// Failure before a lexical reader result could be formed. The raw diagnostic
/// is reduced to a digest while retrieval and backend identities remain visible.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingFailureObservation {
    pub status: String,
    pub retrieval_status: String,
    pub failure_code: String,
    pub detail_digest: String,
    pub elapsed_micros: u64,
    pub retrieval_omissions: usize,
    pub retrieval_truncated: bool,
    pub index_versions: Vec<String>,
    pub fusion_policies: Vec<String>,
    pub semantic_configuration_digest: Option<String>,
    pub semantic: Option<super::runner::SemanticObservation>,
}

fn metrics_for(questions: &[QuestionObservation]) -> Metrics {
    let mut metrics = Metrics {
        question_count: questions.len(),
        scored_questions: 0,
        known_questions: 0,
        known_correct: 0,
        correct: 0,
        incorrect: 0,
        unknown_questions: 0,
        unknown_correct: 0,
        unscored_questions: 0,
        missing_questions: 0,
        invalid_citations: 0,
        reader_abstentions: 0,
        uncertainty_reports: 0,
    };
    for question in questions {
        if question.status != "complete" {
            if question.expected_label_kind != "unscored" {
                metrics.missing_questions = metrics.missing_questions.saturating_add(1);
            }
        } else if question.expected_label_kind == "unscored" {
            metrics.unscored_questions = metrics.unscored_questions.saturating_add(1);
        } else {
            metrics.scored_questions = metrics.scored_questions.saturating_add(1);
            match question.expected_label_kind.as_str() {
                "known" => metrics.known_questions = metrics.known_questions.saturating_add(1),
                "unknown" => {
                    metrics.unknown_questions = metrics.unknown_questions.saturating_add(1)
                }
                _ => {}
            }
            match question.answer_correct {
                Some(true) => {
                    metrics.correct = metrics.correct.saturating_add(1);
                    match question.expected_label_kind.as_str() {
                        "known" => metrics.known_correct = metrics.known_correct.saturating_add(1),
                        "unknown" => {
                            metrics.unknown_correct = metrics.unknown_correct.saturating_add(1)
                        }
                        _ => {}
                    }
                }
                Some(false) => metrics.incorrect = metrics.incorrect.saturating_add(1),
                None => metrics.missing_questions = metrics.missing_questions.saturating_add(1),
            }
        }
        if question.expected_label_kind != "unscored"
            && let Some(reader) = &question.reader
        {
            if reader.citations_valid == Some(false)
                && reader.citation_count.is_some_and(|count| count > 0)
            {
                metrics.invalid_citations = metrics.invalid_citations.saturating_add(1);
            }
            if !reader.answer_present {
                metrics.reader_abstentions = metrics.reader_abstentions.saturating_add(1);
            }
            if reader.uncertainty_reported {
                metrics.uncertainty_reports = metrics.uncertainty_reports.saturating_add(1);
            }
        }
    }
    metrics
}

fn identity(
    config: &mneme_recall::inference::InvocationConfig,
    limits: mneme_recall::inference::InvocationLimits,
) -> Identity {
    Identity {
        adapter_id: config.descriptor.adapter_id.clone(),
        adapter_version: config.descriptor.adapter_version.clone(),
        model_id: config.descriptor.model_id.clone(),
        model_revision: config.descriptor.model_revision.clone(),
        artifact_digest: config.descriptor.artifact_digest.clone(),
        tokenizer_id: config.descriptor.tokenizer_id.clone(),
        tokenizer_digest: config.descriptor.tokenizer_digest.clone(),
        prompt_template_digest: config.descriptor.prompt_template_digest.clone(),
        output_schema_digest: config.descriptor.output_schema_digest.clone(),
        settings_digest: config.descriptor.settings_digest.clone(),
        configuration_digest: config.invocation_digest(limits),
    }
}

fn extractor_identity(
    config: &mneme_recall::inference::InvocationConfig,
    limits: super::extractor::Limits,
    model: &mneme_consolidation::model_extractor::ModelExtractor,
) -> super::extractor::Identity {
    super::extractor::Identity {
        adapter_id: config.descriptor.adapter_id.clone(),
        adapter_version: config.descriptor.adapter_version.clone(),
        model_id: config.descriptor.model_id.clone(),
        model_revision: config.descriptor.model_revision.clone(),
        artifact_digest: config.descriptor.artifact_digest.clone(),
        tokenizer_id: config.descriptor.tokenizer_id.clone(),
        tokenizer_digest: config.descriptor.tokenizer_digest.clone(),
        prompt_template_digest: config.descriptor.prompt_template_digest.clone(),
        output_schema_digest: config.descriptor.output_schema_digest.clone(),
        settings_digest: config.descriptor.settings_digest.clone(),
        configuration_digest: config.invocation_digest(limits.invocation),
        extractor_revision: model.extractor_descriptor().revision.clone(),
    }
}

fn budget_observation(options: &Options<'_>) -> Budget {
    Budget {
        max_inputs: options.job_limits.max_inputs,
        max_proposals: options.job_limits.max_proposals,
        max_time_ms: options.job_limits.max_time_ms,
        max_model_calls_per_job: options.job_limits.max_model_calls,
        max_model_calls_per_experiment: options
            .extractor_limits
            .map(|limits| limits.max_model_calls),
        max_model_input_bytes: options
            .extractor_limits
            .map(|limits| limits.invocation.max_input_bytes),
        max_model_output_bytes: options
            .extractor_limits
            .map(|limits| limits.invocation.max_output_bytes),
        max_model_wall_time_ms: options
            .extractor_limits
            .map(|limits| limits.invocation.max_wall_time.as_millis()),
    }
}

fn recall_budget_observation(limits: super::runner::Limits) -> BudgetObservation {
    BudgetObservation {
        max_items: limits.max_items,
        max_context_bytes: limits.max_context_bytes,
        max_quote_bytes: limits.max_quote_bytes,
        max_input_bytes: limits.max_input_bytes,
        max_output_bytes: limits.max_output_bytes,
        max_wall_time_ms: limits.max_wall_time.as_millis(),
        recall_max_time_ms: limits.recall_max_time_ms,
    }
}

fn arm_configuration_digest(
    arm: Arm,
    reader_config: &mneme_recall::inference::InvocationConfig,
    options: &Options<'_>,
    model: Option<&mneme_consolidation::model_extractor::ModelExtractor>,
) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Config<'a> {
        arm: Arm,
        review_policy: &'static str,
        reader_configuration: String,
        reader_max_items: usize,
        reader_max_context_bytes: usize,
        reader_max_quote_bytes: usize,
        reader_max_input_bytes: usize,
        reader_max_output_bytes: usize,
        reader_max_wall_time_ms: u128,
        recall_max_time_ms: u128,
        job_limits: Budget,
        extractor_configuration: Option<String>,
        extractor_global_call_budget: Option<usize>,
        extractor: Option<ExtractorDeclaration<'a>>,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct ExtractorDeclaration<'a> {
        identity: &'a str,
        revision: &'a str,
        prompt_digest: &'a str,
    }
    let extractor_digest = options
        .extractor
        .zip(options.extractor_limits)
        .map(|(config, limits)| config.invocation_digest(limits.invocation));
    let extractor_descriptor = model.map(|model| {
        let descriptor = model.extractor_descriptor();
        ExtractorDeclaration {
            identity: &descriptor.identity,
            revision: &descriptor.revision,
            prompt_digest: &descriptor.prompt_digest,
        }
    });
    let bytes = serde_json::to_vec(&Config {
        arm,
        review_policy: REVIEW_POLICY,
        reader_configuration: reader_config.invocation_digest(options.reader_limits.invocation()),
        reader_max_items: options.reader_limits.max_items,
        reader_max_context_bytes: options.reader_limits.max_context_bytes,
        reader_max_quote_bytes: options.reader_limits.max_quote_bytes,
        reader_max_input_bytes: options.reader_limits.max_input_bytes,
        reader_max_output_bytes: options.reader_limits.max_output_bytes,
        reader_max_wall_time_ms: options.reader_limits.max_wall_time.as_millis(),
        recall_max_time_ms: options.reader_limits.recall_max_time_ms,
        job_limits: budget_observation(options),
        extractor_configuration: extractor_digest,
        extractor_global_call_budget: options
            .extractor_limits
            .map(|limits| limits.max_model_calls),
        extractor: extractor_descriptor,
    })
    .map_err(|error| format!("cannot encode experiment configuration identity: {error}"))?;
    Ok(super::runner::digest_text(&bytes))
}

fn workspace_source_digest(
    session: &mut super::runner::QuestionWorkspace,
) -> Result<String, String> {
    let view = mneme_memory::Engine::new(&mut session.workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|_| "cannot inspect time-visible source revisions".to_owned())?;
    let mut rows = Vec::with_capacity(session.sources.len());
    for (identity, source) in &session.sources {
        rows.push(visible_source_row(
            &view,
            session.workspace.root(),
            *identity,
            source,
            &session.events,
        )?);
    }
    require_visible_event_count(&session.events, rows.len())?;
    Ok(digest_joined(&rows))
}

fn visible_source_row(
    view: &mneme_memory::beliefs::View,
    root: &std::path::Path,
    identity: (mneme_core::RecordId, mneme_core::RevisionId),
    source: &crate::execution::SourceEntry,
    events: &std::collections::BTreeMap<String, crate::receipts::HistoryEvent>,
) -> Result<String, String> {
    let event = events
        .get(&source.event_id)
        .ok_or_else(|| "source event is outside the time-visible workspace".to_owned())?;
    let retained = retained_source(view, identity)?;
    let bytes = mneme_store::payload::read(root, retained.digest())
        .map_err(|_| "cannot verify time-visible source bytes".to_owned())?;
    let digest = verify_visible_bytes(source, event, &bytes)?;
    Ok(source_row(event, &digest))
}

fn retained_source(
    view: &mneme_memory::beliefs::View,
    identity: (mneme_core::RecordId, mneme_core::RevisionId),
) -> Result<mneme_core::RetainedSource, String> {
    let pinned = view
        .source_at(identity.0, identity.1)
        .map_err(|_| "time-visible source revision is missing".to_owned())?;
    match &pinned.content {
        mneme_core::SourceContent::Retained(retained) => Ok(retained.clone()),
        mneme_core::SourceContent::Unavailable { .. } => {
            Err("time-visible source bytes became unavailable".to_owned())
        }
    }
}

fn verify_visible_bytes(
    source: &crate::execution::SourceEntry,
    event: &crate::receipts::HistoryEvent,
    bytes: &[u8],
) -> Result<String, String> {
    let digest = format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    );
    if bytes != source.bytes.as_slice() || digest != event.source_digest {
        return Err("time-visible source bytes changed in the experiment workspace".to_owned());
    }
    Ok(digest)
}

fn source_row(event: &crate::receipts::HistoryEvent, digest: &str) -> String {
    format!(
        "{}:{}:{}:{}:{}",
        event.id,
        digest,
        event.time.recorded_at_ns,
        event
            .time
            .valid_from_ns
            .map_or_else(|| "open".to_owned(), |value| value.to_string()),
        event
            .time
            .valid_until_ns
            .map_or_else(|| "open".to_owned(), |value| value.to_string()),
    )
}

fn require_visible_event_count(
    events: &std::collections::BTreeMap<String, crate::receipts::HistoryEvent>,
    row_count: usize,
) -> Result<(), String> {
    if row_count != events.len() {
        return Err("visible event/source counts differ in the experiment workspace".to_owned());
    }
    Ok(())
}

fn digest_joined(rows: &[String]) -> String {
    super::runner::digest_text(rows.join("\n").as_bytes())
}

fn scoring_key_digest(
    fixture: &crate::reader::experiment::schema::Fixture,
) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Row<'a> {
        question_id: &'a str,
        claim_id: &'a str,
        entity_id: &'a str,
        predicate: &'a str,
        label: &'a crate::receipts::ExpectedLabel,
        evidence: Vec<Evidence<'a>>,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Evidence<'a> {
        event_id: &'a str,
        start: u64,
        end: u64,
        quote: Option<&'a str>,
    }
    let rows = fixture
        .private
        .expectations
        .iter()
        .map(|expected| Row {
            question_id: &expected.question_id,
            claim_id: &expected.claim_id,
            entity_id: &expected.entity_id,
            predicate: &expected.predicate,
            label: &expected.label,
            evidence: expected
                .evidence
                .iter()
                .map(|evidence| Evidence {
                    event_id: &evidence.span.event_id,
                    start: evidence.span.start,
                    end: evidence.span.end,
                    quote: evidence.quote.as_deref(),
                })
                .collect(),
        })
        .collect::<Vec<_>>();
    serde_json::to_vec(&rows)
        .map(|bytes| super::runner::digest_text(&bytes))
        .map_err(|error| format!("cannot encode private scoring-key identity: {error}"))
}

fn commit_digest(commits: &[ProposalCommitObservation]) -> Result<String, String> {
    let bytes = serde_json::to_vec(commits)
        .map_err(|error| format!("cannot encode proposal commit identities: {error}"))?;
    Ok(super::runner::digest_text(&bytes))
}

fn expected_label_kind(label: &crate::receipts::ExpectedLabel) -> String {
    match label {
        crate::receipts::ExpectedLabel::Known { .. } => "known",
        crate::receipts::ExpectedLabel::Unknown { .. } => "unknown",
        crate::receipts::ExpectedLabel::Unscored { .. } => "unscored",
    }
    .to_owned()
}

fn job_status_name(status: mneme_consolidation::JobStatus) -> &'static str {
    match status {
        mneme_consolidation::JobStatus::Running => "running",
        mneme_consolidation::JobStatus::Complete => "complete",
        mneme_consolidation::JobStatus::Partial => "partial",
        mneme_consolidation::JobStatus::Failed => "failed",
        mneme_consolidation::JobStatus::Timeout => "timeout",
        mneme_consolidation::JobStatus::Cancelled => "cancelled",
    }
}

fn failure_code_for(error: &mneme_consolidation::adapter::Failure) -> &'static str {
    match error {
        mneme_consolidation::adapter::Failure::Invalid(_) => "consolidation-invalid",
        mneme_consolidation::adapter::Failure::Recall(_) => "consolidation-recall-failed",
        mneme_consolidation::adapter::Failure::StaleBase => "consolidation-stale-base",
        mneme_consolidation::adapter::Failure::Memory(_) => "consolidation-memory-failed",
        mneme_consolidation::adapter::Failure::Store(_) => "consolidation-store-failed",
        mneme_consolidation::adapter::Failure::Busy(_) => "consolidation-job-busy",
    }
}

fn status_failure_code(status: &str) -> &'static str {
    match status {
        "timeout" | "timed-out" => "lexical-reader-timeout",
        "cancelled" | "canceled" => "lexical-reader-cancelled",
        "partial" => "lexical-reader-partial",
        "failed" | "unavailable" => "lexical-reader-failed",
        _ => "lexical-reader-incomplete",
    }
}

fn usage_observation(
    usage: &mneme_recall::inference::UsageTelemetry,
) -> super::adapter::UsageObservation {
    match usage {
        mneme_recall::inference::UsageTelemetry::Unavailable => super::adapter::UsageObservation {
            available: false,
            prompt_tokens: None,
            completion_tokens: None,
            total_tokens: None,
        },
        mneme_recall::inference::UsageTelemetry::Measured(usage) => {
            super::adapter::UsageObservation {
                available: true,
                prompt_tokens: usage.prompt_tokens,
                completion_tokens: usage.completion_tokens,
                total_tokens: usage.total_tokens,
            }
        }
    }
}

#[derive(Default)]
struct UsageAccumulator {
    calls: usize,
    all_available: bool,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

impl UsageAccumulator {
    fn add(&mut self, observation: &super::adapter::UsageObservation) {
        if self.calls == 0 {
            self.all_available = true;
            self.prompt_tokens = Some(0);
            self.completion_tokens = Some(0);
            self.total_tokens = Some(0);
        }
        self.calls = self.calls.saturating_add(1);
        self.all_available &= observation.available;
        self.prompt_tokens = sum_optional(self.prompt_tokens, observation.prompt_tokens);
        self.completion_tokens =
            sum_optional(self.completion_tokens, observation.completion_tokens);
        self.total_tokens = sum_optional(self.total_tokens, observation.total_tokens);
    }

    fn finish(self) -> super::adapter::UsageObservation {
        super::adapter::UsageObservation {
            available: self.calls > 0 && self.all_available,
            prompt_tokens: self.prompt_tokens,
            completion_tokens: self.completion_tokens,
            total_tokens: self.total_tokens,
        }
    }
}

fn sum_optional(total: Option<u64>, value: Option<u64>) -> Option<u64> {
    total
        .zip(value)
        .map(|(left, right)| left.saturating_add(right))
}

fn add_optional_total(total: &mut Option<u64>, value: Option<u64>) {
    *total = sum_optional(*total, value);
}

/// Saturate an experiment-local invocation count at the per-job u32 limit.
#[allow(unknown_lints, unchecked_narrowing)] // the range comparison proves the cast fits
fn saturating_u32_from_usize(value: usize) -> u32 {
    if let Ok(limit) = usize::try_from(u32::MAX)
        && value > limit
    {
        return u32::MAX;
    }
    value as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPTED_READER: &str = r#"
IFS= read -r request || true
printf '%s' '{"model":"fixture-reader","choices":[{"finish_reason":"stop","message":{"content":"{\"answer\":null,\"citations\":[],\"uncertainty\":\"insufficient evidence\"}"}}]}'
"#;

    fn fixture_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
    }

    fn config() -> mneme_recall::inference::InvocationConfig {
        mneme_recall::inference::InvocationConfig {
            descriptor: mneme_recall::inference::ModelDescriptor {
                adapter_id: "test-scripted-worker".to_owned(),
                adapter_version: "test-only-v1".to_owned(),
                model_id: "fixture-reader".to_owned(),
                model_revision: "scripted-contract-test".to_owned(),
                artifact_digest: super::super::runner::digest_text(b"fixture-reader-script"),
                tokenizer_id: "utf8-bytes-v1".to_owned(),
                tokenizer_digest: super::super::runner::digest_text(b"fixture-reader-tokenizer"),
                prompt_template_digest: super::super::adapter::prompt_template_digest(),
                output_schema_digest: super::super::adapter::output_schema_digest(),
                settings_digest: super::super::adapter::settings_digest(),
            },
            worker: mneme_recall::inference::WorkerCommand {
                executable: std::path::PathBuf::from("/bin/sh"),
                args: vec![
                    std::ffi::OsString::from("-c"),
                    std::ffi::OsString::from(SCRIPTED_READER),
                ],
            },
        }
    }

    #[test]
    fn partial_ranked_recall_is_measured_but_skipped_inputs_are_not() {
        assert_eq!(
            job_failure_code("partial", "deterministic", "deterministic", false),
            None
        );
        assert_eq!(
            job_failure_code("partial", "deterministic", "deterministic", true).as_deref(),
            Some("consolidation-inputs-skipped")
        );
        assert_eq!(
            job_failure_code("failed", "deterministic", "deterministic", false).as_deref(),
            Some("consolidation-failed")
        );
    }

    #[test]
    fn source_only_and_pending_deterministic_arms_share_time_cuts_and_budgets() {
        let root = fixture_root();
        let fixture_path = "evaluation/reader-experiment.json";
        let (fixture, fixture_file_digest) =
            crate::reader::experiment::schema::Fixture::load_with_digest(&root, fixture_path)
                .expect("existing correction/unknown/unscored fixture");
        let mut private_change = fixture.clone();
        private_change.private.expectations[0].label = crate::receipts::ExpectedLabel::Known {
            value: "private label mutation".to_owned(),
        };
        assert_eq!(
            fixture.task_input_digest().expect("visible input digest"),
            private_change
                .task_input_digest()
                .expect("private mutation does not affect visible digest")
        );
        assert_ne!(
            scoring_key_digest(&fixture).expect("original private score digest"),
            scoring_key_digest(&private_change).expect("changed private score digest")
        );

        let reader_limits = super::super::runner::Limits {
            max_wall_time: std::time::Duration::from_secs(2),
            recall_max_time_ms: 1_000,
            ..super::super::runner::Limits::default()
        };
        let options = Options {
            reader_limits,
            extractor: None,
            extractor_limits: None,
            job_limits: mneme_consolidation::JobLimits {
                max_inputs: 8,
                max_proposals: 16,
                max_time_ms: 10_000,
                max_model_calls: 0,
            },
        };
        let question = &fixture.visible.questions[0];
        let original_session =
            super::super::runner::QuestionWorkspace::open_for_consolidation(&fixture, question)
                .expect("time-cut source workspace");
        let changed_session = super::super::runner::QuestionWorkspace::open_for_consolidation(
            &private_change,
            &private_change.visible.questions[0],
        )
        .expect("same visible workspace with changed private score key");
        let original_job = workspace_job(WorkspaceJobInput {
            fixture: &fixture,
            question,
            session: &original_session,
            arm: Arm::Deterministic,
            reader_limits,
            limits: options.job_limits,
            extractor: None,
            extractor_configuration_digest: None,
        })
        .expect("production job request");
        let changed_job = workspace_job(WorkspaceJobInput {
            fixture: &private_change,
            question: &private_change.visible.questions[0],
            session: &changed_session,
            arm: Arm::Deterministic,
            reader_limits,
            limits: options.job_limits,
            extractor: None,
            extractor_configuration_digest: None,
        })
        .expect("production job request excludes gold labels");
        assert_eq!(original_job.idempotency_key, changed_job.idempotency_key);
        let report = run(
            &root,
            fixture_path,
            &config(),
            &options,
            &mneme_recall::inference::InvocationControl::new(),
        )
        .expect("controlled source-only and deterministic workspace arms");
        assert_eq!(
            report.task_input_digest,
            fixture.task_input_digest().expect("visible task digest")
        );
        assert_eq!(report.fixture_file_digest, fixture_file_digest);
        assert_eq!(
            report.scoring_key_digest,
            scoring_key_digest(&fixture).expect("private scoring key digest")
        );
        let source_only = report
            .arms
            .iter()
            .find(|arm| arm.arm == Arm::SourceOnlyLexical)
            .expect("source-only lexical arm");
        let deterministic = report
            .arms
            .iter()
            .find(|arm| arm.arm == Arm::Deterministic)
            .expect("deterministic consolidation arm");
        let model = report
            .arms
            .iter()
            .find(|arm| arm.arm == Arm::Model)
            .expect("explicit model arm");
        assert_eq!(source_only.status, "complete");
        assert_eq!(
            deterministic.status, "complete",
            "arm failure: {:?}",
            deterministic.failure_code
        );
        assert_eq!(source_only.questions.len(), deterministic.questions.len());
        assert_eq!(model.status, "unavailable");
        assert!(source_only.committed_proposals.is_empty());
        assert!(source_only.source_preservation.unchanged);
        assert!(deterministic.source_preservation.unchanged);
        assert!(model.source_preservation.unchanged);
        for ((source, consolidated), unavailable_model) in source_only
            .questions
            .iter()
            .zip(&deterministic.questions)
            .zip(&model.questions)
        {
            assert_eq!(
                source.visible_source_digest,
                consolidated.visible_source_digest
            );
            assert_eq!(
                source.visible_source_digest,
                unavailable_model.visible_source_digest
            );
            for reader in [source.reader.as_ref(), consolidated.reader.as_ref()]
                .into_iter()
                .flatten()
            {
                assert!(
                    reader.input_bytes
                        <= crate::reader::experiment::measure::count(reader_limits.max_input_bytes)
                );
                assert!(
                    reader.context_bytes
                        <= crate::reader::experiment::measure::count(
                            reader_limits.max_context_bytes
                        )
                );
            }
        }
        assert_eq!(
            report.lexical_limits,
            recall_budget_observation(reader_limits),
            "all conditions bind one lexical/retrieval budget"
        );
        assert!(deterministic.lifecycle.proposed > 0);
        assert_eq!(deterministic.lifecycle.accepted, 0);
        assert_eq!(deterministic.lifecycle.acceptance_attempts, 0);
        assert!(
            deterministic
                .committed_proposals
                .iter()
                .all(|proposal| proposal.lifecycle != "accepted")
        );
        for job in deterministic
            .questions
            .iter()
            .filter_map(|question| question.consolidation.as_ref())
        {
            assert_eq!(job.policy_version, CONSOLIDATION_POLICY);
            assert_eq!(
                job.status, "partial",
                "ranked recall remains non-exhaustive"
            );
            assert_eq!(job.commit_observation_status, "complete");
            assert_eq!(
                job.committed_proposal_ids.len(),
                job.committed_proposals.len()
            );
            assert!(job.skipped_inputs.is_empty());
            assert!(job.failure_code.is_none());
        }
        for (arm_count, sum_job_counts) in [
            (
                deterministic.lifecycle.disputed,
                deterministic
                    .questions
                    .iter()
                    .filter_map(|question| question.consolidation.as_ref())
                    .fold(0_usize, |total, job| {
                        total.saturating_add(job.lifecycle.disputed)
                    }),
            ),
            (
                deterministic.lifecycle.superseded,
                deterministic
                    .questions
                    .iter()
                    .filter_map(|question| question.consolidation.as_ref())
                    .fold(0_usize, |total, job| {
                        total.saturating_add(job.lifecycle.superseded)
                    }),
            ),
            (
                deterministic.lifecycle.uncertainty_annotations,
                deterministic
                    .questions
                    .iter()
                    .filter_map(|question| question.consolidation.as_ref())
                    .fold(0_usize, |total, job| {
                        total.saturating_add(job.lifecycle.uncertainty_annotations)
                    }),
            ),
        ] {
            assert_eq!(arm_count, sum_job_counts);
        }
        let deterministic_metrics = deterministic.metrics.as_ref().expect("complete score");
        assert_eq!(deterministic_metrics.known_questions, 3);
        assert_eq!(deterministic_metrics.known_correct, 0);
        assert_eq!(deterministic_metrics.unknown_questions, 1);
        assert_eq!(deterministic_metrics.unknown_correct, 1);
        assert_eq!(deterministic_metrics.unscored_questions, 1);
        assert_eq!(deterministic_metrics.uncertainty_reports, 4);
        let before_correction = deterministic
            .questions
            .iter()
            .find(|question| question.question_id == "storage-before-correction")
            .expect("pre-correction time cut");
        let after_correction = deterministic
            .questions
            .iter()
            .find(|question| question.question_id == "storage-after-correction")
            .expect("post-correction time cut");
        assert_eq!(before_correction.expected_label_kind, "known");
        assert_eq!(after_correction.expected_label_kind, "known");
        assert_eq!(before_correction.known_by_ns, 1_500);
        assert_eq!(after_correction.known_by_ns, 3_000);
        assert_eq!(before_correction.valid_at_ns, 1_500);
        assert_eq!(after_correction.valid_at_ns, 3_000);
        assert_ne!(
            before_correction.visible_source_digest,
            after_correction.visible_source_digest
        );
        assert_eq!(before_correction.answer_correct, Some(false));
        assert_eq!(after_correction.answer_correct, Some(false));
        assert!(
            report
                .missing_arms
                .iter()
                .any(|missing| missing.arm == Arm::Model)
        );
        let encoded = serde_json::to_string(&report).expect("content-free report encoding");
        assert!(!encoded.contains("PostgreSQL"));
        assert!(!encoded.contains("SQLite"));
        assert!(!encoded.contains("Friday"));
        assert!(!encoded.contains("private label mutation"));
        assert!(!encoded.contains("insufficient evidence"));
    }

    #[test]
    fn correction_answers_require_time_eligible_authored_evidence() {
        let root = fixture_root();
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment.json",
        )
        .expect("correction fixture");
        for (question_id, value, event_id, start, end, quote) in [
            (
                "storage-before-correction",
                "PostgreSQL",
                "event-storage-original",
                38,
                47,
                "PostgreSQL",
            ),
            (
                "storage-after-correction",
                "SQLite",
                "event-storage-correction",
                50,
                55,
                "SQLite",
            ),
        ] {
            let question = fixture
                .visible
                .questions
                .iter()
                .find(|question| question.id == question_id)
                .expect("correction question");
            let expected = super::super::runner::expectation_for(&fixture, question_id)
                .expect("private score only after reader answer");
            let history = super::super::schema::scoring_history(&fixture, question)
                .expect("time-cut scoring history");
            assert!(history.events.iter().any(|event| event.id == event_id));
            let answer = crate::interpretation::ReaderAnswer {
                claim_id: expected.claim_id.clone(),
                value: Some(value.to_owned()),
                citations: vec![crate::interpretation::EvidenceCitation {
                    claim_id: expected.claim_id.clone(),
                    event_id: event_id.to_owned(),
                    start,
                    end,
                    quote: quote.to_owned(),
                }],
            };
            let result = crate::interpretation::evaluate_reader_answer(&history, &answer)
                .expect("score exact time-eligible answer");
            assert!(report_answer_correct(&result.reading));
            assert!(result.reading.citations_valid);
        }

        let question = fixture
            .visible
            .questions
            .iter()
            .find(|question| question.id == "storage-after-correction")
            .expect("post-correction question");
        let expected = super::super::runner::expectation_for(&fixture, &question.id)
            .expect("post-correction private score");
        let history = super::super::schema::scoring_history(&fixture, question)
            .expect("post-correction history");
        let stale_source_answer = crate::interpretation::ReaderAnswer {
            claim_id: expected.claim_id.clone(),
            value: Some("SQLite".to_owned()),
            citations: vec![crate::interpretation::EvidenceCitation {
                claim_id: expected.claim_id.clone(),
                event_id: "event-storage-original".to_owned(),
                start: 38,
                end: 47,
                quote: "PostgreSQL".to_owned(),
            }],
        };
        let result = crate::interpretation::evaluate_reader_answer(&history, &stale_source_answer)
            .expect("score exact but superseded evidence");
        assert!(result.reading.answer_correct);
        assert!(!result.reading.citations_valid);
        assert!(!report_answer_correct(&result.reading));
    }

    #[test]
    fn invalid_citation_and_missing_citation_counts_stay_distinct() {
        fn question(
            label: &str,
            answer_present: bool,
            citation_count: Option<usize>,
            citations_valid: Option<bool>,
            answer_correct: Option<bool>,
        ) -> QuestionObservation {
            QuestionObservation {
                question_id: label.to_owned(),
                known_by_ns: 0,
                valid_at_ns: 0,
                status: "complete".to_owned(),
                failure_code: None,
                full_elapsed_micros: 0,
                visible_source_digest: String::new(),
                workspace_revision_before: String::new(),
                workspace_revision_after: String::new(),
                eligibility_generation_before: 0,
                eligibility_generation_after: 0,
                consolidation: None,
                reader: Some(ReadingObservation {
                    status: "complete".to_owned(),
                    retrieval_status: "used".to_owned(),
                    failure_code: None,
                    failure_detail_digest: None,
                    input_digest: String::new(),
                    output_digest: None,
                    input_bytes: 0,
                    context_bytes: 0,
                    context_serialized_bytes: 0,
                    retrieval_omissions: 0,
                    retrieval_truncated: false,
                    index_versions: Vec::new(),
                    fusion_policies: Vec::new(),
                    semantic_configuration_digest: None,
                    semantic: None,
                    elapsed_micros: 0,
                    model_elapsed_micros: 0,
                    usage: crate::reader::experiment::adapter::UsageObservation {
                        available: false,
                        prompt_tokens: None,
                        completion_tokens: None,
                        total_tokens: None,
                    },
                    answer_present,
                    uncertainty_reported: false,
                    citation_count,
                    citations_valid,
                    answer_correct,
                }),
                reader_failure: None,
                expected_label_kind: label.to_owned(),
                verdict: "incorrect".to_owned(),
                answer_correct,
            }
        }

        let rows = [
            question("unknown", false, Some(1), Some(false), Some(false)),
            question("known", true, Some(0), Some(false), Some(false)),
            question("unscored", false, Some(1), Some(false), None),
        ];
        let metrics = metrics_for(&rows);
        assert_eq!(metrics.invalid_citations, 1);
        assert_eq!(metrics.incorrect, 2);
        assert_eq!(metrics.unscored_questions, 1);
    }
}
