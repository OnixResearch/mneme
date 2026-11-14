//! Source-only model extraction experiments using consolidation's shared worker.

use mneme_consolidation::proposals::Extractor as _;
use serde::Serialize;

const MAX_MODEL_CALLS: usize = 512;
const EXTRACTOR_READER_IDENTITY: &str = "not-invoked/source-only-extraction";

/// Finite limits for one extraction experiment.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub invocation: mneme_recall::inference::InvocationLimits,
    pub max_model_calls: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            invocation: mneme_recall::inference::InvocationLimits {
                max_input_bytes: mneme_recall::inference::MAX_INVOCATION_INPUT_BYTES,
                max_output_bytes: 8_192,
                max_wall_time: std::time::Duration::from_secs(60),
            },
            max_model_calls: 128,
        }
    }
}

/// Operator-owned extractor worker. `None` is an explicit unavailable run.
pub struct Options<'a> {
    pub model: Option<&'a mneme_recall::inference::InvocationConfig>,
    pub limits: Option<Limits>,
}

/// Pinned extractor and model-worker identity, without raw command arguments.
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
    pub extractor_revision: String,
}

impl Identity {
    fn from_config(
        config: &mneme_recall::inference::InvocationConfig,
        extractor: &mneme_consolidation::ExtractorDescriptor,
        limits: mneme_recall::inference::InvocationLimits,
    ) -> Self {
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
            extractor_revision: extractor.revision.clone(),
        }
    }
}

/// Content-free measurement of one source-only invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvocationObservation {
    pub event_id: String,
    pub status: String,
    pub input_digest: Option<String>,
    pub input_bytes: Option<usize>,
    pub configuration_digest: String,
    pub observed_output_digest: Option<String>,
    pub elapsed_micros: u64,
    pub output_bytes: Option<usize>,
    pub proposal_count: usize,
    pub reported_model: Option<String>,
    pub usage: super::adapter::UsageObservation,
}

/// One question's private-score result and source invocation receipts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionObservation {
    pub question_id: String,
    pub status: String,
    pub value_extraction_status: String,
    pub known_claims: Option<usize>,
    pub value_extraction_covered_claims: Option<usize>,
    pub missing_value_claims: Option<usize>,
    pub contradicted_value_claims: Option<usize>,
    pub invalid_citations: usize,
    pub unmatched_proposals: usize,
    pub non_affirmative_target_proposals: usize,
    pub unsupported_unknown_proposals: usize,
    pub temporally_inapplicable_proposals: usize,
    pub source_input_bytes: u64,
    pub model_input_bytes: Option<u64>,
    pub invocations: Vec<InvocationObservation>,
}

/// Aggregate score and observed resource use; labels are never sent to the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub known_claims: usize,
    pub value_extraction_covered_claims: usize,
    pub missing_value_claims: usize,
    pub contradicted_value_claims: usize,
    pub invalid_citations: usize,
    pub unsupported_unknown_proposals: usize,
    pub total_proposals: usize,
    pub source_input_bytes: u64,
    pub model_input_bytes: u64,
    pub elapsed_millis: u128,
    pub usage: super::adapter::UsageObservation,
}

/// Bounded source-only model extraction report.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub experiment_id: String,
    pub split: crate::reader::experiment::schema::Split,
    pub seed: u64,
    pub run_kind: crate::runmanifest::RunKind,
    pub status: String,
    pub reason: Option<String>,
    pub task_input_digest: String,
    pub authorized_corpus_digest: String,
    pub fixture_file_digest: String,
    pub scoring_key_digest: String,
    pub semantic_support_status: String,
    pub extractor: Option<Identity>,
    pub manifest: Option<crate::runmanifest::RunManifest>,
    pub metrics: Option<Metrics>,
    pub questions: Vec<QuestionObservation>,
}

struct FixtureData {
    fixture: crate::reader::experiment::schema::Fixture,
    fixture_file_digest: String,
    scoring_key_digest: String,
    task_input_digest: String,
    authorized_corpus_digest: String,
}

fn load_fixture_data(root: &std::path::Path, fixture_file: &str) -> Result<FixtureData, String> {
    let (fixture, fixture_file_digest) =
        crate::reader::experiment::schema::Fixture::load_with_digest(root, fixture_file)?;
    let scoring_key_digest = fixture.scoring_key_digest()?;
    let task_input_digest = fixture.task_input_digest()?;
    let authorized_corpus_digest = fixture.authorized_corpus_digest();
    Ok(FixtureData {
        fixture,
        fixture_file_digest,
        scoring_key_digest,
        task_input_digest,
        authorized_corpus_digest,
    })
}

fn unavailable_report(data: FixtureData) -> Report {
    Report {
        format: "mneme.extractor-experiment-report".to_owned(),
        version: 1,
        experiment_id: data.fixture.experiment_id,
        split: data.fixture.split,
        seed: data.fixture.seed,
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        status: "unavailable".to_owned(),
        reason: Some("no source-only model extractor is configured".to_owned()),
        task_input_digest: data.task_input_digest,
        authorized_corpus_digest: data.authorized_corpus_digest,
        fixture_file_digest: data.fixture_file_digest,
        scoring_key_digest: data.scoring_key_digest,
        semantic_support_status: "pending".to_owned(),
        extractor: None,
        manifest: None,
        metrics: None,
        questions: Vec::new(),
    }
}

struct PreparedModelRun {
    data: FixtureData,
    manifest_fixture_digest: String,
    model: mneme_consolidation::model_extractor::ModelExtractor,
    identity: Identity,
    entities: Vec<mneme_consolidation::proposals::EntityHandle>,
    limits: Limits,
    planned_calls: usize,
}

fn prepare_run(
    root: &std::path::Path,
    data: FixtureData,
    config: &mneme_recall::inference::InvocationConfig,
    limits: Limits,
) -> Result<PreparedModelRun, String> {
    validate_limits(limits)?;
    let manifest_fixture_digest = super::runner::fixture_manifest_digest(root)?;
    let model = mneme_consolidation::model_extractor::ModelExtractor::new(
        config.clone(),
        limits.invocation,
    )?;
    let identity = Identity::from_config(config, model.extractor_descriptor(), limits.invocation);
    let entities = entity_handles(&data.fixture)?;
    let planned_calls = planned_call_count(&data.fixture);
    if planned_calls > limits.max_model_calls {
        return Err(format!(
            "extractor experiment requires {planned_calls} calls, above the configured {}-call bound",
            limits.max_model_calls
        ));
    }
    Ok(PreparedModelRun {
        data,
        manifest_fixture_digest,
        model,
        identity,
        entities,
        limits,
        planned_calls,
    })
}

fn planned_call_count(fixture: &crate::reader::experiment::schema::Fixture) -> usize {
    fixture
        .visible
        .questions
        .iter()
        .map(|question| {
            fixture
                .visible
                .sources
                .iter()
                .filter(|event| {
                    crate::reader::experiment::schema::source_available(event, question)
                })
                .count()
        })
        .fold(0_usize, usize::saturating_add)
}

struct SourceInvocationInput<'a> {
    prepared: &'a PreparedModelRun,
    session: &'a super::runner::QuestionWorkspace,
    event: &'a crate::receipts::HistoryEvent,
    control: &'a mneme_recall::inference::InvocationControl,
}

struct SourceInvocationResult {
    observation: InvocationObservation,
    proposals: Vec<SourceProposal>,
    is_complete: bool,
    source_input_bytes: u64,
    model_input_bytes: Option<u64>,
}

struct CommittedSource<'a> {
    bytes: &'a [u8],
    text: &'a str,
    unit: mneme_consolidation::InputUnit,
}

fn committed_source<'a>(
    session: &'a super::runner::QuestionWorkspace,
    event: &crate::receipts::HistoryEvent,
) -> Result<CommittedSource<'a>, String> {
    let Some(((record_id, revision_id), source)) = session
        .sources
        .iter()
        .find(|(_, source)| source.event_id == event.id)
    else {
        return Err(format!("eligible source {} was not committed", event.id));
    };
    let text = std::str::from_utf8(&source.bytes)
        .map_err(|_| format!("eligible source {} is not UTF-8", event.id))?;
    let unit = mneme_consolidation::InputUnit::new(
        mneme_consolidation::InputKey {
            record_id: *record_id,
            revision_id: *revision_id,
        },
        mneme_consolidation::InputKind::SourceRevision,
        mneme_consolidation::InputAvailability::Retained,
    );
    Ok(CommittedSource {
        bytes: &source.bytes,
        text,
        unit,
    })
}

fn extract_source_invocation(
    input: SourceInvocationInput<'_>,
    aggregate: &mut Aggregate,
) -> Result<SourceInvocationResult, String> {
    let SourceInvocationInput {
        prepared,
        session,
        event,
        control,
    } = input;
    let source = committed_source(session, event)?;
    let generator_input =
        mneme_consolidation::proposals::GeneratorInput::from_unit(&source.unit, source.text, None);
    let attempt = prepared
        .model
        .extract_attempt(&generator_input, &prepared.entities, control);
    let status =
        crate::reader::experiment::adapter::invocation_status_name(attempt.status).to_owned();
    let is_configuration_exact =
        attempt.configuration_digest == prepared.identity.configuration_digest;
    let is_complete = attempt.status == mneme_recall::inference::InvocationStatus::Complete
        && attempt.supervised_model
        && is_configuration_exact
        && attempt.input_bytes.is_some();
    let proposal_count = attempt.claims.len();
    aggregate.add(&attempt);
    let model_input_bytes = attempt.input_bytes.map(super::measure::count);
    let proposals = source_proposals(attempt.claims, source.bytes, &event.id, is_complete);
    let observation = InvocationObservation {
        event_id: event.id.clone(),
        status: if is_configuration_exact {
            status
        } else {
            "failed".to_owned()
        },
        input_digest: attempt.input_bytes.map(|_| attempt.input_digest.clone()),
        input_bytes: attempt.input_bytes,
        configuration_digest: attempt.configuration_digest,
        observed_output_digest: attempt.observed_output_digest.clone(),
        elapsed_micros: super::measure::micros(attempt.elapsed),
        output_bytes: attempt.output_bytes,
        proposal_count,
        reported_model: attempt.reported_model,
        usage: usage_observation(&attempt.usage),
    };
    Ok(SourceInvocationResult {
        observation,
        proposals,
        is_complete,
        source_input_bytes: super::measure::count(source.bytes.len()),
        model_input_bytes,
    })
}

fn source_proposals(
    claims: Vec<mneme_consolidation::proposals::ExtractedClaim>,
    source_bytes: &[u8],
    event_id: &str,
    is_complete: bool,
) -> Vec<SourceProposal> {
    if !is_complete {
        return Vec::new();
    }
    let mut proposals = Vec::with_capacity(claims.len());
    proposals.extend(claims.into_iter().map(|claim| {
        let is_citation_valid = super::runner::exact_source_str(source_bytes, claim.span)
            .is_ok_and(|text| text == claim.quote);
        SourceProposal {
            event_id: event_id.to_owned(),
            claim,
            citation_valid: is_citation_valid,
        }
    }));
    proposals
}

struct SourceCollection {
    attempts: Vec<InvocationObservation>,
    proposals: Vec<SourceProposal>,
    is_complete: bool,
    source_input_bytes: u64,
    model_input_bytes: u64,
    has_model_input_bytes: bool,
}

fn collect_source_invocations(
    prepared: &PreparedModelRun,
    session: &super::runner::QuestionWorkspace,
    control: &mneme_recall::inference::InvocationControl,
    aggregate: &mut Aggregate,
) -> Result<SourceCollection, String> {
    let mut collection = SourceCollection {
        attempts: Vec::with_capacity(session.events.len()),
        proposals: Vec::new(),
        is_complete: true,
        source_input_bytes: 0,
        model_input_bytes: 0,
        has_model_input_bytes: true,
    };
    for event in session.events.values() {
        let result = extract_source_invocation(
            SourceInvocationInput {
                prepared,
                session,
                event,
                control,
            },
            aggregate,
        )?;
        collection.is_complete &= result.is_complete;
        collection.source_input_bytes = collection
            .source_input_bytes
            .saturating_add(result.source_input_bytes);
        if let Some(input_bytes) = result.model_input_bytes {
            collection.model_input_bytes = collection.model_input_bytes.saturating_add(input_bytes);
        } else {
            collection.has_model_input_bytes = false;
        }
        collection.attempts.push(result.observation);
        collection.proposals.reserve(result.proposals.len());
        collection.proposals.extend(result.proposals);
    }
    Ok(collection)
}

struct QuestionScore {
    known_claims: usize,
    value_extraction_covered_claims: usize,
    missing_value_claims: usize,
    contradicted_value_claims: usize,
    stage_status: &'static str,
    proposal_counts: ProposalCounts,
}

struct ScoreQuestionInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    expected: &'a crate::reader::experiment::schema::QuestionExpectation,
    entities: &'a [mneme_consolidation::proposals::EntityHandle],
    proposals: &'a [SourceProposal],
}

fn evaluate_question_extraction(input: ScoreQuestionInput<'_>) -> Result<QuestionScore, String> {
    let ScoreQuestionInput {
        fixture,
        question,
        expected,
        entities,
        proposals,
    } = input;
    let target_entity = entities
        .iter()
        .find(|entity| entity.handle == entity_handle(expected.entity_id.as_str()))
        .map(|entity| entity.record_id)
        .ok_or_else(|| format!("private expectation {} has no visible entity", question.id))?;
    let (candidates, proposal_counts) =
        map_proposals(proposals, expected, target_entity, question.valid_at_ns);
    let score_history = crate::reader::experiment::schema::scoring_history(fixture, question)?;
    let answer = crate::interpretation::ReaderAnswer {
        claim_id: expected.claim_id.clone(),
        value: None,
        citations: Vec::new(),
    };
    let case = crate::interpretation::StageCase {
        history_file: "source-only-extraction".to_owned(),
        extraction: candidates,
        retrieval: Vec::new(),
        answer,
        oracle_answer: None,
        context_budget_bytes: None,
    };
    let extraction = crate::interpretation::evaluate_case(&score_history, &case)?.extraction;
    let known_claims = score_history
        .expected_claims
        .iter()
        .filter(|claim| matches!(claim.label, crate::receipts::ExpectedLabel::Known { .. }))
        .count();
    let incorrect = extraction.missing.union(&extraction.contradicted).count();
    Ok(QuestionScore {
        known_claims,
        value_extraction_covered_claims: known_claims.saturating_sub(incorrect),
        missing_value_claims: extraction.missing.len(),
        contradicted_value_claims: extraction.contradicted.len(),
        stage_status: extraction.stage.status.name(),
        proposal_counts,
    })
}

struct QuestionResult {
    observation: QuestionObservation,
    is_complete: bool,
    is_metrics_eligible: bool,
    has_invalid_citations: bool,
}

struct ScoreResultInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    prepared: &'a PreparedModelRun,
    source: SourceCollection,
}

fn score_question(
    input: ScoreResultInput<'_>,
    aggregate: &mut Aggregate,
) -> Result<QuestionResult, String> {
    let ScoreResultInput {
        fixture,
        question,
        prepared,
        source,
    } = input;
    let expected = super::runner::expectation_for(fixture, &question.id)?;
    let score = evaluate_question_extraction(ScoreQuestionInput {
        fixture,
        question,
        expected,
        entities: &prepared.entities,
        proposals: &source.proposals,
    })?;
    let is_metrics_eligible = source.is_complete
        && !source.attempts.is_empty()
        && score.proposal_counts.invalid_citations == 0;
    let has_invalid_citations = score.proposal_counts.invalid_citations > 0;
    let is_complete = source.is_complete;
    if is_metrics_eligible {
        aggregate.add_question(QuestionMetrics {
            known_claims: score.known_claims,
            value_extraction_covered_claims: score.value_extraction_covered_claims,
            missing_value_claims: score.missing_value_claims,
            contradicted_value_claims: score.contradicted_value_claims,
            invalid_citations: score.proposal_counts.invalid_citations,
            unsupported_unknown_proposals: score.proposal_counts.unsupported_unknown,
            source_input_bytes: source.source_input_bytes,
            model_input_bytes: source.model_input_bytes,
        });
    }
    let observation = question_observation(question, source, score, is_metrics_eligible);
    Ok(QuestionResult {
        observation,
        is_complete,
        is_metrics_eligible,
        has_invalid_citations,
    })
}

fn question_observation(
    question: &crate::reader::experiment::schema::VisibleQuestion,
    source: SourceCollection,
    score: QuestionScore,
    is_metrics_eligible: bool,
) -> QuestionObservation {
    let status = if is_metrics_eligible {
        "complete"
    } else if source.attempts.is_empty() {
        "unavailable"
    } else {
        "incomplete"
    };
    let value_extraction_status = if !is_metrics_eligible {
        "incomplete"
    } else if score.proposal_counts.unsupported_unknown > 0 {
        "failed"
    } else {
        score.stage_status
    };
    QuestionObservation {
        question_id: question.id.clone(),
        status: status.to_owned(),
        value_extraction_status: value_extraction_status.to_owned(),
        known_claims: is_metrics_eligible.then_some(score.known_claims),
        value_extraction_covered_claims: is_metrics_eligible
            .then_some(score.value_extraction_covered_claims),
        missing_value_claims: is_metrics_eligible.then_some(score.missing_value_claims),
        contradicted_value_claims: is_metrics_eligible.then_some(score.contradicted_value_claims),
        invalid_citations: score.proposal_counts.invalid_citations,
        unmatched_proposals: score.proposal_counts.unmatched,
        non_affirmative_target_proposals: score.proposal_counts.non_affirmative,
        unsupported_unknown_proposals: score.proposal_counts.unsupported_unknown,
        temporally_inapplicable_proposals: score.proposal_counts.temporally_inapplicable,
        source_input_bytes: source.source_input_bytes,
        model_input_bytes: (!source.attempts.is_empty() && source.has_model_input_bytes)
            .then_some(source.model_input_bytes),
        invocations: source.attempts,
    }
}

struct RunQuestionsInput<'a> {
    prepared: &'a PreparedModelRun,
    control: &'a mneme_recall::inference::InvocationControl,
}

struct QuestionsResult {
    questions: Vec<QuestionObservation>,
    aggregate: Aggregate,
    revisions: std::collections::BTreeSet<String>,
    is_all_complete: bool,
    has_invalid_citations: bool,
}

fn run_questions(input: RunQuestionsInput<'_>) -> Result<QuestionsResult, String> {
    let RunQuestionsInput { prepared, control } = input;
    let fixture = &prepared.data.fixture;
    let mut result = QuestionsResult {
        questions: Vec::with_capacity(fixture.visible.questions.len()),
        aggregate: Aggregate::default(),
        revisions: std::collections::BTreeSet::new(),
        is_all_complete: prepared.planned_calls > 0,
        has_invalid_citations: false,
    };
    for question in &fixture.visible.questions {
        let (question_result, revision) = run_question(
            QuestionRunInput {
                prepared,
                question,
                control,
            },
            &mut result.aggregate,
        )?;
        result.revisions.insert(revision);
        result.is_all_complete &= question_result.is_complete;
        result.is_all_complete &= question_result.is_metrics_eligible;
        result.has_invalid_citations |= question_result.has_invalid_citations;
        result.questions.push(question_result.observation);
    }
    Ok(result)
}

struct QuestionRunInput<'a> {
    prepared: &'a PreparedModelRun,
    question: &'a crate::reader::experiment::schema::VisibleQuestion,
    control: &'a mneme_recall::inference::InvocationControl,
}

fn run_question(
    input: QuestionRunInput<'_>,
    aggregate: &mut Aggregate,
) -> Result<(QuestionResult, String), String> {
    let QuestionRunInput {
        prepared,
        question,
        control,
    } = input;
    let session = super::runner::QuestionWorkspace::open(&prepared.data.fixture, question)?;
    let revision = format!("{}:{}", session.revision.to_hex(), session.generation);
    let source = collect_source_invocations(prepared, &session, control, aggregate)?;
    let result = score_question(
        ScoreResultInput {
            fixture: &prepared.data.fixture,
            question,
            prepared,
            source,
        },
        aggregate,
    )?;
    Ok((result, revision))
}

fn finish_run(prepared: PreparedModelRun, questions: QuestionsResult) -> Result<Report, String> {
    let QuestionsResult {
        questions,
        aggregate,
        revisions,
        is_all_complete,
        has_invalid_citations,
    } = questions;
    let manifest = if prepared.planned_calls > 0 && is_all_complete {
        Some(build_manifest(ManifestInput {
            fixture: &prepared.data.fixture,
            fixture_digest: &prepared.manifest_fixture_digest,
            task_digest: &prepared.data.task_input_digest,
            corpus_digest: &prepared.data.authorized_corpus_digest,
            fixture_file_digest: &prepared.data.fixture_file_digest,
            scoring_key_digest: &prepared.data.scoring_key_digest,
            identity: &prepared.identity,
            limits: prepared.limits,
            calls: prepared.planned_calls,
            revisions: &revisions,
        })?)
    } else {
        None
    };
    let metrics = (is_all_complete && aggregate.known_claims > 0).then(|| aggregate.finish());
    Ok(Report {
        format: "mneme.extractor-experiment-report".to_owned(),
        version: 1,
        experiment_id: prepared.data.fixture.experiment_id.clone(),
        split: prepared.data.fixture.split,
        seed: prepared.data.fixture.seed,
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        status: if prepared.planned_calls == 0 {
            "unavailable"
        } else if is_all_complete {
            "complete"
        } else {
            "incomplete"
        }
        .to_owned(),
        reason: reason_for_run(RunReasonInput {
            planned_calls: prepared.planned_calls,
            is_all_complete,
            has_invalid_citations,
        }),
        task_input_digest: prepared.data.task_input_digest,
        authorized_corpus_digest: prepared.data.authorized_corpus_digest,
        fixture_file_digest: prepared.data.fixture_file_digest,
        scoring_key_digest: prepared.data.scoring_key_digest,
        semantic_support_status: "pending".to_owned(),
        extractor: Some(prepared.identity),
        manifest,
        metrics,
        questions,
    })
}

struct RunReasonInput {
    planned_calls: usize,
    is_all_complete: bool,
    has_invalid_citations: bool,
}

fn reason_for_run(input: RunReasonInput) -> Option<String> {
    let RunReasonInput {
        planned_calls,
        is_all_complete,
        has_invalid_citations,
    } = input;
    if planned_calls == 0 {
        Some("no time-eligible visible source was available to extract".to_owned())
    } else if has_invalid_citations {
        Some("one or more extraction citations were not exact source bytes; value-extraction metrics were withheld".to_owned())
    } else if !is_all_complete {
        Some("one or more supervised extraction calls did not complete with the pinned configuration".to_owned())
    } else {
        None
    }
}

fn run_prepared(
    root: &std::path::Path,
    data: FixtureData,
    config: &mneme_recall::inference::InvocationConfig,
    limits: Limits,
    control: &mneme_recall::inference::InvocationControl,
) -> Result<Report, String> {
    let prepared = prepare_run(root, data, config, limits)?;
    let questions = run_questions(RunQuestionsInput {
        prepared: &prepared,
        control,
    })?;
    finish_run(prepared, questions)
}

/// Invoke consolidation's actual model extractor only on time-eligible visible
/// source bytes. No question, label, expected value, or cross-scope source is
/// included in an extractor request.
pub fn run(
    root: &std::path::Path,
    fixture_file: &str,
    options: &Options<'_>,
    control: &mneme_recall::inference::InvocationControl,
) -> Result<Report, String> {
    let data = load_fixture_data(root, fixture_file)?;
    let Some(config) = options.model else {
        if options.limits.is_some() {
            return Err("extractor limits were supplied without a model worker".to_owned());
        }
        return Ok(unavailable_report(data));
    };
    let limits = options
        .limits
        .ok_or_else(|| "extractor worker requires explicit finite limits".to_owned())?;
    run_prepared(root, data, config, limits, control)
}

struct SourceProposal {
    event_id: String,
    claim: mneme_consolidation::proposals::ExtractedClaim,
    citation_valid: bool,
}

#[derive(Default)]
struct ProposalCounts {
    unmatched: usize,
    non_affirmative: usize,
    unsupported_unknown: usize,
    temporally_inapplicable: usize,
    invalid_citations: usize,
}

fn map_proposals(
    proposals: &[SourceProposal],
    expected: &crate::reader::experiment::schema::QuestionExpectation,
    target_entity: mneme_core::RecordId,
    valid_at_ns: i64,
) -> (
    Vec<crate::interpretation::ExtractionCandidate>,
    ProposalCounts,
) {
    let mut candidates = Vec::with_capacity(proposals.len());
    let mut counts = ProposalCounts::default();
    for proposal in proposals {
        let claim = &proposal.claim;
        if !proposal.citation_valid {
            counts.invalid_citations = counts.invalid_citations.saturating_add(1);
        }
        if claim.subject != target_entity {
            counts.unmatched = counts.unmatched.saturating_add(1);
            continue;
        }
        if !valid_time_matches(claim.valid_time, valid_at_ns) {
            counts.temporally_inapplicable = counts.temporally_inapplicable.saturating_add(1);
            continue;
        }
        if matches!(
            &expected.label,
            crate::receipts::ExpectedLabel::Unknown { .. }
        ) {
            if claim.stance == mneme_consolidation::ProposalStance::Affirm {
                counts.unsupported_unknown = counts.unsupported_unknown.saturating_add(1);
            }
            continue;
        }
        if !matches!(
            &expected.label,
            crate::receipts::ExpectedLabel::Known { .. }
        ) {
            continue;
        }
        let is_evidence_match = expected.evidence.iter().any(|evidence| {
            evidence.span.event_id == proposal.event_id
                && claim.span.start() <= evidence.span.end
                && evidence.span.start <= claim.span.end()
        });
        if !is_evidence_match {
            counts.unmatched = counts.unmatched.saturating_add(1);
            continue;
        }
        if claim.stance != mneme_consolidation::ProposalStance::Affirm {
            counts.non_affirmative = counts.non_affirmative.saturating_add(1);
            continue;
        }
        if !proposal.citation_valid {
            continue;
        }
        // The extractor never receives the private predicate vocabulary. A
        // subject/evidence match permits measuring value coverage, not
        // declaring that the predicted relation is semantically supported.
        candidates.push(crate::interpretation::ExtractionCandidate {
            claim_id: expected.claim_id.clone(),
            value: value_text(&claim.value),
            event_id: proposal.event_id.clone(),
            start: claim.span.start(),
            end: claim.span.end(),
            quote: claim.quote.clone(),
        });
    }
    (candidates, counts)
}

fn valid_time_matches(time: mneme_core::ValidTime, at_ns: i64) -> bool {
    match time {
        mneme_core::ValidTime::Unknown => true,
        mneme_core::ValidTime::Bounded { start, end } => {
            start.is_none_or(|start| at_ns >= start.nanos())
                && end.is_none_or(|end| at_ns <= end.nanos())
        }
    }
}

fn value_text(value: &mneme_core::Value) -> String {
    if let Some(text) = value.as_string() {
        return text.to_owned();
    }
    if let Some(boolean) = value.as_boolean() {
        return boolean.to_string();
    }
    if let Some(integer) = value.as_integer() {
        return integer.to_string();
    }
    value.to_text()
}

fn entity_handle(id: &str) -> String {
    format!("entity-{id}")
}

pub(super) fn entity_handles(
    fixture: &crate::reader::experiment::schema::Fixture,
) -> Result<Vec<mneme_consolidation::proposals::EntityHandle>, String> {
    let mut seen_ids = std::collections::BTreeSet::new();
    fixture
        .visible
        .entities
        .iter()
        .map(|entity| {
            let digest = mneme_core::ContentDigest::of_source_bytes(
                format!("mneme-extractor-entity/v1\0{}", entity.id).as_bytes(),
            );
            let mut bytes = [0_u8; 16];
            bytes.copy_from_slice(&digest.as_bytes()[..16]);
            let record_id = mneme_core::RecordId::from_bytes(bytes);
            if !seen_ids.insert(record_id) {
                return Err("visible entity handles collide after host resolution".to_owned());
            }
            Ok(mneme_consolidation::proposals::EntityHandle {
                handle: entity_handle(&entity.id),
                label: entity.name.clone(),
                record_id,
            })
        })
        .collect()
}

#[derive(Default)]
struct UsageAccumulator {
    count: usize,
    all_available: bool,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    total_tokens: Option<u64>,
}

impl UsageAccumulator {
    fn add(&mut self, usage: &super::adapter::UsageObservation) {
        if self.count == 0 {
            self.all_available = true;
            self.prompt_tokens = Some(0);
            self.completion_tokens = Some(0);
            self.total_tokens = Some(0);
        }
        self.count = self.count.saturating_add(1);
        self.all_available &= usage.available;
        self.prompt_tokens = sum_optional(self.prompt_tokens, usage.prompt_tokens);
        self.completion_tokens = sum_optional(self.completion_tokens, usage.completion_tokens);
        self.total_tokens = sum_optional(self.total_tokens, usage.total_tokens);
    }

    fn finish(self) -> super::adapter::UsageObservation {
        super::adapter::UsageObservation {
            available: self.count > 0 && self.all_available,
            prompt_tokens: self.prompt_tokens,
            completion_tokens: self.completion_tokens,
            total_tokens: self.total_tokens,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct QuestionMetrics {
    known_claims: usize,
    value_extraction_covered_claims: usize,
    missing_value_claims: usize,
    contradicted_value_claims: usize,
    invalid_citations: usize,
    unsupported_unknown_proposals: usize,
    source_input_bytes: u64,
    model_input_bytes: u64,
}

#[derive(Default)]
struct Aggregate {
    known_claims: usize,
    value_extraction_covered_claims: usize,
    missing_value_claims: usize,
    contradicted_value_claims: usize,
    invalid_citations: usize,
    unsupported_unknown_proposals: usize,
    total_proposals: usize,
    source_input_bytes: u64,
    model_input_bytes: u64,
    elapsed_millis: u128,
    usage: UsageAccumulator,
}

impl Aggregate {
    fn add(&mut self, attempt: &mneme_consolidation::proposals::ExtractorAttempt) {
        self.elapsed_millis = self
            .elapsed_millis
            .saturating_add(attempt.elapsed.as_millis());
        self.total_proposals = self.total_proposals.saturating_add(attempt.claims.len());
        self.usage.add(&usage_observation(&attempt.usage));
    }

    fn add_question(&mut self, metrics: QuestionMetrics) {
        self.known_claims = self.known_claims.saturating_add(metrics.known_claims);
        self.value_extraction_covered_claims = self
            .value_extraction_covered_claims
            .saturating_add(metrics.value_extraction_covered_claims);
        self.missing_value_claims = self
            .missing_value_claims
            .saturating_add(metrics.missing_value_claims);
        self.contradicted_value_claims = self
            .contradicted_value_claims
            .saturating_add(metrics.contradicted_value_claims);
        self.invalid_citations = self
            .invalid_citations
            .saturating_add(metrics.invalid_citations);
        self.unsupported_unknown_proposals = self
            .unsupported_unknown_proposals
            .saturating_add(metrics.unsupported_unknown_proposals);
        self.source_input_bytes = self
            .source_input_bytes
            .saturating_add(metrics.source_input_bytes);
        self.model_input_bytes = self
            .model_input_bytes
            .saturating_add(metrics.model_input_bytes);
    }

    fn finish(self) -> Metrics {
        Metrics {
            known_claims: self.known_claims,
            value_extraction_covered_claims: self.value_extraction_covered_claims,
            missing_value_claims: self.missing_value_claims,
            contradicted_value_claims: self.contradicted_value_claims,
            invalid_citations: self.invalid_citations,
            unsupported_unknown_proposals: self.unsupported_unknown_proposals,
            total_proposals: self.total_proposals,
            source_input_bytes: self.source_input_bytes,
            model_input_bytes: self.model_input_bytes,
            elapsed_millis: self.elapsed_millis,
            usage: self.usage.finish(),
        }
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

fn sum_optional(total: Option<u64>, value: Option<u64>) -> Option<u64> {
    total
        .zip(value)
        .map(|(left, right)| left.saturating_add(right))
}

fn validate_limits(limits: Limits) -> Result<(), String> {
    if limits.max_model_calls == 0 || limits.max_model_calls > MAX_MODEL_CALLS {
        return Err(format!(
            "extractor call bound must be between 1 and {MAX_MODEL_CALLS}"
        ));
    }
    if limits.invocation.max_input_bytes == 0
        || limits.invocation.max_input_bytes > mneme_recall::inference::MAX_INVOCATION_INPUT_BYTES
        || limits.invocation.max_output_bytes == 0
        || limits.invocation.max_output_bytes > mneme_recall::inference::MAX_INVOCATION_OUTPUT_BYTES
        || limits.invocation.max_wall_time.is_zero()
        || limits.invocation.max_wall_time > mneme_recall::inference::MAX_INVOCATION_WALL_TIME
    {
        return Err("extractor invocation limits are outside shared inference bounds".to_owned());
    }
    Ok(())
}

struct ManifestInput<'a> {
    fixture: &'a crate::reader::experiment::schema::Fixture,
    fixture_digest: &'a str,
    task_digest: &'a str,
    corpus_digest: &'a str,
    fixture_file_digest: &'a str,
    scoring_key_digest: &'a str,
    identity: &'a Identity,
    limits: Limits,
    calls: usize,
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
        identity,
        limits,
        calls,
        revisions,
    } = input;
    let time_bound = limits
        .invocation
        .max_wall_time
        .as_millis()
        .saturating_mul(calls.max(1) as u128);
    let input_bound = limits
        .invocation
        .max_input_bytes
        .saturating_mul(calls.max(1));
    let reader = crate::runmanifest::ReaderDescriptor {
        identity: EXTRACTOR_READER_IDENTITY.to_owned(),
        source_revision: "not-applicable".to_owned(),
        instructions_digest: super::runner::digest_text(EXTRACTOR_READER_IDENTITY.as_bytes()),
        model_configuration_digest: None,
        context_budget_bytes: input_bound,
        temperature: "not-applicable".to_owned(),
    };
    let manifest = crate::runmanifest::RunManifest {
        format: crate::runmanifest::RUN_MANIFEST_FORMAT.to_owned(),
        version: crate::runmanifest::RUN_SCHEMA_VERSION,
        run_id: format!(
            "{}:{}:source-only-extraction:{}",
            fixture.experiment_id,
            fixture.split.name(),
            task_digest
        ),
        run_kind: crate::runmanifest::RunKind::ModelExperiment,
        fixture_manifest_digest: fixture_digest.to_owned(),
        backend: crate::runmanifest::BackendAdapterDescriptor {
            format: crate::runmanifest::BACKEND_ADAPTER_FORMAT.to_owned(),
            version: crate::runmanifest::RUN_SCHEMA_VERSION,
            adapter: identity.adapter_id.clone(),
            source_revision: identity.extractor_revision.clone(),
            license: "unresolved".to_owned(),
            availability: crate::runmanifest::BackendAvailability::Available,
            capabilities: vec!["source-only-proposal-generation".to_owned()],
            max_items: calls,
            max_context_bytes: input_bound,
            max_time_ms: time_bound,
        },
        reader,
        split: fixture.split.name().to_owned(),
        seed: fixture.seed,
        max_time_ms: time_bound,
        notes: Some(format!(
            "extractor config {}; task {task_digest}; authorized corpus {corpus_digest}; \
             fixture file {fixture_file_digest}; private scoring key {scoring_key_digest}; \
             no reader invoked; exact source revision/generation pairs {}; per-call bounds \
             input/output {}/{} bytes, wall {} ms; no raw model input/output retained",
            identity.configuration_digest,
            revisions.iter().cloned().collect::<Vec<_>>().join(","),
            limits.invocation.max_input_bytes,
            limits.invocation.max_output_bytes,
            limits.invocation.max_wall_time.as_millis(),
        )),
    };
    manifest.validate()?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY_EXTRACTOR_WORKER: &str = r#"
IFS= read -r request || true
printf '%s' '{"model":"fixture-extractor","choices":[{"finish_reason":"stop","message":{"content":"{\"schema\":\"mneme.extractor-output/v1\",\"claims\":[]}"}}]}'
"#;

    fn fixture_root() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
    }

    fn worker_config() -> mneme_recall::inference::InvocationConfig {
        mneme_recall::inference::InvocationConfig {
            descriptor: mneme_recall::inference::ModelDescriptor {
                adapter_id: "test-scripted-extractor".to_owned(),
                adapter_version: "test-only-v1".to_owned(),
                model_id: "fixture-extractor".to_owned(),
                model_revision: "scripted-empty-extraction".to_owned(),
                artifact_digest: mneme_recall::inference::input_digest(b"empty-extractor-test"),
                tokenizer_id: "fixture-tokenizer".to_owned(),
                tokenizer_digest: mneme_recall::inference::input_digest(b"fixture-tokenizer"),
                prompt_template_digest:
                    mneme_consolidation::model_extractor::ModelExtractor::prompt_template_digest(),
                output_schema_digest:
                    mneme_consolidation::model_extractor::ModelExtractor::output_schema_digest(),
                settings_digest:
                    mneme_consolidation::model_extractor::ModelExtractor::settings_digest(),
            },
            worker: mneme_recall::inference::WorkerCommand {
                executable: std::path::PathBuf::from("/bin/sh"),
                args: vec![
                    std::ffi::OsString::from("-c"),
                    std::ffi::OsString::from(EMPTY_EXTRACTOR_WORKER),
                ],
            },
        }
    }

    #[test]
    fn source_only_model_runner_executes_bounded_calls_without_question_or_label_inputs() {
        assert!(!EMPTY_EXTRACTOR_WORKER.contains("SQLite"));
        assert!(!EMPTY_EXTRACTOR_WORKER.contains("PostgreSQL"));
        assert!(!EMPTY_EXTRACTOR_WORKER.contains("Dana"));
        let root = fixture_root();
        let control = mneme_recall::inference::InvocationControl::new();
        let report = run(
            &root,
            "evaluation/reader-experiment.json",
            &Options {
                model: Some(&worker_config()),
                limits: Some(Limits {
                    invocation: mneme_recall::inference::InvocationLimits {
                        max_input_bytes: 64 * 1_024,
                        max_output_bytes: 8_192,
                        max_wall_time: std::time::Duration::from_secs(2),
                    },
                    max_model_calls: 64,
                }),
            },
            &control,
        )
        .expect("executed source-only extraction experiment");
        assert_eq!(
            report.run_kind,
            crate::runmanifest::RunKind::ModelExperiment
        );
        assert_eq!(report.status, "complete");
        let metrics = report
            .metrics
            .as_ref()
            .expect("all supervised calls complete");
        assert!(metrics.known_claims > 0);
        assert_eq!(metrics.value_extraction_covered_claims, 0);
        assert_eq!(metrics.missing_value_claims, metrics.known_claims);
        assert_eq!(metrics.contradicted_value_claims, 0);
        assert!(metrics.model_input_bytes > 0);
        assert_eq!(report.semantic_support_status, "pending");
        assert!(report.fixture_file_digest.starts_with("sha256:"));
        assert!(report.scoring_key_digest.starts_with("sha256:"));
        let manifest = report
            .manifest
            .as_ref()
            .expect("complete extractor manifest");
        assert_eq!(manifest.backend.license, "unresolved");
        let notes = manifest.notes.as_deref().expect("identity notes");
        assert!(notes.contains(&report.fixture_file_digest));
        assert!(notes.contains(&report.scoring_key_digest));
        let original_source_calls: Vec<_> = report
            .questions
            .iter()
            .flat_map(|question| &question.invocations)
            .filter(|invocation| invocation.event_id == "event-storage-original")
            .collect();
        assert!(original_source_calls.len() > 1);
        assert!(
            original_source_calls
                .iter()
                .all(|invocation| invocation.input_bytes.is_some())
        );
        assert!(
            original_source_calls
                .iter()
                .all(|invocation| invocation.observed_output_digest.is_some())
        );
        assert!(
            original_source_calls
                .iter()
                .all(|invocation| invocation.input_digest == original_source_calls[0].input_digest)
        );
        let serialized = serde_json::to_string(&report).expect("content-free extractor report");
        assert!(!serialized.contains("SQLite"));
        assert!(!serialized.contains("PostgreSQL"));
        assert!(!serialized.contains("Dana"));
    }

    #[test]
    fn incomplete_extraction_rows_withhold_value_score_fields() {
        let root = fixture_root();
        let control = mneme_recall::inference::InvocationControl::new();
        control.cancel();
        let report = run(
            &root,
            "evaluation/reader-experiment.json",
            &Options {
                model: Some(&worker_config()),
                limits: Some(Limits {
                    invocation: mneme_recall::inference::InvocationLimits {
                        max_input_bytes: 64 * 1_024,
                        max_output_bytes: 8_192,
                        max_wall_time: std::time::Duration::from_secs(2),
                    },
                    max_model_calls: 64,
                }),
            },
            &control,
        )
        .expect("canceled extractor run is reported");
        assert_eq!(report.status, "incomplete");
        assert!(report.metrics.is_none());
        assert!(report.questions.iter().all(|question| {
            question.status == "incomplete"
                && question.value_extraction_status == "incomplete"
                && question.known_claims.is_none()
                && question.value_extraction_covered_claims.is_none()
                && question.missing_value_claims.is_none()
                && question.contradicted_value_claims.is_none()
                && question
                    .invocations
                    .iter()
                    .all(|invocation| invocation.status == "cancelled")
        }));
    }

    fn known_correction_case() -> (
        crate::reader::experiment::schema::Fixture,
        crate::reader::experiment::schema::QuestionExpectation,
        crate::reader::experiment::schema::VisibleQuestion,
        mneme_core::RecordId,
    ) {
        let fixture = crate::reader::experiment::schema::Fixture::load(
            &fixture_root(),
            "evaluation/reader-experiment.json",
        )
        .expect("authored reader fixture");
        let expected = fixture
            .private
            .expectations
            .iter()
            .find(|expected| {
                expected
                    .evidence
                    .iter()
                    .any(|evidence| evidence.span.event_id == "event-storage-correction")
            })
            .expect("correction-backed known label")
            .clone();
        let question = fixture
            .visible
            .questions
            .iter()
            .find(|question| question.id == expected.question_id)
            .expect("correction question")
            .clone();
        let target = entity_handles(&fixture)
            .expect("visible entity handles")
            .into_iter()
            .find(|entity| entity.handle == entity_handle(&expected.entity_id))
            .expect("matching visible entity")
            .record_id;
        (fixture, expected, question, target)
    }

    fn source_proposal(
        fixture: &crate::reader::experiment::schema::Fixture,
        target: mneme_core::RecordId,
        event_id: &str,
        span: mneme_core::SourceSpan,
        value: &str,
        valid_time: mneme_core::ValidTime,
        citation_valid: bool,
    ) -> SourceProposal {
        let event = fixture
            .visible
            .sources
            .iter()
            .find(|event| event.id == event_id)
            .expect("proposal source event");
        let bytes =
            mneme_core::base64::decode(&event.source_bytes_base64).expect("authored source bytes");
        let quote = super::super::runner::exact_source_str(&bytes, span)
            .expect("exact source span")
            .to_owned();
        SourceProposal {
            event_id: event_id.to_owned(),
            claim: mneme_consolidation::proposals::ExtractedClaim {
                claim_id: "untrusted-model-claim-id".to_owned(),
                subject: target,
                predicate: "model-does-not-receive-private-predicate".to_owned(),
                value: mneme_core::Value::string(value.to_owned()),
                span,
                quote,
                stance: mneme_consolidation::ProposalStance::Affirm,
                valid_time,
                uncertainty: None,
            },
            citation_valid,
        }
    }

    #[test]
    fn extraction_matches_subject_and_evidence_without_guessing_predicate_or_scoring_superseded_source()
    -> Result<(), String> {
        let (fixture, expected, question, target) = known_correction_case();
        let value = match &expected.label {
            crate::receipts::ExpectedLabel::Known { value } => value,
            _ => return Err("correction fixture label must be known".to_owned()),
        };
        let evidence = expected
            .evidence
            .iter()
            .find(|evidence| evidence.span.event_id == "event-storage-correction")
            .expect("correction evidence");
        let current_span = mneme_core::SourceSpan::new(evidence.span.start, evidence.span.end)
            .expect("authored correction span");
        let current = source_proposal(
            &fixture,
            target,
            &evidence.span.event_id,
            current_span,
            value,
            mneme_core::ValidTime::Unknown,
            true,
        );
        let original = fixture
            .visible
            .sources
            .iter()
            .find(|event| event.id == "event-storage-original")
            .expect("superseded source");
        let original_bytes = mneme_core::base64::decode(&original.source_bytes_base64)
            .expect("superseded source bytes");
        let original_span = mneme_core::SourceSpan::new(
            0,
            u64::try_from(original_bytes.len()).expect("source length") - 1,
        )
        .expect("full original source span");
        let superseded = source_proposal(
            &fixture,
            target,
            &original.id,
            original_span,
            "value-from-superseded-source",
            mneme_core::ValidTime::Unknown,
            true,
        );
        let (candidates, counts) = map_proposals(
            &[current, superseded],
            &expected,
            target,
            question.valid_at_ns,
        );
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].value, *value);
        assert_eq!(counts.unmatched, 1);
        let history = crate::reader::experiment::schema::scoring_history(&fixture, &question)
            .expect("private scoring history");
        let evaluation = crate::interpretation::evaluate_case(
            &history,
            &crate::interpretation::StageCase {
                history_file: "source-only-extraction-regression".to_owned(),
                extraction: candidates,
                retrieval: Vec::new(),
                answer: crate::interpretation::ReaderAnswer {
                    claim_id: expected.claim_id,
                    value: None,
                    citations: Vec::new(),
                },
                oracle_answer: None,
                context_budget_bytes: None,
            },
        )
        .expect("evaluate selected extraction evidence");
        assert!(evaluation.extraction.missing.is_empty());
        assert!(evaluation.extraction.contradicted.is_empty());
        assert_eq!(
            evaluation.extraction.stage.status,
            crate::interpretation::StageStatus::Passed
        );
        Ok(())
    }

    #[test]
    fn extraction_requires_exact_citation_and_question_time_before_scoring() -> Result<(), String> {
        let (fixture, expected, question, target) = known_correction_case();
        let evidence = expected
            .evidence
            .iter()
            .find(|evidence| evidence.span.event_id == "event-storage-correction")
            .expect("correction evidence");
        let span = mneme_core::SourceSpan::new(evidence.span.start, evidence.span.end)
            .expect("authored correction span");
        let value = match &expected.label {
            crate::receipts::ExpectedLabel::Known { value } => value.as_str(),
            _ => return Err("correction fixture label must be known".to_owned()),
        };
        let future_time = mneme_core::ValidTime::Bounded {
            start: Some(mneme_core::Timestamp::from_nanos(
                question.valid_at_ns.saturating_add(1),
            )),
            end: None,
        };
        let temporally_inapplicable = source_proposal(
            &fixture,
            target,
            &evidence.span.event_id,
            span,
            value,
            future_time,
            true,
        );
        let invalid_citation = source_proposal(
            &fixture,
            target,
            &evidence.span.event_id,
            span,
            value,
            mneme_core::ValidTime::Unknown,
            false,
        );
        let (candidates, counts) = map_proposals(
            &[temporally_inapplicable, invalid_citation],
            &expected,
            target,
            question.valid_at_ns,
        );
        assert!(candidates.is_empty());
        assert_eq!(counts.temporally_inapplicable, 1);
        assert_eq!(counts.invalid_citations, 1);
        Ok(())
    }
}
