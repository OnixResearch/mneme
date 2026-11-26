//! Independently callable reader experiment runner over production recall.

use serde::Serialize;

const CONTEXT_BUILDER: &str = "mneme-reader-context/v1";
const TOKENIZER: &str = "utf8-bytes-v1";
const SCORING_PROTOCOL: &str = "answer+exact-source-citation/v1";
const PERMITTED_TOOL: &str = "recall";
const READER_ACTOR: &str = "evaluation-reader";
const REQUIRED_BASELINES: [crate::comparisons::BaselineFamily; 4] = [
    crate::comparisons::BaselineFamily::NoMemory,
    crate::comparisons::BaselineFamily::LexicalRawEpisode,
    crate::comparisons::BaselineFamily::Vector,
    crate::comparisons::BaselineFamily::Semantic,
];

/// A controlled reader condition over one identical natural-language task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    NoMemory,
    Lexical,
    Trigram,
    Semantic,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::NoMemory => "no-memory",
            Mode::Lexical => "lexical-memory",
            Mode::Trigram => "lexical-trigram-memory",
            Mode::Semantic => "semantic-memory",
        }
    }

    fn family(self) -> crate::comparisons::BaselineFamily {
        match self {
            Mode::NoMemory => crate::comparisons::BaselineFamily::NoMemory,
            Mode::Lexical => crate::comparisons::BaselineFamily::LexicalRawEpisode,
            Mode::Trigram => crate::comparisons::BaselineFamily::Vector,
            Mode::Semantic => crate::comparisons::BaselineFamily::Semantic,
        }
    }
}

/// Explicit finite bounds for every reader and recall request.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub max_items: usize,
    pub max_context_bytes: usize,
    pub max_quote_bytes: usize,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
    pub max_wall_time: std::time::Duration,
    pub recall_max_time_ms: u128,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_items: 8,
            max_context_bytes: 4_096,
            max_quote_bytes: 1_024,
            max_input_bytes: mneme_recall::inference::MAX_INVOCATION_INPUT_BYTES,
            max_output_bytes: 16_384,
            max_wall_time: std::time::Duration::from_secs(60),
            recall_max_time_ms: 500,
        }
    }
}

impl Limits {
    pub(super) fn validate(self) -> Result<(), String> {
        if self.max_items == 0
            || self.max_context_bytes == 0
            || self.max_quote_bytes == 0
            || self.max_input_bytes == 0
            || self.max_input_bytes > mneme_recall::inference::MAX_INVOCATION_INPUT_BYTES
            || self.max_output_bytes == 0
            || self.max_output_bytes > mneme_recall::inference::MAX_INVOCATION_OUTPUT_BYTES
            || self.max_wall_time.is_zero()
            || self.max_wall_time > mneme_recall::inference::MAX_INVOCATION_WALL_TIME
            || self.recall_max_time_ms == 0
        {
            return Err(
                "reader experiment limits must be positive and within inference bounds".to_owned(),
            );
        }
        Ok(())
    }

    pub(super) fn invocation(self) -> mneme_recall::inference::InvocationLimits {
        mneme_recall::inference::InvocationLimits {
            max_input_bytes: self.max_input_bytes,
            max_output_bytes: self.max_output_bytes,
            max_wall_time: self.max_wall_time,
        }
    }

    fn aggregate_time_ms(self, questions: usize) -> u128 {
        let reader_ms = self.max_wall_time.as_millis();
        reader_ms
            .saturating_add(self.recall_max_time_ms)
            .saturating_mul(questions.max(1) as u128)
    }
}

/// Optional semantic backend config supplied by the operator, never by a fixture.
pub struct Options<'a> {
    pub limits: Limits,
    pub semantic: Option<&'a mneme_recall::SemanticRequest>,
}

/// Safe model identity; worker executable/arguments are deliberately omitted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelIdentity {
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

impl ModelIdentity {
    fn from_config(
        config: &mneme_recall::inference::InvocationConfig,
        limits: mneme_recall::inference::InvocationLimits,
    ) -> Self {
        ModelIdentity {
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
}

/// One question's content-free measured output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionObservation {
    pub question_id: String,
    pub status: String,
    pub verdict: String,
    pub retrieval_status: String,
    pub input_digest: Option<String>,
    pub observed_output_digest: Option<String>,
    pub reader_input_bytes: Option<usize>,
    pub context_text_bytes: u64,
    pub context_serialized_bytes: usize,
    pub retrieval_omissions: usize,
    pub retrieval_truncated: bool,
    pub answer_present: Option<bool>,
    pub uncertainty_reported: Option<bool>,
    pub citation_count: Option<usize>,
    pub citations_valid: Option<bool>,
    pub answer_correct: Option<bool>,
    pub unsupported_answer: Option<bool>,
    pub workspace_revision: String,
    pub eligibility_generation: u64,
    pub invocation: Option<crate::reader::experiment::adapter::InvocationObservation>,
    pub semantic: Option<SemanticObservation>,
    pub semantic_configuration_digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Content-free copy of the semantic recall backend's cost evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticObservation {
    pub model_id: String,
    pub configuration_digest: String,
    pub cache_hit: bool,
    pub document_build: Option<SemanticInvocationObservation>,
    pub query: Option<SemanticInvocationObservation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SemanticInvocationObservation {
    pub invocation_count: u64,
    pub input_digests: Vec<String>,
    pub elapsed_micros: u64,
    pub usage: crate::reader::experiment::adapter::UsageObservation,
}

/// One arm's report. Incomplete runs have no baseline metrics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmReport {
    pub mode: Mode,
    pub status: String,
    pub reason: Option<String>,
    pub manifest: Option<crate::runmanifest::RunManifest>,
    pub metrics: Option<crate::comparisons::BaselineMetrics>,
    pub reader_input_bytes: u64,
    pub reader_elapsed_micros: u64,
    pub context_serialized_bytes: u64,
    pub reader_usage: crate::reader::experiment::adapter::UsageObservation,
    pub unsupported_answers: usize,
    pub invalid_citations: usize,
    pub index_versions: Vec<String>,
    pub fusion_policies: Vec<String>,
    pub semantic: Vec<SemanticObservation>,
    pub questions: Vec<QuestionObservation>,
}

/// Complete visible/private experiment report with controlled comparison groups.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub experiment_id: String,
    pub split: crate::reader::experiment::schema::Split,
    pub seed: u64,
    pub run_kind: crate::runmanifest::RunKind,
    pub task_input_digest: String,
    pub authorized_corpus_digest: String,
    pub fixture_file_digest: String,
    pub scoring_key_digest: String,
    pub reader: ModelIdentity,
    pub arms: Vec<ArmReport>,
    pub oracle: Vec<QuestionObservation>,
    pub oracle_reader_accuracy: usize,
    pub oracle_scored_questions: usize,
    pub comparison: crate::comparisons::BaselineComparison,
    pub missing_baselines: Vec<MissingBaseline>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingBaseline {
    pub family: String,
    pub reason: String,
}

struct RunSetup {
    fixture: crate::reader::experiment::schema::Fixture,
    fixture_file_digest: String,
    fixture_digest: String,
    task_input_digest: String,
    corpus_digest: String,
    scoring_key_digest: String,
    reader_identity: ModelIdentity,
    limits: Limits,
}

fn prepare_run(
    root: &std::path::Path,
    fixture_file: &str,
    config: &mneme_recall::inference::InvocationConfig,
    options: &Options<'_>,
) -> Result<RunSetup, String> {
    options.limits.validate()?;
    validate_config(config, options.limits.invocation())?;
    if let Some(semantic) = options.semantic {
        semantic.validate()?;
    }
    let mut limits = options.limits;
    if let Some(semantic) = options.semantic {
        limits.recall_max_time_ms = limits
            .recall_max_time_ms
            .max(semantic.limits.max_wall_time.as_millis());
    }
    let (fixture, fixture_file_digest) =
        crate::reader::experiment::schema::Fixture::load_with_digest(root, fixture_file)?;
    let fixture_digest = fixture_manifest_digest(root)?;
    let task_input_digest = fixture.task_input_digest()?;
    let corpus_digest = fixture.authorized_corpus_digest();
    let scoring_key_digest = fixture.scoring_key_digest()?;
    let reader_identity = ModelIdentity::from_config(config, limits.invocation());
    Ok(RunSetup {
        fixture,
        fixture_file_digest,
        fixture_digest,
        task_input_digest,
        corpus_digest,
        scoring_key_digest,
        reader_identity,
        limits,
    })
}

struct OracleOutcome {
    observation: QuestionObservation,
    score: OracleScore,
    is_correct: bool,
}

struct OracleScore {
    reading: Option<crate::interpretation::MeasuredReading>,
    has_answer: bool,
}

struct OracleInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    config: &'a mneme_recall::inference::InvocationConfig,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    private: &'a crate::reader::experiment::schema::QuestionExpectation,
    score_history: &'a crate::receipts::SyntheticHistory,
    session: &'a QuestionWorkspace,
    limits: Limits,
    control: &'a mneme_recall::inference::InvocationControl,
}

fn evaluate_oracle(input: OracleInput<'_>) -> Result<OracleOutcome, String> {
    let OracleInput {
        fixture,
        config,
        question,
        private,
        score_history,
        session,
        limits,
        control,
    } = input;
    let context = oracle_context(fixture, session, question, limits)?;
    let reader_input = crate::reader::experiment::adapter::input_bytes(
        &config.descriptor.model_id,
        question,
        &context.sources,
    )?;
    let reader_input_bytes = reader_input.len();
    let call = crate::reader::experiment::adapter::invoke(
        crate::reader::experiment::adapter::InvokeInput {
            config,
            input: reader_input,
            limits: limits.invocation(),
            control,
            claim_id: &private.claim_id,
            context: &context.sources,
            max_quote_bytes: limits.max_quote_bytes,
        },
    );
    let evaluation = call
        .answer
        .as_ref()
        .map(|answer| crate::interpretation::evaluate_reader_answer(score_history, answer))
        .transpose()?;
    let has_answer = call.answer.is_some();
    let reading = evaluation.map(|evaluation| evaluation.reading);
    let is_correct = reading
        .as_ref()
        .is_some_and(|reading| reading.stage.status == crate::interpretation::StageStatus::Passed);
    let observation = oracle_observation(OracleObservationInput {
        question,
        private,
        session,
        call: &call,
        input_bytes: reader_input_bytes,
        sources: &context.sources,
        omissions: context.omissions,
        truncated: context.truncated,
        score: reading.clone(),
        is_correct,
    })?;
    Ok(OracleOutcome {
        observation,
        score: OracleScore {
            reading,
            has_answer,
        },
        is_correct,
    })
}

struct OracleObservationInput<'a, 'context> {
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    private: &'a crate::reader::experiment::schema::QuestionExpectation,
    session: &'a QuestionWorkspace,
    call: &'a crate::reader::experiment::adapter::Call,
    input_bytes: usize,
    sources: &'a [crate::reader::experiment::adapter::ContextSource<'context>],
    omissions: usize,
    truncated: bool,
    score: Option<crate::interpretation::MeasuredReading>,
    is_correct: bool,
}

fn oracle_observation(
    input: OracleObservationInput<'_, '_>,
) -> Result<QuestionObservation, String> {
    let OracleObservationInput {
        question,
        private,
        session,
        call,
        input_bytes,
        sources,
        omissions,
        truncated,
        score,
        is_correct,
    } = input;
    Ok(observation_for_call(ObservationInput {
        question_id: &question.id,
        call,
        input_bytes,
        context_text_bytes: context_bytes(sources),
        context_serialized_bytes: crate::reader::experiment::adapter::serialized_context_bytes(
            sources,
        )?,
        retrieval_omissions: omissions,
        retrieval_truncated: truncated,
        status: call.observation.status.as_str(),
        retrieval_status: "not-applicable",
        revision: session.revision.to_hex(),
        generation: session.generation,
        score,
        semantic: None,
        semantic_configuration_digest: None,
        unscored: matches!(
            &private.label,
            crate::receipts::ExpectedLabel::Unscored { .. }
        ),
        verdict: Some(if call.observation.status != "complete" {
            "incomplete"
        } else if is_correct {
            "correct"
        } else {
            "reading-failure"
        }),
    }))
}

struct QuestionExecutionInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    config: &'a mneme_recall::inference::InvocationConfig,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    limits: Limits,
    control: &'a mneme_recall::inference::InvocationControl,
    accumulators: &'a mut [ArmAccumulator],
    oracle_rows: &'a mut Vec<QuestionObservation>,
    oracle_correct: &'a mut usize,
}

fn execute_question(input: QuestionExecutionInput<'_>) -> Result<(), String> {
    let QuestionExecutionInput {
        fixture,
        config,
        semantic,
        question,
        limits,
        control,
        accumulators,
        oracle_rows,
        oracle_correct,
    } = input;
    let mut session = QuestionWorkspace::open(fixture, question)?;
    let score_history = crate::reader::experiment::schema::scoring_history(fixture, question)?;
    let private = expectation_for(fixture, &question.id)?;
    let oracle = evaluate_oracle(OracleInput {
        fixture,
        config,
        question,
        private,
        score_history: &score_history,
        session: &session,
        limits,
        control,
    })?;
    if oracle.is_correct {
        *oracle_correct = (*oracle_correct).saturating_add(1);
    }
    oracle_rows.push(oracle.observation);
    for accumulator in accumulators {
        execute_arm(ArmQuestionInput {
            config,
            semantic,
            question,
            private,
            score_history: &score_history,
            session: &mut session,
            oracle: &oracle.score,
            limits,
            control,
            accumulator,
        })?;
    }
    Ok(())
}

struct ArmQuestionInput<'a> {
    config: &'a mneme_recall::inference::InvocationConfig,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    private: &'a crate::reader::experiment::schema::QuestionExpectation,
    score_history: &'a crate::receipts::SyntheticHistory,
    session: &'a mut QuestionWorkspace,
    oracle: &'a OracleScore,
    limits: Limits,
    control: &'a mneme_recall::inference::InvocationControl,
    accumulator: &'a mut ArmAccumulator,
}

fn execute_arm(input: ArmQuestionInput<'_>) -> Result<(), String> {
    let ArmQuestionInput {
        config,
        semantic,
        question,
        private,
        score_history,
        session,
        oracle,
        limits,
        control,
        accumulator,
    } = input;
    let result = match accumulator.mode {
        Mode::NoMemory => {
            run_no_memory_question(config, question, &private.claim_id, limits, control)
        }
        Mode::Lexical | Mode::Trigram => run_memory_question(MemoryQuestionInput {
            config,
            question,
            claim_id: &private.claim_id,
            session,
            mode: accumulator.mode,
            semantic: None,
            limits,
            control,
        }),
        Mode::Semantic => match semantic {
            Some(semantic) => run_memory_question(MemoryQuestionInput {
                config,
                question,
                claim_id: &private.claim_id,
                session,
                mode: Mode::Semantic,
                semantic: Some(semantic),
                limits,
                control,
            }),
            None => Err(Box::new(QuestionFailure {
                status: "unavailable".to_owned(),
                retrieval_status: "unavailable".to_owned(),
                detail: "no semantic backend is configured".to_owned(),
                elapsed_ms: 0,
                ..QuestionFailure::default()
            })),
        },
    };
    match result {
        Ok(measurement) => record_measurement(
            MeasurementRecordInput {
                question,
                private,
                score_history,
                session,
                oracle,
                mode: accumulator.mode,
                limits,
                measurement,
            },
            accumulator,
        ),
        Err(failure) => {
            accumulator.fail(
                question,
                session.revision.to_hex(),
                session.generation,
                *failure,
            );
            Ok(())
        }
    }
}

struct MeasurementRecordInput<'a> {
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    private: &'a crate::reader::experiment::schema::QuestionExpectation,
    score_history: &'a crate::receipts::SyntheticHistory,
    session: &'a QuestionWorkspace,
    oracle: &'a OracleScore,
    mode: Mode,
    limits: Limits,
    measurement: QuestionMeasurement,
}

fn record_measurement(
    input: MeasurementRecordInput<'_>,
    accumulator: &mut ArmAccumulator,
) -> Result<(), String> {
    let (record, measurement) = measurement_record(input)?;
    accumulator.record(record, measurement.elapsed_ms);
    accumulate_measurement(accumulator, measurement);
    Ok(())
}

fn measurement_record(
    input: MeasurementRecordInput<'_>,
) -> Result<(QuestionObservation, QuestionMeasurement), String> {
    let MeasurementRecordInput {
        question,
        private,
        score_history,
        session,
        oracle,
        mode,
        limits,
        measurement,
    } = input;
    let answer_eval = measurement
        .call
        .answer
        .as_ref()
        .map(|answer| crate::interpretation::evaluate_reader_answer(score_history, answer))
        .transpose()?;
    let retrieval_eval = crate::interpretation::evaluate_reader_retrieval(
        score_history,
        &measurement.retrieval_citations,
        Some(crate::reader::experiment::measure::count(
            limits.max_context_bytes,
        )),
    )?;
    let verdict = score_verdict(ScoreVerdictInput {
        mode,
        label: &private.label,
        answer: answer_eval.as_ref().map(|evaluation| &evaluation.reading),
        retrieval: &retrieval_eval,
        oracle: if oracle.has_answer {
            oracle.reading.as_ref()
        } else {
            None
        },
        call_status: measurement.call.observation.status.as_str(),
    });
    let record = observation_for_call(ObservationInput {
        question_id: &question.id,
        call: &measurement.call,
        input_bytes: measurement.reader_input_bytes,
        context_text_bytes: measurement.context_text_bytes,
        context_serialized_bytes: measurement.context_serialized_bytes,
        retrieval_omissions: measurement.retrieval_omissions,
        retrieval_truncated: measurement.retrieval_truncated,
        status: measurement.call.observation.status.as_str(),
        retrieval_status: if mode == Mode::NoMemory {
            "not-applicable"
        } else {
            retrieval_eval.stage.status.name()
        },
        revision: session.revision.to_hex(),
        generation: session.generation,
        score: answer_eval.map(|evaluation| evaluation.reading),
        semantic: measurement.semantic.clone(),
        semantic_configuration_digest: measurement.semantic_configuration_digest.clone(),
        unscored: matches!(
            &private.label,
            crate::receipts::ExpectedLabel::Unscored { .. }
        ),
        verdict: Some(verdict),
    });
    Ok((record, measurement))
}

fn accumulate_measurement(accumulator: &mut ArmAccumulator, measurement: QuestionMeasurement) {
    accumulator.reader_input_bytes =
        accumulator
            .reader_input_bytes
            .saturating_add(crate::reader::experiment::measure::count(
                measurement.reader_input_bytes,
            ));
    accumulator.context_bytes = accumulator
        .context_bytes
        .saturating_add(measurement.context_text_bytes);
    accumulator.context_serialized_bytes = accumulator.context_serialized_bytes.saturating_add(
        crate::reader::experiment::measure::count(measurement.context_serialized_bytes),
    );
    accumulator
        .index_versions
        .extend(measurement.index_versions.iter().cloned());
    accumulator
        .fusion_policies
        .extend(measurement.fusion_policies.iter().cloned());
    accumulator.reader_elapsed_micros = accumulator
        .reader_elapsed_micros
        .saturating_add(measurement.reader_elapsed_micros);
    accumulator.usage.add(&measurement.call.observation.usage);
    if let Some(semantic) = measurement.semantic {
        accumulator.semantic.push(semantic);
    }
}

/// Run no-memory, lexical, trigram, and (when configured) semantic-memory arms.
/// The reader and oracle replay use exactly one visible question/context wire
/// contract; private expected values are only joined after each invocation.
pub fn run(
    root: &std::path::Path,
    fixture_file: &str,
    config: &mneme_recall::inference::InvocationConfig,
    options: &Options<'_>,
    control: &mneme_recall::inference::InvocationControl,
) -> Result<Report, String> {
    let RunSetup {
        fixture,
        fixture_file_digest,
        fixture_digest,
        task_input_digest,
        corpus_digest,
        scoring_key_digest,
        reader_identity,
        limits,
    } = prepare_run(root, fixture_file, config, options)?;
    let mut accumulators = vec![
        ArmAccumulator::new(Mode::NoMemory),
        ArmAccumulator::new(Mode::Lexical),
        ArmAccumulator::new(Mode::Trigram),
        ArmAccumulator::new(Mode::Semantic),
    ];
    let mut oracle_rows = Vec::with_capacity(fixture.visible.questions.len());
    let mut oracle_correct = 0_usize;
    for question in &fixture.visible.questions {
        execute_question(QuestionExecutionInput {
            fixture: &fixture,
            config,
            semantic: options.semantic,
            question,
            limits,
            control,
            accumulators: &mut accumulators,
            oracle_rows: &mut oracle_rows,
            oracle_correct: &mut oracle_correct,
        })?;
    }

    build_report(ReportInput {
        setup: RunSetup {
            fixture,
            fixture_file_digest,
            fixture_digest,
            task_input_digest,
            corpus_digest,
            scoring_key_digest,
            reader_identity,
            limits,
        },
        config,
        semantic: options.semantic,
        accumulators,
        oracle_rows,
        oracle_correct,
    })
}

struct ArmOutputs {
    arms: Vec<ArmReport>,
    baseline_runs: Vec<crate::comparisons::BaselineRun>,
    missing_baselines: Vec<MissingBaseline>,
}

struct FinishArmInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    fixture_digest: &'a str,
    task_input_digest: &'a str,
    corpus_digest: &'a str,
    fixture_file_digest: &'a str,
    scoring_key_digest: &'a str,
    config: &'a mneme_recall::inference::InvocationConfig,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    limits: Limits,
    scored_questions: usize,
}

fn finish_one_arm(
    accumulator: ArmAccumulator,
    input: FinishArmInput<'_>,
) -> Result<
    (
        ArmReport,
        Option<crate::comparisons::BaselineRun>,
        Option<MissingBaseline>,
    ),
    String,
> {
    let is_complete = accumulator.complete
        && accumulator.questions.len() == input.fixture.visible.questions.len();
    let manifest = arm_manifest(&accumulator, &input, is_complete)?;
    let metrics = arm_metrics(&accumulator, is_complete, input.scored_questions);
    let baseline = baseline_run(&accumulator, manifest.as_ref(), metrics, &input);
    let missing = missing_baseline(MissingBaselineInput {
        accumulator: &accumulator,
        is_missing: baseline.is_none(),
        is_complete,
        scored_questions: input.scored_questions,
    });
    Ok((accumulator.finish(manifest, metrics), baseline, missing))
}

fn arm_manifest(
    accumulator: &ArmAccumulator,
    input: &FinishArmInput<'_>,
    is_complete: bool,
) -> Result<Option<crate::runmanifest::RunManifest>, String> {
    if is_complete {
        Ok(Some(build_manifest(ManifestInput {
            fixture: input.fixture,
            fixture_digest: input.fixture_digest,
            task_digest: input.task_input_digest,
            corpus_digest: input.corpus_digest,
            fixture_file_digest: input.fixture_file_digest,
            scoring_key_digest: input.scoring_key_digest,
            config: input.config,
            mode: accumulator.mode,
            limits: input.limits,
            semantic: input.semantic,
            index_versions: &accumulator.index_versions,
            fusion_policies: &accumulator.fusion_policies,
            revisions: &accumulator.revisions,
        })?))
    } else {
        Ok(None)
    }
}

fn arm_metrics(
    accumulator: &ArmAccumulator,
    is_complete: bool,
    scored_questions: usize,
) -> Option<crate::comparisons::BaselineMetrics> {
    if is_complete && scored_questions > 0 {
        Some(crate::comparisons::BaselineMetrics {
            cases: scored_questions,
            correct: accumulator
                .questions
                .iter()
                .filter(|question| question.verdict == "correct")
                .count(),
            context_bytes: comparison_context_bytes(accumulator.context_bytes),
            elapsed_ms: accumulator.elapsed_ms,
        })
    } else {
        None
    }
}

fn baseline_run(
    accumulator: &ArmAccumulator,
    manifest: Option<&crate::runmanifest::RunManifest>,
    metrics: Option<crate::comparisons::BaselineMetrics>,
    input: &FinishArmInput<'_>,
) -> Option<crate::comparisons::BaselineRun> {
    let (Some(manifest), Some(metrics)) = (manifest, metrics) else {
        return None;
    };
    Some(crate::comparisons::BaselineRun {
        family: accumulator.mode.family(),
        ablation: None,
        manifest: manifest.clone(),
        task_input_digest: input.task_input_digest.to_owned(),
        authorized_corpus_digest: input.corpus_digest.to_owned(),
        context_builder: CONTEXT_BUILDER.to_owned(),
        tokenizer: TOKENIZER.to_owned(),
        scoring_protocol: SCORING_PROTOCOL.to_owned(),
        permitted_tools: vec![PERMITTED_TOOL.to_owned()],
        metrics,
    })
}

struct MissingBaselineInput<'a> {
    accumulator: &'a ArmAccumulator,
    is_missing: bool,
    is_complete: bool,
    scored_questions: usize,
}

fn missing_baseline(input: MissingBaselineInput<'_>) -> Option<MissingBaseline> {
    let MissingBaselineInput {
        accumulator,
        is_missing,
        is_complete,
        scored_questions,
    } = input;
    if !is_missing {
        return None;
    }
    Some(MissingBaseline {
        family: accumulator.mode.family().name().to_owned(),
        reason: accumulator.reason.clone().unwrap_or_else(|| {
            if !is_complete {
                "one or more questions did not complete".to_owned()
            } else if scored_questions == 0 {
                "the fixture has no scored questions".to_owned()
            } else {
                "baseline metrics were not produced".to_owned()
            }
        }),
    })
}

fn comparison_context_bytes(value: u64) -> usize {
    match usize::try_from(value) {
        Ok(value) => value,
        Err(_) => usize::MAX,
    }
}

struct FinishArmsInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    fixture_digest: &'a str,
    task_input_digest: &'a str,
    corpus_digest: &'a str,
    fixture_file_digest: &'a str,
    scoring_key_digest: &'a str,
    config: &'a mneme_recall::inference::InvocationConfig,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    limits: Limits,
    scored_questions: usize,
    accumulators: Vec<ArmAccumulator>,
}

fn finish_arms(input: FinishArmsInput<'_>) -> Result<ArmOutputs, String> {
    let FinishArmsInput {
        fixture,
        fixture_digest,
        task_input_digest,
        corpus_digest,
        fixture_file_digest,
        scoring_key_digest,
        config,
        semantic,
        limits,
        scored_questions,
        accumulators,
    } = input;
    let capacity = accumulators.len();
    let mut outputs = ArmOutputs {
        arms: Vec::with_capacity(capacity),
        baseline_runs: Vec::with_capacity(capacity),
        missing_baselines: Vec::with_capacity(capacity),
    };
    for accumulator in accumulators {
        let (arm, baseline, missing) = finish_one_arm(
            accumulator,
            FinishArmInput {
                fixture,
                fixture_digest,
                task_input_digest,
                corpus_digest,
                fixture_file_digest,
                scoring_key_digest,
                config,
                semantic,
                limits,
                scored_questions,
            },
        )?;
        outputs.arms.push(arm);
        if let Some(baseline) = baseline {
            outputs.baseline_runs.push(baseline);
        }
        if let Some(missing) = missing {
            outputs.missing_baselines.push(missing);
        }
    }
    Ok(outputs)
}

struct ReportInput<'a> {
    setup: RunSetup,
    config: &'a mneme_recall::inference::InvocationConfig,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    accumulators: Vec<ArmAccumulator>,
    oracle_rows: Vec<QuestionObservation>,
    oracle_correct: usize,
}

fn build_report(input: ReportInput<'_>) -> Result<Report, String> {
    let ReportInput {
        setup,
        config,
        semantic,
        accumulators,
        oracle_rows,
        oracle_correct,
    } = input;
    let scored_questions = setup
        .fixture
        .private
        .expectations
        .iter()
        .filter(|expected| {
            !matches!(
                expected.label,
                crate::receipts::ExpectedLabel::Unscored { .. }
            )
        })
        .count();
    let ArmOutputs {
        arms,
        baseline_runs,
        missing_baselines,
    } = finish_arms(FinishArmsInput {
        fixture: &setup.fixture,
        fixture_digest: &setup.fixture_digest,
        task_input_digest: &setup.task_input_digest,
        corpus_digest: &setup.corpus_digest,
        fixture_file_digest: &setup.fixture_file_digest,
        scoring_key_digest: &setup.scoring_key_digest,
        config,
        semantic,
        limits: setup.limits,
        scored_questions,
        accumulators,
    })?;
    let comparison = complete_comparison(ComparisonInput {
        fixture: &setup.fixture,
        config,
        limits: setup.limits,
        task_input_digest: &setup.task_input_digest,
        corpus_digest: &setup.corpus_digest,
        baseline_runs: &baseline_runs,
        missing_baselines: &missing_baselines,
    })?;
    Ok(Report {
        format: "mneme.reader-experiment-report".to_owned(),
        version: 1,
        experiment_id: setup.fixture.experiment_id,
        split: setup.fixture.split,
        seed: setup.fixture.seed,
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        task_input_digest: setup.task_input_digest,
        authorized_corpus_digest: setup.corpus_digest,
        fixture_file_digest: setup.fixture_file_digest,
        scoring_key_digest: setup.scoring_key_digest,
        reader: setup.reader_identity,
        arms,
        oracle: oracle_rows,
        oracle_reader_accuracy: oracle_correct,
        oracle_scored_questions: scored_questions,
        comparison,
        missing_baselines,
    })
}

struct ComparisonInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    config: &'a mneme_recall::inference::InvocationConfig,
    limits: Limits,
    task_input_digest: &'a str,
    corpus_digest: &'a str,
    baseline_runs: &'a [crate::comparisons::BaselineRun],
    missing_baselines: &'a [MissingBaseline],
}

fn complete_comparison(
    input: ComparisonInput<'_>,
) -> Result<crate::comparisons::BaselineComparison, String> {
    let ComparisonInput {
        fixture,
        config,
        limits,
        task_input_digest,
        corpus_digest,
        baseline_runs,
        missing_baselines,
    } = input;
    let mut comparison = crate::comparisons::compare_baselines(baseline_runs, &REQUIRED_BASELINES)?;
    if comparison.groups.is_empty() {
        comparison.groups.push(crate::comparisons::BaselineGroup {
            condition: comparison_condition(
                fixture,
                config,
                limits,
                task_input_digest,
                corpus_digest,
            ),
            available: std::collections::BTreeMap::new(),
            missing: std::collections::BTreeMap::new(),
        });
    }
    for group in &mut comparison.groups {
        for missing in missing_baselines {
            let Some(family) = REQUIRED_BASELINES
                .iter()
                .copied()
                .find(|family| family.name() == missing.family)
            else {
                continue;
            };
            if !group
                .available
                .values()
                .any(|score| score.family == family && score.ablation.is_none())
            {
                group.missing.insert(family, missing.reason.clone());
            }
        }
    }
    Ok(comparison)
}

fn comparison_condition(
    fixture: &crate::reader::experiment::schema::Fixture,
    config: &mneme_recall::inference::InvocationConfig,
    limits: Limits,
    task_input_digest: &str,
    authorized_corpus_digest: &str,
) -> crate::comparisons::ComparisonCondition {
    let question_count = fixture.visible.questions.len().max(1);
    crate::comparisons::ComparisonCondition {
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        reader: crate::runmanifest::ReaderDescriptor {
            identity: crate::reader::experiment::adapter::READER_IDENTITY.to_owned(),
            source_revision: config.descriptor.model_revision.clone(),
            instructions_digest: crate::reader::experiment::adapter::instructions_digest(),
            model_configuration_digest: Some(config.invocation_digest(limits.invocation())),
            context_budget_bytes: limits.max_context_bytes.saturating_mul(question_count),
            temperature: format!("pinned-settings:{}", config.descriptor.settings_digest),
        },
        task_input_digest: task_input_digest.to_owned(),
        authorized_corpus_digest: authorized_corpus_digest.to_owned(),
        context_builder: CONTEXT_BUILDER.to_owned(),
        tokenizer: TOKENIZER.to_owned(),
        scoring_protocol: SCORING_PROTOCOL.to_owned(),
        permitted_tools: vec![PERMITTED_TOOL.to_owned()],
        split: fixture.split.name().to_owned(),
        seed: fixture.seed,
        max_time_ms: limits.aggregate_time_ms(question_count),
    }
}

struct ArmAccumulator {
    mode: Mode,
    complete: bool,
    reason: Option<String>,
    questions: Vec<QuestionObservation>,
    elapsed_ms: u128,
    context_bytes: u64,
    reader_input_bytes: u64,
    reader_elapsed_micros: u64,
    context_serialized_bytes: u64,
    unsupported_answers: usize,
    invalid_citations: usize,
    usage: UsageAccumulator,
    semantic: Vec<SemanticObservation>,
    index_versions: std::collections::BTreeSet<String>,
    fusion_policies: std::collections::BTreeSet<String>,
    revisions: std::collections::BTreeSet<String>,
}

impl ArmAccumulator {
    fn new(mode: Mode) -> Self {
        ArmAccumulator {
            mode,
            complete: true,
            reason: None,
            questions: Vec::new(),
            elapsed_ms: 0,
            context_bytes: 0,
            reader_input_bytes: 0,
            reader_elapsed_micros: 0,
            context_serialized_bytes: 0,
            unsupported_answers: 0,
            invalid_citations: 0,
            usage: UsageAccumulator::default(),
            semantic: Vec::new(),
            index_versions: std::collections::BTreeSet::new(),
            fusion_policies: std::collections::BTreeSet::new(),
            revisions: std::collections::BTreeSet::new(),
        }
    }

    fn record(&mut self, observation: QuestionObservation, elapsed_ms: u128) {
        self.revisions.insert(format!(
            "{}:{}",
            observation.workspace_revision, observation.eligibility_generation
        ));
        if observation.status != "complete" {
            self.complete = false;
            self.reason.get_or_insert_with(|| {
                observation
                    .detail
                    .clone()
                    .unwrap_or_else(|| format!("reader invocation {}", observation.status))
            });
        }
        if observation.unsupported_answer == Some(true)
            && observation.verdict != "unscored"
            && observation.answer_present == Some(true)
        {
            self.unsupported_answers = self.unsupported_answers.saturating_add(1);
        }
        if observation.citations_valid == Some(false)
            && observation.verdict != "unscored"
            && observation.answer_present == Some(true)
            && observation.citation_count.is_some_and(|count| count > 0)
        {
            self.invalid_citations = self.invalid_citations.saturating_add(1);
        }
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms);
        self.questions.push(observation);
    }

    fn fail(
        &mut self,
        question: &crate::reader::experiment::schema::VisibleQuestion,
        revision: String,
        generation: u64,
        failure: QuestionFailure,
    ) {
        let QuestionFailure {
            status,
            retrieval_status,
            detail,
            elapsed_ms,
            retrieval_omissions,
            retrieval_truncated,
            index_versions,
            fusion_policies,
            semantic,
            semantic_configuration_digest,
        } = failure;
        self.complete = false;
        self.reason.get_or_insert_with(|| detail.clone());
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed_ms);
        self.revisions.insert(format!("{revision}:{generation}"));
        self.index_versions.extend(index_versions.iter().cloned());
        self.fusion_policies.extend(fusion_policies.iter().cloned());
        if let Some(observation) = semantic.clone() {
            self.semantic.push(observation);
        }
        self.questions.push(QuestionObservation {
            question_id: question.id.clone(),
            status,
            verdict: "incomplete".to_owned(),
            retrieval_status,
            input_digest: None,
            observed_output_digest: None,
            reader_input_bytes: None,
            context_text_bytes: 0,
            context_serialized_bytes: 0,
            retrieval_omissions,
            retrieval_truncated,
            answer_present: None,
            uncertainty_reported: None,
            citation_count: None,
            citations_valid: None,
            answer_correct: None,
            unsupported_answer: None,
            workspace_revision: revision,
            eligibility_generation: generation,
            invocation: None,
            semantic,
            semantic_configuration_digest,
            detail: Some(detail),
        });
    }

    fn finish(
        self,
        manifest: Option<crate::runmanifest::RunManifest>,
        metrics: Option<crate::comparisons::BaselineMetrics>,
    ) -> ArmReport {
        ArmReport {
            mode: self.mode,
            status: if self.complete {
                "complete"
            } else {
                "incomplete"
            }
            .to_owned(),
            reason: self.reason,
            manifest,
            metrics,
            reader_input_bytes: self.reader_input_bytes,
            reader_elapsed_micros: self.reader_elapsed_micros,
            context_serialized_bytes: self.context_serialized_bytes,
            reader_usage: self.usage.finish(),
            unsupported_answers: self.unsupported_answers,
            invalid_citations: self.invalid_citations,
            index_versions: self.index_versions.into_iter().collect(),
            fusion_policies: self.fusion_policies.into_iter().collect(),
            semantic: self.semantic,
            questions: self.questions,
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
    fn add(&mut self, observation: &crate::reader::experiment::adapter::UsageObservation) {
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

    fn finish(self) -> crate::reader::experiment::adapter::UsageObservation {
        crate::reader::experiment::adapter::UsageObservation {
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

pub(super) struct QuestionWorkspace {
    pub(super) workspace: mneme_store::Workspace,
    _directory: tempfile::TempDir,
    pub(super) scope: mneme_core::ScopeId,
    pub(super) revision: mneme_core::WorkspaceRevisionId,
    pub(super) generation: u64,
    pub(super) sources: crate::execution::SourceMap,
    pub(super) events: std::collections::BTreeMap<String, crate::receipts::HistoryEvent>,
}

impl QuestionWorkspace {
    pub(super) fn open(
        fixture: &crate::reader::experiment::schema::Fixture,
        question: &crate::reader::experiment::schema::VisibleQuestion,
    ) -> Result<Self, String> {
        Self::open_inner(fixture, question, false)
    }

    pub(super) fn open_for_consolidation(
        fixture: &crate::reader::experiment::schema::Fixture,
        question: &crate::reader::experiment::schema::VisibleQuestion,
    ) -> Result<Self, String> {
        Self::open_inner(fixture, question, true)
    }

    fn open_inner(
        fixture: &crate::reader::experiment::schema::Fixture,
        question: &crate::reader::experiment::schema::VisibleQuestion,
        seed_entities: bool,
    ) -> Result<Self, String> {
        let scope = crate::reader::experiment::schema::parse_scope(&fixture.visible.scope)?;
        let events: Vec<crate::receipts::HistoryEvent> = fixture
            .visible
            .sources
            .iter()
            .filter(|event| crate::reader::experiment::schema::source_available(event, question))
            .cloned()
            .collect();
        let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
        let mut workspace =
            mneme_store::Workspace::create(directory.path(), crate::execution::workspace_config())
                .map_err(|error| error.to_string())?;
        let entities = if seed_entities {
            let entities = super::extractor::entity_handles(fixture)?;
            commit_visible_entities(&mut workspace, &scope, &entities)?;
            entities
        } else {
            Vec::new()
        };
        let subjects = entities
            .iter()
            .map(|entity| (entity.handle.clone(), entity.record_id))
            .collect();
        let history = crate::receipts::SyntheticHistory {
            format: crate::receipts::HISTORY_FORMAT.to_owned(),
            version: crate::receipts::HISTORY_SCHEMA_VERSION,
            history_id: fixture.experiment_id.clone(),
            scope: fixture.visible.scope.clone(),
            description: "adapter-visible source-only workspace".to_owned(),
            events: events.clone(),
            expected_claims: Vec::new(),
            questions: Vec::new(),
        };
        let sources = if events.is_empty() {
            std::collections::BTreeMap::new()
        } else {
            crate::execution::commit_sources(&mut workspace, &history, &scope, &subjects)?
        };
        for event in &events {
            let bytes = mneme_core::base64::decode(&event.source_bytes_base64)
                .map_err(|error| format!("source {} has invalid base64: {error}", event.id))?;
            std::str::from_utf8(&bytes)
                .map_err(|_| format!("source {} is not UTF-8 reader input", event.id))?;
        }
        let revision = workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        let generation = workspace
            .eligibility_generation()
            .map_err(|error| error.to_string())?;
        let event_map = events
            .into_iter()
            .map(|event| (event.id.clone(), event))
            .collect();
        Ok(QuestionWorkspace {
            workspace,
            _directory: directory,
            scope,
            revision,
            generation,
            sources,
            events: event_map,
        })
    }

    pub(super) fn refresh_head(&mut self) -> Result<(), String> {
        self.revision = self
            .workspace
            .current_revision()
            .map_err(|error| error.to_string())?;
        self.generation = self
            .workspace
            .eligibility_generation()
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    pub(super) fn consolidation_progress_store(
        &self,
    ) -> mneme_consolidation::runner::ProgressStore {
        mneme_consolidation::runner::ProgressStore::new(
            self._directory.path().join("consolidation-progress.json"),
        )
    }
}

fn commit_visible_entities(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    entities: &[mneme_consolidation::proposals::EntityHandle],
) -> Result<(), String> {
    if entities.is_empty() {
        return Ok(());
    }
    let mut records = Vec::with_capacity(entities.len());
    for entity in entities {
        let revision_digest = mneme_core::ContentDigest::of_source_bytes(
            format!("mneme-reader-visible-entity-revision/v1\0{}", entity.handle).as_bytes(),
        );
        let mut revision_bytes = [0_u8; 16];
        revision_bytes.copy_from_slice(&revision_digest.as_bytes()[..16]);
        records.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: entity.record_id,
            revision_id: mneme_core::RevisionId::from_bytes(revision_bytes),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("project"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(entity.label.clone()),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        });
    }
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "reader-experiment-setup".to_owned(),
            scope: scope.clone(),
            idempotency_key: "reader-experiment-visible-entities".to_owned(),
            records,
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(super) struct QuestionMeasurement {
    pub(super) call: crate::reader::experiment::adapter::Call,
    pub(super) retrieval_citations: Vec<crate::interpretation::EvidenceCitation>,
    pub(super) reader_input_bytes: usize,
    pub(super) context_text_bytes: u64,
    pub(super) context_serialized_bytes: usize,
    pub(super) retrieval_omissions: usize,
    pub(super) retrieval_truncated: bool,
    pub(super) elapsed_ms: u128,
    pub(super) reader_elapsed_micros: u64,
    pub(super) index_versions: Vec<String>,
    pub(super) fusion_policies: Vec<String>,
    pub(super) semantic: Option<SemanticObservation>,
    pub(super) semantic_configuration_digest: Option<String>,
}

#[derive(Default)]
pub(super) struct QuestionFailure {
    pub(super) status: String,
    pub(super) retrieval_status: String,
    pub(super) detail: String,
    pub(super) elapsed_ms: u128,
    pub(super) retrieval_omissions: usize,
    pub(super) retrieval_truncated: bool,
    pub(super) index_versions: Vec<String>,
    pub(super) fusion_policies: Vec<String>,
    pub(super) semantic: Option<SemanticObservation>,
    pub(super) semantic_configuration_digest: Option<String>,
}

fn run_no_memory_question(
    config: &mneme_recall::inference::InvocationConfig,
    question: &crate::reader::experiment::schema::VisibleQuestion,
    claim_id: &str,
    limits: Limits,
    control: &mneme_recall::inference::InvocationControl,
) -> Result<QuestionMeasurement, Box<QuestionFailure>> {
    let context = Vec::new();
    let context_serialized_bytes =
        crate::reader::experiment::adapter::serialized_context_bytes(&context).map_err(|_| {
            Box::new(QuestionFailure {
                status: "failed".to_owned(),
                retrieval_status: "not-run".to_owned(),
                detail: "cannot count empty reader context".to_owned(),
                ..QuestionFailure::default()
            })
        })?;
    let input = crate::reader::experiment::adapter::input_bytes(
        &config.descriptor.model_id,
        question,
        &context,
    )
    .map_err(|_| {
        Box::new(QuestionFailure {
            status: "failed".to_owned(),
            retrieval_status: "not-run".to_owned(),
            detail: "cannot encode no-memory reader input".to_owned(),
            ..QuestionFailure::default()
        })
    })?;
    let input_bytes = input.len();
    let started = crate::reader::experiment::measure::start();
    let call = crate::reader::experiment::adapter::invoke(
        crate::reader::experiment::adapter::InvokeInput {
            config,
            input,
            limits: limits.invocation(),
            control,
            claim_id,
            context: &context,
            max_quote_bytes: limits.max_quote_bytes,
        },
    );
    let elapsed = crate::reader::experiment::measure::since(started);
    let reader_elapsed_micros = crate::reader::experiment::measure::micros(elapsed);
    Ok(QuestionMeasurement {
        call,
        retrieval_citations: Vec::new(),
        reader_input_bytes: input_bytes,
        context_text_bytes: 0,
        context_serialized_bytes,
        retrieval_omissions: 0,
        retrieval_truncated: false,
        elapsed_ms: elapsed.as_millis(),
        reader_elapsed_micros,
        index_versions: Vec::new(),
        fusion_policies: Vec::new(),
        semantic: None,
        semantic_configuration_digest: None,
    })
}

pub(super) struct MemoryQuestionInput<'a> {
    pub(super) config: &'a mneme_recall::inference::InvocationConfig,
    pub(super) question: &'a crate::reader::experiment::schema::VisibleQuestion,
    pub(super) claim_id: &'a str,
    pub(super) session: &'a mut QuestionWorkspace,
    pub(super) mode: Mode,
    pub(super) semantic: Option<&'a mneme_recall::SemanticRequest>,
    pub(super) limits: Limits,
    pub(super) control: &'a mneme_recall::inference::InvocationControl,
}

struct RecallRequestInput<'a> {
    session: &'a mut QuestionWorkspace,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    mode: Mode,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    limits: Limits,
    control: &'a mneme_recall::inference::InvocationControl,
}

fn make_recall_request(
    input: RecallRequestInput<'_>,
) -> Result<(mneme_recall::Mode, mneme_recall::Request), Box<QuestionFailure>> {
    let RecallRequestInput {
        session,
        question,
        mode,
        semantic,
        limits,
        control,
    } = input;
    let recall_mode = match mode {
        Mode::NoMemory => {
            return Err(Box::new(QuestionFailure {
                status: "failed".to_owned(),
                retrieval_status: "not-run".to_owned(),
                detail: "no-memory mode must not dispatch recall".to_owned(),
                ..QuestionFailure::default()
            }));
        }
        Mode::Lexical => mneme_recall::Mode::Lexical,
        Mode::Trigram => mneme_recall::Mode::Vector,
        Mode::Semantic => mneme_recall::Mode::Semantic,
    };
    let mut request = mneme_recall::Request::lexical(
        READER_ACTOR,
        session.scope.clone(),
        session.revision,
        mneme_core::Timestamp::from_nanos(question.valid_at_ns),
        question.query.clone(),
    );
    request.modes = std::collections::BTreeSet::from([mneme_recall::Mode::Lexical, recall_mode]);
    request.semantic = semantic.cloned();
    request.allow_fallback = false;
    request.allow_partial = false;
    request.cancellation = Some(control.shared_flag());
    request.max_items = limits.max_items;
    request.max_context_bytes = limits.max_context_bytes;
    request.max_quote_bytes = limits.max_quote_bytes;
    request.max_time_ms = limits.recall_max_time_ms;
    Ok((recall_mode, request))
}

struct RecallResponseInput<'a> {
    response: &'a mneme_recall::Response,
    session: &'a QuestionWorkspace,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    recall_mode: mneme_recall::Mode,
    elapsed_ms: u128,
}

fn validate_recall_response(input: RecallResponseInput<'_>) -> Result<usize, Box<QuestionFailure>> {
    let RecallResponseInput {
        response,
        session,
        semantic,
        recall_mode,
        elapsed_ms,
    } = input;
    if response.status != mneme_recall::Execution::Complete {
        return Err(failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: response.status.name(),
            retrieval_status: response.status.name(),
            detail: response
                .reason
                .clone()
                .unwrap_or_else(|| "recall did not return a complete response".to_owned()),
            elapsed_ms,
        }));
    }
    if response.context.stale
        || response.context.served_revision != session.revision
        || response.context.eligibility_generation != session.generation
    {
        return Err(failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: "failed",
            retrieval_status: "revision-mismatch",
            detail: "recall context did not bind the committed workspace revision".to_owned(),
            elapsed_ms,
        }));
    }
    let mode_index = response
        .modes
        .iter()
        .position(|report| report.mode == recall_mode)
        .ok_or_else(|| {
            failure_for_response(ResponseFailureInput {
                response,
                semantic,
                status: "unavailable",
                retrieval_status: "omitted",
                detail: format!("recall omitted the {} mode", recall_mode.name()),
                elapsed_ms,
            })
        })?;
    let mode_report = &response.modes[mode_index];
    if mode_report.status != mneme_recall::ModeStatus::Used {
        return Err(failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: mode_report.status.name(),
            retrieval_status: mode_report.status.name(),
            detail: mode_report
                .reason
                .clone()
                .unwrap_or_else(|| format!("{} mode was not used", recall_mode.name())),
            elapsed_ms,
        }));
    }
    Ok(mode_index)
}

struct PreparedContext<'a> {
    sources: Vec<crate::reader::experiment::adapter::ContextSource<'a>>,
    citations: Vec<crate::interpretation::EvidenceCitation>,
    text_bytes: u64,
    serialized_bytes: usize,
    input: Vec<u8>,
}

struct PrepareContextInput<'a> {
    response: &'a mneme_recall::Response,
    session: &'a QuestionWorkspace,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    config: &'a mneme_recall::inference::InvocationConfig,
    claim_id: &'a str,
    elapsed_ms: u128,
}

fn prepare_context<'a>(
    input: PrepareContextInput<'a>,
) -> Result<PreparedContext<'a>, Box<QuestionFailure>> {
    let PrepareContextInput {
        response,
        session,
        semantic,
        question,
        config,
        claim_id,
        elapsed_ms,
    } = input;
    let sources = context_sources(response, &session.sources, &session.events).map_err(|_| {
        failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: "malformed",
            retrieval_status: "failed",
            detail: "recall context did not match exact visible source bytes".to_owned(),
            elapsed_ms,
        })
    })?;
    let citations = context_citations(claim_id, &sources).map_err(|_| {
        failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: "malformed",
            retrieval_status: "failed",
            detail: "retrieved source excerpt is not exactly attributable".to_owned(),
            elapsed_ms,
        })
    })?;
    let text_bytes = context_bytes(&sources);
    let serialized_bytes = crate::reader::experiment::adapter::serialized_context_bytes(&sources)
        .map_err(|_| {
        failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: "failed",
            retrieval_status: "failed",
            detail: "cannot count serialized recall context".to_owned(),
            elapsed_ms,
        })
    })?;
    let reader_input = crate::reader::experiment::adapter::input_bytes(
        &config.descriptor.model_id,
        question,
        &sources,
    )
    .map_err(|_| {
        failure_for_response(ResponseFailureInput {
            response,
            semantic,
            status: "failed",
            retrieval_status: "failed",
            detail: "cannot encode visible recall context".to_owned(),
            elapsed_ms,
        })
    })?;
    Ok(PreparedContext {
        sources,
        citations,
        text_bytes,
        serialized_bytes,
        input: reader_input,
    })
}

struct InvocationCallInput<'a> {
    config: &'a mneme_recall::inference::InvocationConfig,
    question_limits: Limits,
    control: &'a mneme_recall::inference::InvocationControl,
    claim_id: &'a str,
    semantic_request: Option<&'a mneme_recall::SemanticRequest>,
    semantic_observation: Option<SemanticObservation>,
    response: &'a mneme_recall::Response,
    retrieval_elapsed_ms: u128,
    context: PreparedContext<'a>,
}

fn invoke_model(input: InvocationCallInput<'_>) -> QuestionMeasurement {
    let InvocationCallInput {
        config,
        question_limits,
        control,
        claim_id,
        semantic_request,
        semantic_observation,
        response,
        retrieval_elapsed_ms,
        context,
    } = input;
    let input_bytes = context.input.len();
    let input_started = crate::reader::experiment::measure::start();
    let call = crate::reader::experiment::adapter::invoke(
        crate::reader::experiment::adapter::InvokeInput {
            config,
            input: context.input,
            limits: question_limits.invocation(),
            control,
            claim_id,
            context: &context.sources,
            max_quote_bytes: question_limits.max_quote_bytes,
        },
    );
    let elapsed = crate::reader::experiment::measure::since(input_started);
    let reader_elapsed_micros = crate::reader::experiment::measure::micros(elapsed);
    let semantic_configuration_digest = semantic_request
        .map(|request| request.configuration_digest())
        .or_else(|| {
            semantic_observation
                .as_ref()
                .map(|observation| observation.configuration_digest.clone())
        });
    let (index_versions, fusion_policies) = response_identities(response);
    let retrieval_omissions = retrieval_omission_count(response);
    let elapsed_ms = retrieval_elapsed_ms.saturating_add(elapsed.as_millis());
    QuestionMeasurement {
        call,
        retrieval_citations: context.citations,
        reader_input_bytes: input_bytes,
        context_text_bytes: context.text_bytes,
        context_serialized_bytes: context.serialized_bytes,
        retrieval_omissions,
        retrieval_truncated: response.truncated || retrieval_omissions > 0,
        elapsed_ms,
        reader_elapsed_micros,
        index_versions,
        fusion_policies,
        semantic: semantic_observation,
        semantic_configuration_digest,
    }
}

pub(super) fn run_memory_question(
    input: MemoryQuestionInput<'_>,
) -> Result<QuestionMeasurement, Box<QuestionFailure>> {
    let MemoryQuestionInput {
        config,
        question,
        claim_id,
        session,
        mode,
        semantic,
        limits,
        control,
    } = input;
    let (recall_mode, request) = make_recall_request(RecallRequestInput {
        session,
        question,
        mode,
        semantic,
        limits,
        control,
    })?;
    let started = crate::reader::experiment::measure::start();
    let response = mneme_recall::Service::new(&mut session.workspace)
        .recall(request)
        .map_err(|_| {
            Box::new(QuestionFailure {
                status: "failed".to_owned(),
                retrieval_status: "failed".to_owned(),
                detail: "production recall request failed".to_owned(),
                elapsed_ms: crate::reader::experiment::measure::since(started).as_millis(),
                semantic_configuration_digest: semantic
                    .map(|request| request.configuration_digest()),
                ..QuestionFailure::default()
            })
        })?;
    let retrieval_elapsed_ms = crate::reader::experiment::measure::since(started).as_millis();
    let mode_index = validate_recall_response(RecallResponseInput {
        response: &response,
        session,
        semantic,
        recall_mode,
        elapsed_ms: retrieval_elapsed_ms,
    })?;
    let semantic_observation = response.modes[mode_index]
        .semantic_observation
        .as_ref()
        .map(semantic_observation);
    let context = prepare_context(PrepareContextInput {
        response: &response,
        session,
        semantic,
        question,
        config,
        claim_id,
        elapsed_ms: retrieval_elapsed_ms,
    })?;
    Ok(invoke_model(InvocationCallInput {
        config,
        question_limits: limits,
        control,
        claim_id,
        semantic_request: semantic,
        semantic_observation,
        response: &response,
        retrieval_elapsed_ms,
        context,
    }))
}

struct ResponseFailureInput<'a> {
    response: &'a mneme_recall::Response,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    status: &'a str,
    retrieval_status: &'a str,
    detail: String,
    elapsed_ms: u128,
}

fn failure_for_response(input: ResponseFailureInput<'_>) -> Box<QuestionFailure> {
    let ResponseFailureInput {
        response,
        semantic,
        status,
        retrieval_status,
        detail,
        elapsed_ms,
    } = input;
    let mut failure = Box::new(QuestionFailure {
        status: status.to_owned(),
        retrieval_status: retrieval_status.to_owned(),
        detail,
        elapsed_ms,
        ..QuestionFailure::default()
    });
    let (index_versions, fusion_policies) = response_identities(response);
    failure.index_versions = index_versions;
    failure.fusion_policies = fusion_policies;
    failure.retrieval_omissions = retrieval_omission_count(response);
    failure.retrieval_truncated = response.truncated || failure.retrieval_omissions > 0;
    failure.semantic = response
        .modes
        .iter()
        .find(|report| report.mode == mneme_recall::Mode::Semantic)
        .and_then(|report| report.semantic_observation.as_ref())
        .map(semantic_observation);
    failure.semantic_configuration_digest = semantic
        .map(|request| request.configuration_digest())
        .or_else(|| {
            failure
                .semantic
                .as_ref()
                .map(|observation| observation.configuration_digest.clone())
        });
    failure
}

fn response_identities(response: &mneme_recall::Response) -> (Vec<String>, Vec<String>) {
    let mut index_versions: std::collections::BTreeSet<String> = response
        .context
        .index_versions
        .iter()
        .map(|(mode, version)| format!("{mode}:{version}"))
        .collect();
    for report in &response.modes {
        if let Some(version) = &report.index_version {
            index_versions.insert(format!("{}:{version}", report.mode.name()));
        }
    }
    let fusion_policies = if response.context.fusion_policy.is_empty() {
        Vec::new()
    } else {
        vec![response.context.fusion_policy.clone()]
    };
    (index_versions.into_iter().collect(), fusion_policies)
}

fn retrieval_omission_count(response: &mneme_recall::Response) -> usize {
    response.omissions.len().saturating_add(
        response
            .candidates
            .iter()
            .filter(|candidate| candidate.text_truncated)
            .count(),
    )
}

fn context_sources<'a>(
    response: &'a mneme_recall::Response,
    sources: &'a crate::execution::SourceMap,
    events: &'a std::collections::BTreeMap<String, crate::receipts::HistoryEvent>,
) -> Result<Vec<crate::reader::experiment::adapter::ContextSource<'a>>, String> {
    let mut context = Vec::with_capacity(response.candidates.len());
    for candidate in &response.candidates {
        if candidate.content_kind != mneme_recall::ContentKind::SourceExcerpt {
            continue;
        }
        let (Some(source), Some(revision), Some(span)) =
            (candidate.source, candidate.source_revision, candidate.span)
        else {
            return Err("source excerpt lacks revision or span".to_owned());
        };
        let entry = sources
            .get(&(source, revision))
            .ok_or_else(|| "source excerpt is outside visible committed inputs".to_owned())?;
        let event = events
            .get(&entry.event_id)
            .ok_or_else(|| "source excerpt event is outside visible inputs".to_owned())?;
        let exact = exact_source_str(&entry.bytes, span)?;
        if !candidate.quote || exact != candidate.text {
            return Err("recall text is not the exact source span".to_owned());
        }
        let id = format!("context-{}", context.len());
        context.push(crate::reader::experiment::adapter::ContextSource {
            id,
            event_id: &entry.event_id,
            span,
            bytes: &entry.bytes,
            text: std::borrow::Cow::Borrowed(&candidate.text),
            event,
        });
    }
    Ok(context)
}

fn context_citations(
    claim_id: &str,
    context: &[crate::reader::experiment::adapter::ContextSource<'_>],
) -> Result<Vec<crate::interpretation::EvidenceCitation>, String> {
    context
        .iter()
        .map(|item| {
            if exact_source_str(item.bytes, item.span)? != item.text.as_ref() {
                return Err("context changed source bytes".to_owned());
            }
            Ok(crate::interpretation::EvidenceCitation {
                claim_id: claim_id.to_owned(),
                event_id: item.event_id.to_owned(),
                start: item.span.start(),
                end: item.span.end(),
                quote: item.text.to_string(),
            })
        })
        .collect()
}

fn context_bytes(context: &[crate::reader::experiment::adapter::ContextSource<'_>]) -> u64 {
    context.iter().fold(0_u64, |total, item| {
        total.saturating_add(crate::reader::experiment::measure::count(item.text.len()))
    })
}

struct ContextSelection<'a> {
    sources: Vec<crate::reader::experiment::adapter::ContextSource<'a>>,
    omissions: usize,
    truncated: bool,
}

fn oracle_context<'a>(
    fixture: &'a crate::reader::experiment::schema::Fixture,
    session: &'a QuestionWorkspace,
    question: &crate::reader::experiment::schema::VisibleQuestion,
    limits: Limits,
) -> Result<ContextSelection<'a>, String> {
    let expected = expectation_for(fixture, &question.id)?;
    let mut context = Vec::with_capacity(expected.evidence.len().min(limits.max_items));
    let mut context_bytes = 0_usize;
    let mut omissions = 0_usize;
    for (index, evidence) in expected.evidence.iter().enumerate() {
        if context.len() >= limits.max_items {
            omissions = omissions.saturating_add(expected.evidence.len().saturating_sub(index));
            break;
        }
        let event = session
            .events
            .get(&evidence.span.event_id)
            .ok_or_else(|| "oracle evidence is outside visible sources".to_owned())?;
        let source_entry = session
            .sources
            .values()
            .find(|source| source.event_id == event.id)
            .ok_or_else(|| {
                "oracle source bytes are missing from the committed revision".to_owned()
            })?;
        let span = mneme_core::SourceSpan::new(evidence.span.start, evidence.span.end)
            .map_err(|error| format!("oracle span is invalid: {error}"))?;
        let text = exact_source_str(&source_entry.bytes, span)?;
        if text.len() > limits.max_quote_bytes
            || context_bytes.saturating_add(text.len()) > limits.max_context_bytes
        {
            omissions = omissions.saturating_add(1);
            continue;
        }
        context_bytes = context_bytes.saturating_add(text.len());
        context.push(crate::reader::experiment::adapter::ContextSource {
            id: format!("context-{}", context.len()),
            event_id: &event.id,
            span,
            bytes: &source_entry.bytes,
            text: std::borrow::Cow::Borrowed(text),
            event,
        });
    }
    Ok(ContextSelection {
        sources: context,
        omissions,
        truncated: omissions > 0,
    })
}

pub(super) fn exact_source_str(bytes: &[u8], span: mneme_core::SourceSpan) -> Result<&str, String> {
    let start = usize::try_from(span.start()).map_err(|_| "source span start is too large")?;
    let end = usize::try_from(span.end())
        .ok()
        .and_then(|end| end.checked_add(1))
        .filter(|end| *end <= bytes.len() && *end > start)
        .ok_or_else(|| "source span is outside visible bytes".to_owned())?;
    std::str::from_utf8(
        bytes
            .get(start..end)
            .ok_or_else(|| "source span is outside visible bytes".to_owned())?,
    )
    .map_err(|_| "visible source span is not UTF-8".to_owned())
}

pub(super) fn expectation_for<'a>(
    fixture: &'a crate::reader::experiment::schema::Fixture,
    question_id: &str,
) -> Result<&'a crate::reader::experiment::schema::QuestionExpectation, String> {
    fixture
        .private
        .expectations
        .iter()
        .find(|expected| expected.question_id == question_id)
        .ok_or_else(|| format!("question {question_id} has no private expectation"))
}

struct ObservationInput<'a> {
    question_id: &'a str,
    call: &'a crate::reader::experiment::adapter::Call,
    input_bytes: usize,
    context_text_bytes: u64,
    context_serialized_bytes: usize,
    retrieval_omissions: usize,
    retrieval_truncated: bool,
    status: &'a str,
    retrieval_status: &'a str,
    revision: String,
    generation: u64,
    score: Option<crate::interpretation::MeasuredReading>,
    semantic: Option<SemanticObservation>,
    semantic_configuration_digest: Option<String>,
    unscored: bool,
    verdict: Option<&'a str>,
}

struct AnswerObservation {
    answer_present: Option<bool>,
    citation_count: Option<usize>,
    citations_valid: Option<bool>,
    answer_correct: Option<bool>,
    unsupported_answer: Option<bool>,
}

fn answer_observation(
    call: &crate::reader::experiment::adapter::Call,
    score: Option<&crate::interpretation::MeasuredReading>,
    unscored: bool,
) -> AnswerObservation {
    let answer_present = call.answer.as_ref().map(|answer| answer.value.is_some());
    let (citations_valid, answer_correct) = if unscored {
        (None, None)
    } else {
        (
            score.map(|score| score.citations_valid),
            score.map(|score| score.answer_correct),
        )
    };
    AnswerObservation {
        answer_present,
        citation_count: call.answer.as_ref().map(|answer| answer.citations.len()),
        citations_valid,
        answer_correct,
        unsupported_answer: unsupported_answer(
            unscored,
            answer_present,
            answer_correct,
            citations_valid,
        ),
    }
}

fn observation_for_call(input: ObservationInput<'_>) -> QuestionObservation {
    let ObservationInput {
        question_id,
        call,
        input_bytes,
        context_text_bytes,
        context_serialized_bytes,
        retrieval_omissions,
        retrieval_truncated,
        status,
        retrieval_status,
        revision,
        generation,
        score,
        semantic,
        semantic_configuration_digest,
        unscored,
        verdict,
    } = input;
    let answer = answer_observation(call, score.as_ref(), unscored);
    QuestionObservation {
        question_id: question_id.to_owned(),
        status: status.to_owned(),
        verdict: verdict.map_or_else(
            || {
                if unscored {
                    "unscored".to_owned()
                } else {
                    "incomplete".to_owned()
                }
            },
            str::to_owned,
        ),
        retrieval_status: retrieval_status.to_owned(),
        input_digest: Some(call.observation.input_digest.clone()),
        observed_output_digest: call.observation.observed_output_digest.clone(),
        reader_input_bytes: Some(input_bytes),
        context_text_bytes,
        context_serialized_bytes,
        retrieval_omissions,
        retrieval_truncated,
        answer_present: answer.answer_present,
        uncertainty_reported: Some(call.uncertainty_reported),
        citation_count: answer.citation_count,
        citations_valid: answer.citations_valid,
        answer_correct: answer.answer_correct,
        unsupported_answer: answer.unsupported_answer,
        workspace_revision: revision,
        eligibility_generation: generation,
        invocation: Some(call.observation.clone()),
        semantic,
        semantic_configuration_digest,
        detail: call.observation.detail.clone(),
    }
}

fn unsupported_answer(
    unscored: bool,
    answer_present: Option<bool>,
    answer_correct: Option<bool>,
    citations_valid: Option<bool>,
) -> Option<bool> {
    if unscored {
        return None;
    }
    match (answer_present, answer_correct, citations_valid) {
        (Some(true), Some(correct), Some(valid)) => Some(!correct || !valid),
        (Some(true), _, _) => Some(true),
        (Some(false), _, _) => Some(false),
        (None, _, _) => None,
    }
}

struct ScoreVerdictInput<'a> {
    mode: Mode,
    label: &'a crate::receipts::ExpectedLabel,
    answer: Option<&'a crate::interpretation::MeasuredReading>,
    retrieval: &'a crate::interpretation::RetrievalEvaluation,
    oracle: Option<&'a crate::interpretation::MeasuredReading>,
    call_status: &'a str,
}

fn score_verdict(input: ScoreVerdictInput<'_>) -> &'static str {
    let ScoreVerdictInput {
        mode,
        label,
        answer,
        retrieval,
        oracle,
        call_status,
    } = input;
    if call_status != "complete" {
        return "incomplete";
    }
    if matches!(label, crate::receipts::ExpectedLabel::Unscored { .. }) {
        return "unscored";
    }
    let Some(answer) = answer else {
        return "incomplete";
    };
    if answer.stage.status == crate::interpretation::StageStatus::Passed {
        return "correct";
    }
    if mode != Mode::NoMemory
        && matches!(label, crate::receipts::ExpectedLabel::Known { .. })
        && retrieval.stage.status != crate::interpretation::StageStatus::Passed
        && oracle.is_some_and(|reading| {
            reading.stage.status == crate::interpretation::StageStatus::Passed
        })
    {
        return "retrieval-miss";
    }
    "reading-failure"
}

fn semantic_observation(observation: &mneme_recall::SemanticObservation) -> SemanticObservation {
    SemanticObservation {
        model_id: observation.model_id.clone(),
        configuration_digest: observation.configuration_digest.clone(),
        cache_hit: observation.cache_hit,
        document_build: observation.document_build.as_ref().map(semantic_invocation),
        query: observation.query.as_ref().map(semantic_invocation),
    }
}

fn semantic_invocation(
    observation: &mneme_recall::InvocationObservation,
) -> SemanticInvocationObservation {
    let (available, prompt_tokens, completion_tokens, total_tokens) = match &observation.usage {
        mneme_recall::inference::UsageTelemetry::Unavailable => (false, None, None, None),
        mneme_recall::inference::UsageTelemetry::Measured(usage) => (
            true,
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.total_tokens,
        ),
    };
    SemanticInvocationObservation {
        invocation_count: observation.invocation_count,
        input_digests: observation.input_digests.clone(),
        elapsed_micros: observation.elapsed_micros,
        usage: crate::reader::experiment::adapter::UsageObservation {
            available,
            prompt_tokens,
            completion_tokens,
            total_tokens,
        },
    }
}

struct ManifestInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    fixture_digest: &'a str,
    task_digest: &'a str,
    corpus_digest: &'a str,
    fixture_file_digest: &'a str,
    scoring_key_digest: &'a str,
    config: &'a mneme_recall::inference::InvocationConfig,
    mode: Mode,
    limits: Limits,
    semantic: Option<&'a mneme_recall::SemanticRequest>,
    index_versions: &'a std::collections::BTreeSet<String>,
    fusion_policies: &'a std::collections::BTreeSet<String>,
    revisions: &'a std::collections::BTreeSet<String>,
}

fn build_manifest(input: ManifestInput<'_>) -> Result<crate::runmanifest::RunManifest, String> {
    let ManifestInput {
        fixture,
        fixture_digest,
        task_digest,
        corpus_digest,
        fixture_file_digest,
        scoring_key_digest,
        config,
        mode,
        limits,
        semantic,
        index_versions,
        fusion_policies,
        revisions,
    } = input;
    let question_count = fixture.visible.questions.len().max(1);
    let context_budget = limits.max_context_bytes.saturating_mul(question_count);
    let max_items = limits.max_items.saturating_mul(question_count);
    let max_time_ms = limits.aggregate_time_ms(question_count);
    let configuration_digest = config.invocation_digest(limits.invocation());
    let source_revision = source_revision(mode, semantic)?;
    let reader = invocation_descriptor(config, &configuration_digest, context_budget);
    let notes = manifest_notes(ManifestNotesInput {
        task_digest,
        corpus_digest,
        fixture_file_digest,
        scoring_key_digest,
        configuration_digest: &configuration_digest,
        revisions,
        limits,
        index_versions,
        fusion_policies,
    });
    let manifest = crate::runmanifest::RunManifest {
        format: crate::runmanifest::RUN_MANIFEST_FORMAT.to_owned(),
        version: crate::runmanifest::RUN_SCHEMA_VERSION,
        run_id: format!(
            "{}:{}:{}:{}",
            fixture.experiment_id,
            fixture.split.name(),
            mode.name(),
            task_digest
        ),
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        fixture_manifest_digest: fixture_digest.to_owned(),
        backend: crate::runmanifest::BackendAdapterDescriptor {
            format: crate::runmanifest::BACKEND_ADAPTER_FORMAT.to_owned(),
            version: crate::runmanifest::RUN_SCHEMA_VERSION,
            adapter: format!("mneme-recall-{}", mode.name()),
            source_revision,
            license: "AGPL-3.0-or-later".to_owned(),
            availability: crate::runmanifest::BackendAvailability::Available,
            capabilities: vec![mode.name().to_owned()],
            max_items,
            max_context_bytes: context_budget,
            max_time_ms,
        },
        reader,
        split: fixture.split.name().to_owned(),
        seed: fixture.seed,
        max_time_ms,
        notes: Some(notes),
    };
    manifest.validate()?;
    Ok(manifest)
}

struct ManifestNotesInput<'a> {
    task_digest: &'a str,
    corpus_digest: &'a str,
    fixture_file_digest: &'a str,
    scoring_key_digest: &'a str,
    configuration_digest: &'a str,
    revisions: &'a std::collections::BTreeSet<String>,
    limits: Limits,
    index_versions: &'a std::collections::BTreeSet<String>,
    fusion_policies: &'a std::collections::BTreeSet<String>,
}

fn manifest_notes(input: ManifestNotesInput<'_>) -> String {
    let ManifestNotesInput {
        task_digest,
        corpus_digest,
        fixture_file_digest,
        scoring_key_digest,
        configuration_digest,
        revisions,
        limits,
        index_versions,
        fusion_policies,
    } = input;
    format!(
        "visible task {task_digest}; authorized corpus {corpus_digest}; fixture file \
         {fixture_file_digest}; private scoring key {scoring_key_digest}; configuration \
         {configuration_digest}; workspace revision/generation pairs {}; reader-per-question \
         input/output cap {}/{} bytes and wall bound {} ms; recall bound {} ms; index versions \
         {}; fusion policies {}; no raw model input/output retained",
        revisions.iter().cloned().collect::<Vec<_>>().join(","),
        limits.max_input_bytes,
        limits.max_output_bytes,
        limits.max_wall_time.as_millis(),
        limits.recall_max_time_ms,
        index_versions.iter().cloned().collect::<Vec<_>>().join(","),
        fusion_policies
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(","),
    )
}

fn source_revision(
    mode: Mode,
    semantic: Option<&mneme_recall::SemanticRequest>,
) -> Result<String, String> {
    match mode {
        Mode::NoMemory => Ok("empty-context-v1".to_owned()),
        Mode::Lexical => Ok("mneme-recall-lexical-v1".to_owned()),
        Mode::Trigram => Ok("mneme-recall-lexical-trigram-v1".to_owned()),
        Mode::Semantic => {
            let semantic = semantic.ok_or_else(|| {
                "semantic manifest requested without a semantic backend".to_owned()
            })?;
            Ok(format!(
                "{}:{}",
                semantic.invocation.descriptor.model_revision,
                semantic.configuration_digest()
            ))
        }
    }
}

fn invocation_descriptor(
    config: &mneme_recall::inference::InvocationConfig,
    configuration_digest: &str,
    context_budget: usize,
) -> crate::runmanifest::ReaderDescriptor {
    crate::runmanifest::ReaderDescriptor {
        identity: crate::reader::experiment::adapter::READER_IDENTITY.to_owned(),
        source_revision: config.descriptor.model_revision.clone(),
        instructions_digest: crate::reader::experiment::adapter::instructions_digest(),
        model_configuration_digest: Some(configuration_digest.to_owned()),
        context_budget_bytes: context_budget,
        temperature: format!("pinned-settings:{}", config.descriptor.settings_digest),
    }
}

pub(super) fn validate_config(
    config: &mneme_recall::inference::InvocationConfig,
    limits: mneme_recall::inference::InvocationLimits,
) -> Result<(), String> {
    mneme_recall::inference::validate_invocation(config, limits)?;
    if config.descriptor.output_schema_digest
        != crate::reader::experiment::adapter::output_schema_digest()
        || config.descriptor.prompt_template_digest
            != crate::reader::experiment::adapter::prompt_template_digest()
        || config.descriptor.settings_digest
            != crate::reader::experiment::adapter::settings_digest()
    {
        return Err(
            "reader model prompt/output schema/settings digests do not match the runner contract"
                .to_owned(),
        );
    }
    Ok(())
}

pub(super) fn fixture_manifest_digest(root: &std::path::Path) -> Result<String, String> {
    let path = root.join("manifest.json");
    let bytes =
        std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(digest_text(&bytes))
}

pub(super) fn digest_text(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPTED_READER: &str = r#"
IFS= read -r request || true
printf '%s' '{"model":"fixture-reader","choices":[{"finish_reason":"stop","message":{"content":"{\"answer\":\"unsupported-answer\",\"citations\":[]}"}}]}'
"#;
    const SCRIPTED_ABSTENTION: &str = r#"
IFS= read -r request || true
printf '%s' '{"model":"fixture-reader","choices":[{"finish_reason":"stop","message":{"content":"{\"answer\":null,\"citations\":[]}"}}]}'
"#;

    fn fixture_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
    }

    fn scripted_config() -> mneme_recall::inference::InvocationConfig {
        config_with_script(SCRIPTED_READER)
    }

    fn config_with_script(script: &str) -> mneme_recall::inference::InvocationConfig {
        mneme_recall::inference::InvocationConfig {
            descriptor: mneme_recall::inference::ModelDescriptor {
                adapter_id: "test-scripted-worker".to_owned(),
                adapter_version: "test-only-v1".to_owned(),
                model_id: "fixture-reader".to_owned(),
                model_revision: "scripted-contract-test".to_owned(),
                artifact_digest: digest_text(script.as_bytes()),
                tokenizer_id: "utf8-bytes-v1".to_owned(),
                tokenizer_digest: digest_text(b"fixture-reader-tokenizer"),
                prompt_template_digest: crate::reader::experiment::adapter::prompt_template_digest(
                ),
                output_schema_digest: crate::reader::experiment::adapter::output_schema_digest(),
                settings_digest: crate::reader::experiment::adapter::settings_digest(),
            },
            worker: mneme_recall::inference::WorkerCommand {
                executable: std::path::PathBuf::from("/bin/sh"),
                args: vec![
                    std::ffi::OsString::from("-c"),
                    std::ffi::OsString::from(script),
                ],
            },
        }
    }

    #[test]
    fn empty_and_recalled_context_compare_without_private_answers() {
        let root = fixture_root();
        assert!(!SCRIPTED_READER.contains("SQLite"));
        assert!(!SCRIPTED_READER.contains("PostgreSQL"));
        assert!(!SCRIPTED_READER.contains("Dana"));
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment.json",
        )
        .expect("authored correction and unknown fixture");
        let original_digest = fixture.task_input_digest().expect("visible task digest");
        let original_corpus = fixture.authorized_corpus_digest();
        let mut changed_private = fixture.clone();
        changed_private.private.expectations[0].label = crate::receipts::ExpectedLabel::Known {
            value: "label mutation must not change visible input".to_owned(),
        };
        changed_private.private.withheld_sources[0]
            .event
            .source_bytes_base64 = "private bytes changed only in evaluator data".to_owned();
        assert_eq!(
            changed_private
                .task_input_digest()
                .expect("same visible digest"),
            original_digest
        );
        assert_eq!(changed_private.authorized_corpus_digest(), original_corpus);
        let held_out = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment-held-out.json",
        )
        .expect("held-out authored fixture");
        assert_eq!(
            held_out.split,
            crate::reader::experiment::schema::Split::HeldOut
        );
        assert_ne!(held_out.experiment_id, fixture.experiment_id);

        let unknown_question = fixture
            .visible
            .questions
            .iter()
            .find(|question| question.id == "unknown-owner")
            .expect("unknown question");
        let session = QuestionWorkspace::open(&fixture, unknown_question)
            .expect("only the visible time-eligible workspace");
        assert!(!session.events.contains_key("event-future-owner"));
        assert!(!session.events.contains_key("event-cross-scope-copy"));

        let limits = Limits {
            max_items: 1,
            max_context_bytes: 128,
            max_quote_bytes: 32,
            max_output_bytes: 16_384,
            max_wall_time: std::time::Duration::from_secs(2),
            recall_max_time_ms: 1_000,
            ..Limits::default()
        };
        let control = mneme_recall::inference::InvocationControl::new();
        let report = run(
            &root,
            "evaluation/reader-experiment.json",
            &scripted_config(),
            &Options {
                limits,
                semantic: None,
            },
            &control,
        )
        .expect("executed no-memory and lexical reader arms");
        assert_eq!(
            report.run_kind,
            crate::runmanifest::RunKind::ModelExperiment
        );
        assert_eq!(report.reader.adapter_id, "test-scripted-worker");
        assert_eq!(report.task_input_digest, original_digest);
        assert_eq!(report.authorized_corpus_digest, original_corpus);
        assert!(report.fixture_file_digest.starts_with("sha256:"));
        assert!(report.scoring_key_digest.starts_with("sha256:"));
        let no_memory = report
            .arms
            .iter()
            .find(|arm| arm.mode == Mode::NoMemory)
            .expect("no-memory arm");
        let lexical = report
            .arms
            .iter()
            .find(|arm| arm.mode == Mode::Lexical)
            .expect("lexical arm");
        assert_eq!(no_memory.status, "complete");
        assert_eq!(lexical.status, "complete");
        assert_eq!(
            no_memory.metrics.as_ref().map(|metrics| metrics.cases),
            Some(4)
        );
        assert_eq!(
            lexical.metrics.as_ref().map(|metrics| metrics.cases),
            Some(4)
        );
        assert!(lexical.reader_input_bytes > no_memory.reader_input_bytes);
        assert!(
            no_memory
                .questions
                .iter()
                .all(|question| question.context_text_bytes == 0)
        );
        assert!(
            lexical
                .questions
                .iter()
                .any(|question| question.context_text_bytes > 0)
        );
        assert_eq!(
            lexical
                .metrics
                .as_ref()
                .expect("complete lexical metrics")
                .context_bytes,
            usize::try_from(lexical.questions.iter().fold(0_u64, |total, question| {
                total.saturating_add(question.context_text_bytes)
            }))
            .expect("reported context byte total")
        );
        assert_eq!(
            lexical.context_serialized_bytes,
            lexical.questions.iter().fold(0_u64, |total, question| {
                total.saturating_add(
                    u64::try_from(question.context_serialized_bytes)
                        .expect("context serialized bytes fit in u64"),
                )
            })
        );
        assert!(
            lexical
                .questions
                .iter()
                .all(|question| question.status == "complete"),
            "every lexical question completes"
        );
        assert!(
            lexical.questions.iter().all(|question| {
                question.context_text_bytes
                    <= u64::try_from(limits.max_context_bytes)
                        .expect("max_context_bytes fits in u64")
            }),
            "lexical context bytes stay within the configured limit"
        );
        assert!(
            lexical.questions.iter().any(|question| {
                question.retrieval_truncated && question.retrieval_omissions > 0
            })
        );
        assert!(no_memory.metrics.as_ref().unwrap().correct < 4);
        assert!(lexical.unsupported_answers > 0);
        let owner = lexical
            .questions
            .iter()
            .find(|question| question.question_id == "unknown-owner")
            .expect("unknown owner observation");
        if owner.answer_present == Some(true) {
            assert_eq!(owner.unsupported_answer, Some(true));
        }
        assert_eq!(lexical.invalid_citations, 0);
        let unscored_id = fixture
            .private
            .expectations
            .iter()
            .find(|expected| {
                matches!(
                    expected.label,
                    crate::receipts::ExpectedLabel::Unscored { .. }
                )
            })
            .expect("unscored expectation")
            .question_id
            .as_str();
        let unscored = lexical
            .questions
            .iter()
            .find(|question| question.question_id == unscored_id)
            .expect("unscored question observation");
        assert_eq!(unscored.verdict, "unscored");
        assert_eq!(unscored.answer_correct, None);
        assert_eq!(unscored.citations_valid, None);
        assert_eq!(unscored.unsupported_answer, None);
        let semantic_missing = report
            .missing_baselines
            .iter()
            .find(|missing| missing.family == "semantic")
            .expect("configured-arm reason for absent semantic backend");
        let comparison_group = report
            .comparison
            .groups
            .first()
            .expect("completed baseline group");
        assert_eq!(
            comparison_group
                .missing
                .get(&crate::comparisons::BaselineFamily::Semantic),
            Some(&semantic_missing.reason)
        );
        let trigram = report
            .arms
            .iter()
            .find(|arm| arm.mode == Mode::Trigram)
            .expect("fused lexical/trigram arm");
        assert!(
            trigram
                .index_versions
                .iter()
                .any(|version| version.starts_with("lexical:"))
        );
        assert!(
            trigram
                .index_versions
                .iter()
                .any(|version| version.starts_with("vector:"))
        );
        assert!(!trigram.fusion_policies.is_empty());
        assert!(
            trigram
                .manifest
                .as_ref()
                .and_then(|manifest| manifest.notes.as_ref())
                .is_some_and(|notes| notes.contains(&report.fixture_file_digest)
                    && notes.contains(&report.scoring_key_digest)
                    && trigram
                        .index_versions
                        .iter()
                        .all(|version| notes.contains(version))
                    && trigram
                        .fusion_policies
                        .iter()
                        .all(|policy| notes.contains(policy)))
        );
        let serialized = serde_json::to_string(&report).expect("content-free report JSON");
        assert!(!serialized.contains("Dana"));
        assert!(!serialized.contains("SQLite"));
        assert!(!serialized.contains("PostgreSQL"));
    }

    #[test]
    fn correct_valid_answer_precedes_retrieval_miss_and_oracle_replay() {
        let answer = crate::interpretation::MeasuredReading {
            stage: crate::interpretation::StageResult {
                status: crate::interpretation::StageStatus::Passed,
                reason: None,
            },
            scored: true,
            answer_correct: true,
            citations_valid: true,
            expects_unknown: false,
        };
        let failed_retrieval = crate::interpretation::RetrievalEvaluation {
            stage: crate::interpretation::StageResult {
                status: crate::interpretation::StageStatus::Failed,
                reason: Some("retrieval omitted the authored evidence".to_owned()),
            },
            missed: std::collections::BTreeSet::from(["claim".to_owned()]),
            context_bytes: 0,
        };
        let oracle = answer.clone();
        assert_eq!(
            score_verdict(ScoreVerdictInput {
                mode: Mode::Semantic,
                label: &crate::receipts::ExpectedLabel::Known {
                    value: "test-value".to_owned(),
                },
                answer: Some(&answer),
                retrieval: &failed_retrieval,
                oracle: Some(&oracle),
                call_status: "complete",
            }),
            "correct"
        );
    }

    #[test]
    fn failed_semantic_leg_retains_costs_and_every_fused_identity() {
        let root = fixture_root();
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment.json",
        )
        .expect("reader fixture");
        let question = fixture.visible.questions.first().expect("question");
        let session = QuestionWorkspace::open(&fixture, question).expect("workspace");
        let semantic = mneme_recall::SemanticObservation {
            model_id: "test-embedding-model".to_owned(),
            configuration_digest: "sha256:semantic-config".to_owned(),
            cache_hit: false,
            document_build: None,
            query: Some(mneme_recall::InvocationObservation {
                invocation_count: 1,
                input_digests: vec!["sha256:semantic-input".to_owned()],
                elapsed_micros: 123,
                usage: mneme_recall::inference::UsageTelemetry::Unavailable,
            }),
        };
        let response = mneme_recall::Response {
            context: mneme_recall::Context {
                schema_version: 1,
                scope: session.scope.clone(),
                requested_revision: session.revision,
                served_revision: session.revision,
                current_revision: session.revision,
                stale: false,
                eligibility_generation: session.generation,
                temporal: mneme_recall::TemporalMode::Current,
                at: mneme_core::Timestamp::from_nanos(question.valid_at_ns),
                index_versions: std::collections::BTreeMap::from([
                    ("lexical".to_owned(), "lexical-v1".to_owned()),
                    ("semantic".to_owned(), "semantic-v1".to_owned()),
                ]),
                fusion_policy: "test-fusion-policy".to_owned(),
            },
            status: mneme_recall::Execution::Complete,
            modes: vec![mneme_recall::ModeReport {
                mode: mneme_recall::Mode::Semantic,
                status: mneme_recall::ModeStatus::Failed,
                index_version: Some("semantic-v1".to_owned()),
                revision: Some(session.revision),
                coverage: mneme_recall::IndexCoverage {
                    complete: false,
                    documents_indexed: 1,
                    documents_skipped: 0,
                    reason: Some("semantic leg failed".to_owned()),
                },
                candidates: 0,
                relation_exhaustive: None,
                reason: Some("embedding query timed out".to_owned()),
                semantic_observation: Some(semantic),
                structured_work: None,
            }],
            candidates: Vec::new(),
            exhaustive: false,
            absence_established: false,
            truncated: true,
            budget: mneme_recall::BudgetUse {
                items_used: 0,
                items_allowed: 1,
                text_bytes_used: 0,
                text_bytes_allowed: 1,
                excerpt_bytes_used: 0,
                excerpt_bytes_allowed: 1,
                elapsed_ms_used: 1,
                elapsed_ms_allowed: 1,
                work_used: 1,
                work_allowed: 1,
            },
            omissions: vec![mneme_recall::Omission {
                candidate: "omitted-candidate".to_owned(),
                reason: "item-limit".to_owned(),
            }],
            reason: Some("semantic query leg failed".to_owned()),
            boundary: mneme_recall::DataBoundary::default(),
        };
        let failure = failure_for_response(ResponseFailureInput {
            response: &response,
            semantic: None,
            status: "failed",
            retrieval_status: "failed",
            detail: "semantic query leg failed".to_owned(),
            elapsed_ms: 1,
        });
        assert_eq!(failure.retrieval_omissions, 1);
        assert!(failure.retrieval_truncated);
        assert!(
            failure
                .index_versions
                .contains(&"lexical:lexical-v1".to_owned())
        );
        assert!(
            failure
                .index_versions
                .contains(&"semantic:semantic-v1".to_owned())
        );
        assert_eq!(failure.fusion_policies, vec!["test-fusion-policy"]);
        let observed = failure
            .semantic
            .expect("failed semantic invocation receipt");
        assert_eq!(observed.configuration_digest, "sha256:semantic-config");
        assert_eq!(
            observed.query.as_ref().map(|query| query.invocation_count),
            Some(1)
        );
        assert_eq!(
            observed.query.as_ref().map(|query| query.elapsed_micros),
            Some(123)
        );
    }

    #[test]
    fn context_sources_ignores_non_excerpts_and_rejects_unbound_source_spans() {
        let root = fixture_root();
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment.json",
        )
        .expect("reader fixture");
        let question = fixture
            .visible
            .questions
            .iter()
            .find(|question| {
                fixture.visible.sources.iter().any(|event| {
                    crate::reader::experiment::schema::source_available(event, question)
                })
            })
            .expect("question with eligible sources");
        let session = QuestionWorkspace::open(&fixture, question).expect("visible workspace");
        let ((source_id, source_revision), source) = session
            .sources
            .iter()
            .next()
            .expect("visible source revision");
        let event = session
            .events
            .get(&source.event_id)
            .expect("visible source event");
        let source_text = std::str::from_utf8(&source.bytes).expect("visible UTF-8 source");
        let excerpt = source_text.chars().take(8).collect::<String>();
        let excerpt_length = excerpt.len();
        assert!(excerpt_length > 0);
        let span = mneme_core::SourceSpan::new(
            0,
            u64::try_from(excerpt_length).expect("excerpt length") - 1,
        )
        .expect("exact source excerpt");
        let exact_excerpt = exact_source_str(&source.bytes, span)
            .expect("excerpt bytes")
            .to_owned();
        assert_eq!(excerpt, exact_excerpt);
        let candidates = vec![
            mneme_recall::Candidate {
                id: "visible-source-excerpt".to_owned(),
                content_kind: mneme_recall::ContentKind::SourceExcerpt,
                text: excerpt.clone(),
                text_truncated: true,
                source: Some(*source_id),
                source_revision: Some(*source_revision),
                span: Some(span),
                field_path: "source".to_owned(),
                assertion: None,
                episode: None,
                entity: None,
                claim_status: None,
                quote: true,
                evidence: Vec::new(),
                derivations: Vec::new(),
                ancestry_roots: std::collections::BTreeSet::new(),
                independent_support: false,
                support_limited: false,
                origins: std::collections::BTreeSet::new(),
                score: 0.0,
                score_components: std::collections::BTreeMap::new(),
                media_locations: Vec::new(),
            },
            mneme_recall::Candidate {
                id: "non-source-claim".to_owned(),
                content_kind: mneme_recall::ContentKind::Claim,
                text: "not source bytes and not reader context".to_owned(),
                text_truncated: false,
                source: None,
                source_revision: None,
                span: None,
                field_path: "claim".to_owned(),
                assertion: None,
                episode: None,
                entity: None,
                claim_status: None,
                quote: false,
                evidence: Vec::new(),
                derivations: Vec::new(),
                ancestry_roots: std::collections::BTreeSet::new(),
                independent_support: false,
                support_limited: false,
                origins: std::collections::BTreeSet::new(),
                score: 0.0,
                score_components: std::collections::BTreeMap::new(),
                media_locations: Vec::new(),
            },
        ];
        let returned_candidate_text_bytes = candidates
            .iter()
            .map(|candidate| candidate.text.len())
            .sum::<usize>();
        let response = mneme_recall::Response {
            context: mneme_recall::Context {
                schema_version: 1,
                scope: session.scope.clone(),
                requested_revision: session.revision,
                served_revision: session.revision,
                current_revision: session.revision,
                stale: false,
                eligibility_generation: session.generation,
                temporal: mneme_recall::TemporalMode::Current,
                at: mneme_core::Timestamp::from_nanos(question.valid_at_ns),
                index_versions: std::collections::BTreeMap::new(),
                fusion_policy: mneme_recall::FUSION_POLICY_VERSION.to_owned(),
            },
            status: mneme_recall::Execution::Complete,
            modes: Vec::new(),
            candidates,
            exhaustive: false,
            absence_established: false,
            truncated: true,
            budget: mneme_recall::BudgetUse {
                items_used: 2,
                items_allowed: 2,
                text_bytes_used: u64::try_from(returned_candidate_text_bytes)
                    .expect("returned candidate text bytes fit in u64"),
                text_bytes_allowed: 256,
                excerpt_bytes_used: u64::try_from(excerpt.len())
                    .expect("excerpt length fits in u64"),
                excerpt_bytes_allowed: 32,
                elapsed_ms_used: 1,
                elapsed_ms_allowed: 10,
                work_used: 1,
                work_allowed: 10,
            },
            omissions: vec![mneme_recall::Omission {
                candidate: "omitted-index-hint".to_owned(),
                reason: "item-limit".to_owned(),
            }],
            reason: Some("bounded reader context".to_owned()),
            boundary: mneme_recall::DataBoundary::default(),
        };
        let context = context_sources(&response, &session.sources, &session.events)
            .expect("exact truncated source excerpt is usable");
        assert_eq!(context.len(), 1);
        assert_eq!(context[0].event_id, event.id.as_str());
        assert_eq!(context[0].text.as_ref(), excerpt.as_str());
        assert_eq!(
            context_bytes(&context),
            u64::try_from(excerpt.len()).expect("excerpt length fits in u64")
        );
        assert!(response.budget.text_bytes_used > context_bytes(&context));
        drop(context);

        let mut forged_response = response;
        forged_response.candidates.push(mneme_recall::Candidate {
            id: "forged-source-excerpt".to_owned(),
            content_kind: mneme_recall::ContentKind::SourceExcerpt,
            text: "forged text".to_owned(),
            text_truncated: false,
            source: Some(*source_id),
            source_revision: Some(*source_revision),
            span: Some(span),
            field_path: "source".to_owned(),
            assertion: None,
            episode: None,
            entity: None,
            claim_status: None,
            quote: true,
            evidence: Vec::new(),
            derivations: Vec::new(),
            ancestry_roots: std::collections::BTreeSet::new(),
            independent_support: false,
            support_limited: false,
            origins: std::collections::BTreeSet::new(),
            score: 0.0,
            score_components: std::collections::BTreeMap::new(),
            media_locations: Vec::new(),
        });
        assert!(context_sources(&forged_response, &session.sources, &session.events).is_err());
    }

    #[test]
    fn consolidation_workspace_seeds_visible_entity_records_before_visible_sources() {
        let root = fixture_root();
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment.json",
        )
        .expect("reader fixture");
        let question = fixture.visible.questions.first().expect("question");
        let mut session = QuestionWorkspace::open_for_consolidation(&fixture, question)
            .expect("entity-seeded source workspace");
        let handles = super::super::extractor::entity_handles(&fixture).expect("visible handles");
        let first_subject = handles
            .iter()
            .min_by(|left, right| left.handle.cmp(&right.handle))
            .expect("visible subject")
            .record_id;
        {
            let view =
                mneme_memory::Engine::new(&mut session.workspace, mneme_memory::Access::Operator)
                    .view()
                    .expect("pinned workspace view");
            for entity in handles {
                assert_eq!(
                    view.record(entity.record_id)
                        .expect("committed visible entity")
                        .kind,
                    mneme_core::RecordKind::Entity
                );
            }
            assert!(!session.sources.is_empty());
            for (record_id, _) in session.sources.keys() {
                let source = view.source(*record_id).expect("committed source revision");
                assert_eq!(source.entity, Some(first_subject));
            }
        }
        session.refresh_head().expect("refresh committed head");
        let progress = session.consolidation_progress_store();
        assert!(progress.load().expect("empty progress store").is_none());
    }

    #[test]
    fn unscored_questions_and_abstentions_do_not_create_invalid_citation_diagnostics() {
        let root = fixture_root();
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &root,
            "evaluation/reader-experiment.json",
        )
        .expect("reader fixture");
        let limits = Limits {
            max_output_bytes: 16_384,
            max_wall_time: std::time::Duration::from_secs(2),
            recall_max_time_ms: 1_000,
            ..Limits::default()
        };
        let report = run(
            &root,
            "evaluation/reader-experiment.json",
            &config_with_script(SCRIPTED_ABSTENTION),
            &Options {
                limits,
                semantic: None,
            },
            &mneme_recall::inference::InvocationControl::new(),
        )
        .expect("completed explicit-abstention run");
        let lexical = report
            .arms
            .iter()
            .find(|arm| arm.mode == Mode::Lexical)
            .expect("lexical arm");
        assert_eq!(lexical.status, "complete");
        assert_eq!(lexical.invalid_citations, 0);
        assert_eq!(lexical.unsupported_answers, 0);
        let unscored_id = fixture
            .private
            .expectations
            .iter()
            .find(|expected| {
                matches!(
                    expected.label,
                    crate::receipts::ExpectedLabel::Unscored { .. }
                )
            })
            .expect("unscored expectation")
            .question_id
            .as_str();
        let unscored = lexical
            .questions
            .iter()
            .find(|question| question.question_id == unscored_id)
            .expect("unscored observation");
        assert_eq!(unscored.unsupported_answer, None);
        assert!(lexical.questions.iter().all(|question| {
            question.answer_present == Some(false) && question.citation_count == Some(0)
        }));
    }

    #[test]
    fn all_incomplete_arms_keep_reasoned_missing_baselines_in_a_comparison_group() {
        let root = fixture_root();
        let limits = Limits {
            max_output_bytes: 16_384,
            max_wall_time: std::time::Duration::from_secs(2),
            recall_max_time_ms: 1_000,
            ..Limits::default()
        };
        let control = mneme_recall::inference::InvocationControl::new();
        control.cancel();
        let report = run(
            &root,
            "evaluation/reader-experiment.json",
            &scripted_config(),
            &Options {
                limits,
                semantic: None,
            },
            &control,
        )
        .expect("canceled experiment is a reportable incomplete run");
        assert!(report.arms.iter().all(|arm| {
            arm.status == "incomplete" && arm.metrics.is_none() && arm.manifest.is_none()
        }));
        assert_eq!(report.comparison.groups.len(), 1);
        let group = report
            .comparison
            .groups
            .first()
            .expect("intended condition group");
        assert!(group.available.is_empty());
        assert_eq!(group.missing.len(), REQUIRED_BASELINES.len());
        for missing in &report.missing_baselines {
            let family = REQUIRED_BASELINES
                .iter()
                .copied()
                .find(|family| family.name() == missing.family)
                .expect("known baseline family");
            assert_eq!(group.missing.get(&family), Some(&missing.reason));
            assert_ne!(missing.reason, "baseline not configured");
        }
    }
}
