//! Executed evaluation over a committed synthetic history.
//!
//! A fixture case declares a synthetic history, the recall modes and the
//! request limits. The runner commits the history into a scratch workspace
//! through the production store and memory builders — sources with their exact
//! bytes, evidence pinned to those source revisions, proposed claims, and an
//! accepting decision in a second batch — and then asks every history question
//! of production recall. The [`crate::reader`] deterministic reader answers
//! from what recall returned, and is replayed against the history's authored
//! evidence for an oracle run. The scorer in [`crate::interpretation`] turns
//! those answers into retrieval and reading stage verdicts.
//!
//! Nothing in this module is authored per question: counts, context bytes,
//! elapsed time, run manifests and comparison scores are measured here, and a
//! fixture expectation can only be satisfied by a run that actually executed.

/// The principal of every ingestion commit and accepting decision.
const ACTOR: &str = "evaluation-runner";
/// Records one executed history may commit per role. Histories are authored
/// fixtures, so the bound is a fixed, readable limit rather than a guess.
const MAX_HISTORY_RECORDS: usize = 16;
/// The context construction protocol every executed mode uses.
pub(crate) const CONTEXT_BUILDER: &str = "mneme-recall/excerpt-packing-v1";
/// The unit the reader counts context in.
pub(crate) const TOKENIZER: &str = "utf8-bytes-v1";
/// The scoring protocol: exact value match plus a citation on the authored span.
pub(crate) const SCORING_PROTOCOL: &str = "exact-match+authored-span/v1";
/// The only tool an executed run permits.
pub(crate) const PERMITTED_TOOL: &str = "recall";

/// One executed run's request limits, declared by the fixture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Limits {
    pub max_items: usize,
    pub max_context_bytes: usize,
    pub max_quote_bytes: usize,
    pub max_time_ms: u128,
}

/// One recall mode set the executed run exercises in-process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Mode {
    NoMemory,
    Lexical,
    Vector,
    LexicalStructured,
}

impl Mode {
    /// Fixture name, baseline label and report name.
    pub const fn name(self) -> &'static str {
        match self {
            Mode::NoMemory => "no-memory",
            Mode::Lexical => "lexical",
            Mode::Vector => "vector",
            Mode::LexicalStructured => "lexical-structured",
        }
    }

    /// The baseline family this mode evidences.
    pub const fn family(self) -> crate::comparisons::BaselineFamily {
        match self {
            Mode::NoMemory => crate::comparisons::BaselineFamily::NoMemory,
            Mode::Lexical => crate::comparisons::BaselineFamily::LexicalRawEpisode,
            Mode::Vector => crate::comparisons::BaselineFamily::Vector,
            Mode::LexicalStructured => crate::comparisons::BaselineFamily::StructuredPlusSearch,
        }
    }

    /// The recall modes the request asks production recall for.
    fn recall_modes(self) -> std::collections::BTreeSet<mneme_recall::Mode> {
        match self {
            Mode::NoMemory => std::collections::BTreeSet::new(),
            Mode::Lexical => std::collections::BTreeSet::from([mneme_recall::Mode::Lexical]),
            Mode::Vector => std::collections::BTreeSet::from([mneme_recall::Mode::Vector]),
            Mode::LexicalStructured => std::collections::BTreeSet::from([
                mneme_recall::Mode::Lexical,
                mneme_recall::Mode::Structured,
            ]),
        }
    }

    /// The recall mode reports this mode set must observe.
    fn recall_names(self) -> Vec<&'static str> {
        match self {
            Mode::NoMemory => Vec::new(),
            Mode::Lexical => vec!["lexical"],
            Mode::Vector => vec!["vector"],
            Mode::LexicalStructured => vec!["lexical", "structured"],
        }
    }
}

/// Where one measured question's outcome belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The reading stage passed.
    Correct,
    /// The retrieved context did not support the answer; oracle evidence did.
    RetrievalMiss,
    /// The reader failed even with the authored evidence.
    ReadingFailure,
    /// The label is not scored.
    Unscored,
}

impl Verdict {
    /// Stable report name.
    pub const fn name(self) -> &'static str {
        match self {
            Verdict::Correct => "correct",
            Verdict::RetrievalMiss => "retrieval-miss",
            Verdict::ReadingFailure => "reading-failure",
            Verdict::Unscored => "unscored",
        }
    }
}

/// One question's measured outcome in one mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct QuestionRecord {
    pub question: String,
    pub claim: String,
    /// Whether the label is scored (known or unknown, not unscored).
    pub is_scored: bool,
    pub verdict: Verdict,
    /// The reader's value; `None` is an explicit unknown.
    pub answer: Option<String>,
    pub retrieval: crate::interpretation::StageResult,
    pub reading: crate::interpretation::StageResult,
    pub oracle: crate::interpretation::StageResult,
    /// Bytes of candidate text the reader received for this question.
    pub context_bytes: u64,
    pub citations: usize,
    pub citations_inside_sources: bool,
    /// One line per candidate recall returned: kind, record, the scope the
    /// scratch workspace committed it under, span and text prefix.
    pub context: Vec<String>,
}

/// One question's oracle replay.
///
/// The oracle run does not depend on a recall mode, so it is measured once and
/// replayed into every mode's scorer input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OracleRecord {
    pub question: String,
    pub claim: String,
    /// The label requires an explicit unknown answer, so it is not part of
    /// oracle accuracy over answerable known questions.
    pub expects_unknown: bool,
    /// The reader's reading verdict against the authored evidence.
    pub stage: crate::interpretation::StageResult,
    /// The authored evidence covered the label (unscored for unknown labels).
    pub retrieval: crate::interpretation::StageResult,
    pub answer: Option<String>,
    pub citations: usize,
    pub citations_inside_sources: bool,
}

/// One mode's measured run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ModeRun {
    pub mode: Mode,
    pub manifest: crate::runmanifest::RunManifest,
    /// Index versions the recall mode reports for this mode set.
    pub index_versions: Vec<String>,
    /// Candidate text bytes the reader received over the scored questions.
    pub context_bytes: u64,
    pub elapsed_ms: u128,
    pub questions: Vec<QuestionRecord>,
}

impl ModeRun {
    /// Scored questions (known and unknown labels).
    pub fn scored(&self) -> u64 {
        metric_count(
            self.questions
                .iter()
                .filter(|record| record.is_scored)
                .count(),
        )
    }

    /// Correct answers, counted by a passed reading stage.
    pub fn correct(&self) -> u64 {
        metric_count(
            self.questions
                .iter()
                .filter(|record| record.verdict == Verdict::Correct)
                .count(),
        )
    }

    /// Questions the retrieved context could not support although the oracle
    /// run answered them.
    pub fn retrieval_misses(&self) -> u64 {
        metric_count(
            self.questions
                .iter()
                .filter(|record| record.verdict == Verdict::RetrievalMiss)
                .count(),
        )
    }

    /// Questions the reader failed even with the authored evidence.
    pub fn reading_failures(&self) -> u64 {
        metric_count(
            self.questions
                .iter()
                .filter(|record| record.verdict == Verdict::ReadingFailure)
                .count(),
        )
    }

    /// Whether every cited span of every answer is the exact source bytes.
    pub fn all_citations_inside_sources(&self) -> bool {
        self.questions
            .iter()
            .all(|record| record.citations_inside_sources)
    }
}

/// One executed run over one synthetic history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Run {
    pub history_id: String,
    /// The scope the recall requests asked for.
    pub scope: String,
    /// The scope the history was committed under; it never follows a case
    /// override, so a request outside it must see nothing.
    pub commit_scope: String,
    /// `sha256:` of the exact history file bytes.
    pub history_digest: String,
    /// Digest of the adapter-visible task input, excluding private labels.
    pub task_input_digest: String,
    /// `sha256:` of the fixture manifest the history belongs to.
    pub fixture_digest: String,
    /// `sha256:` over the history's ordered event identities and digests.
    pub corpus_digest: String,
    /// The scratch workspace revision every request was pinned to.
    pub revision: String,
    pub generation: u64,
    pub scored_questions: u64,
    /// Known claims that declare authored evidence.
    pub answerable_known: u64,
    pub oracle: Vec<OracleRecord>,
    pub modes: Vec<ModeRun>,
}

impl Run {
    /// The mode run for one fixture name.
    pub fn mode(&self, name: &str) -> Option<&ModeRun> {
        self.modes.iter().find(|run| run.mode.name() == name)
    }

    /// Oracle readings that passed over answerable known questions.
    pub fn oracle_correct(&self) -> u64 {
        metric_count(
            self.oracle
                .iter()
                .filter(|record| {
                    !record.expects_unknown
                        && record.stage.status == crate::interpretation::StageStatus::Passed
                })
                .count(),
        )
    }

    /// Whether every cited span inside this run is the exact source bytes.
    pub fn all_citations_inside_sources(&self) -> bool {
        self.modes.iter().all(ModeRun::all_citations_inside_sources)
            && self
                .oracle
                .iter()
                .all(|record| record.citations_inside_sources)
    }

    /// Whether every run manifest names the history, its mode and the scratch
    /// workspace revision the requests were pinned to.
    pub fn manifests_bind_workspace(&self) -> bool {
        self.modes.iter().all(|run| {
            run.manifest.run_id == manifest_run_id(&self.history_id, run.mode, &self.revision)
                && run.manifest.fixture_manifest_digest == self.fixture_digest
        })
    }

    /// The measured baseline runs, one per executed mode.
    pub fn baseline_runs(&self) -> Result<Vec<crate::comparisons::BaselineRun>, String> {
        let mut runs = Vec::with_capacity(self.modes.len());
        for mode in &self.modes {
            let context_bytes = usize::try_from(mode.context_bytes)
                .map_err(|_| "measured context bytes exceed the metric bound".to_owned())?;
            let cases = usize::try_from(mode.scored())
                .map_err(|_| "measured case count exceeds the metric bound".to_owned())?;
            let correct = usize::try_from(mode.correct())
                .map_err(|_| "measured correct count exceeds the metric bound".to_owned())?;
            runs.push(crate::comparisons::BaselineRun {
                family: mode.mode.family(),
                ablation: None,
                manifest: mode.manifest.clone(),
                task_input_digest: self.task_input_digest.clone(),
                authorized_corpus_digest: self.corpus_digest.clone(),
                context_builder: CONTEXT_BUILDER.to_owned(),
                tokenizer: TOKENIZER.to_owned(),
                scoring_protocol: SCORING_PROTOCOL.to_owned(),
                permitted_tools: vec![PERMITTED_TOOL.to_owned()],
                metrics: crate::comparisons::BaselineMetrics {
                    cases,
                    correct,
                    context_bytes,
                    elapsed_ms: mode.elapsed_ms,
                },
            });
        }
        Ok(runs)
    }
}

/// The part of a fixture case that declares what to run.
pub(crate) struct RunSpec<'a> {
    pub history_file: &'a str,
    /// Scope to request; defaults to the history's own scope.
    pub scope: Option<&'a str>,
    pub modes: &'a [Mode],
    pub limits: Limits,
    /// Development and held-out runs form separate comparison conditions.
    pub split: &'a str,
    pub seed: u64,
}

/// One `evaluation/harness` executed case.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HarnessSpec {
    pub history_file: String,
    pub scope: Option<String>,
    pub modes: Vec<Mode>,
    pub limits: Limits,
    #[serde(default = "default_split")]
    pub split: String,
    #[serde(default)]
    pub seed: u64,
    pub expectation: HarnessExpectation,
}

impl HarnessSpec {
    /// The run declaration this case carries.
    pub fn run_spec(&self) -> RunSpec<'_> {
        RunSpec {
            history_file: &self.history_file,
            scope: self.scope.as_deref(),
            modes: &self.modes,
            limits: self.limits,
            split: &self.split,
            seed: self.seed,
        }
    }
}

/// The exact counts an executed harness case is compared with.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct HarnessExpectation {
    pub scored_questions: u64,
    pub answerable_known: u64,
    pub oracle_correct: u64,
    #[serde(default = "std::collections::BTreeMap::new")]
    pub per_mode: std::collections::BTreeMap<String, ModeExpectation>,
    pub citations_inside_sources: bool,
    pub manifest_binds_workspace: bool,
}

/// One mode's exact expected outcomes.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ModeExpectation {
    pub correct: u64,
    pub retrieval_misses: u64,
    pub reading_failures: u64,
}

/// One `evaluation/baselines` executed case.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BaselineSpec {
    pub history_file: String,
    pub scope: Option<String>,
    pub modes: Vec<Mode>,
    pub limits: Limits,
    #[serde(default = "default_split")]
    pub split: String,
    #[serde(default)]
    pub seed: u64,
    pub expected: Vec<crate::comparisons::BaselineFamily>,
    pub expectation: BaselineExpectation,
}

impl BaselineSpec {
    /// The run declaration this case carries.
    pub fn run_spec(&self) -> RunSpec<'_> {
        RunSpec {
            history_file: &self.history_file,
            scope: self.scope.as_deref(),
            modes: &self.modes,
            limits: self.limits,
            split: &self.split,
            seed: self.seed,
        }
    }
}

/// The exact comparison an executed baseline case is compared with.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BaselineExpectation {
    pub groups: usize,
    pub available_per_group: Option<usize>,
    #[serde(default = "Vec::new")]
    pub labels: Vec<String>,
    #[serde(default = "Vec::new")]
    pub missing: Vec<String>,
    #[serde(default = "std::collections::BTreeMap::new")]
    pub scores: std::collections::BTreeMap<String, f64>,
    pub scored_questions: u64,
    #[serde(default = "std::collections::BTreeMap::new")]
    pub correct_per_mode: std::collections::BTreeMap<String, u64>,
    pub oracle_correct: u64,
    pub citations_inside_sources: bool,
    pub manifest_binds_workspace: bool,
}

/// One source revision the runner committed for one history event.
pub(crate) struct SourceEntry {
    pub(crate) event_id: String,
    pub(crate) bytes: Vec<u8>,
}

/// Committed source revisions by record and revision identity.
pub(crate) type SourceMap =
    std::collections::BTreeMap<(mneme_core::RecordId, mneme_core::RevisionId), SourceEntry>;

/// The scratch workspace and the identities one executed run needs.
struct Session {
    workspace: mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    /// The scope every committed record lives in.
    committed_scope: mneme_core::ScopeId,
    revision: mneme_core::WorkspaceRevisionId,
    limits: Limits,
    /// Subject entity per distinct question subject label.
    subjects: std::collections::BTreeMap<String, mneme_core::RecordId>,
    sources: SourceMap,
}

impl Session {
    fn subject(&self, label: &str) -> Result<mneme_core::RecordId, String> {
        self.subjects.get(label).copied().ok_or_else(|| {
            format!("question subject {label:?} has no committed entity; expected one")
        })
    }

    fn request(
        &self,
        mode: Mode,
        question: &crate::receipts::HistoryQuestion,
    ) -> mneme_recall::Request {
        let mut request = mneme_recall::Request::lexical(
            ACTOR,
            self.scope.clone(),
            self.revision,
            evaluation_instant(),
            question.query.clone(),
        );
        request.modes = mode.recall_modes();
        request.max_items = self.limits.max_items;
        request.max_context_bytes = self.limits.max_context_bytes;
        request.max_quote_bytes = self.limits.max_quote_bytes;
        request.max_time_ms = self.limits.max_time_ms;
        if mode == Mode::LexicalStructured {
            request.structured = Some(structured_request(
                &question.predicate,
                self.limits.max_items,
            ));
        }
        request
    }

    fn serve(&mut self, request: mneme_recall::Request) -> Result<mneme_recall::Response, String> {
        mneme_recall::Service::new(&mut self.workspace)
            .recall(request)
            .map_err(|error| error.to_string())
    }
}

/// The per-mode inputs a question's scoring needs.
struct ModeContext<'a> {
    history: &'a crate::receipts::SyntheticHistory,
    event_bytes: &'a std::collections::BTreeMap<String, Vec<u8>>,
    oracle: &'a [OracleReplay],
}

/// An oracle record with the reader answer it scored.
struct OracleReplay {
    record: OracleRecord,
    answer: crate::interpretation::ReaderAnswer,
}

/// One question's record plus the index versions its response reported.
struct QuestionMeasurement {
    record: QuestionRecord,
    index_versions: Vec<String>,
}

/// One mode's measurement before its manifest is built.
struct ModeMeasurement {
    questions: Vec<QuestionRecord>,
    context_bytes: u64,
    index_versions: Vec<String>,
}

/// The run manifest inputs that stay constant inside one mode.
struct ManifestInputs<'a> {
    history_id: &'a str,
    history_digest: &'a str,
    fixture_digest: &'a str,
    split: &'a str,
    seed: u64,
    mode: Mode,
    limits: Limits,
    question_count: usize,
    revision: &'a str,
    generation: u64,
    index_versions: &'a [String],
}

/// Execute one declared run over the history it names.
pub fn run(root: &std::path::Path, spec: &RunSpec<'_>) -> Result<Run, String> {
    let path = crate::suites::checked_path(root, spec.history_file)?;
    let file_bytes =
        std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let history = crate::receipts::load_history(&path).map_err(|error| error.to_string())?;
    let event_bytes = crate::interpretation::history_event_bytes(&history)?;
    // The history is committed under its own scope; a case may only change the
    // scope its recall requests ask for, which is what makes a confinement case
    // exercise confinement rather than rename the workspace.
    let commit_scope = scope_label(&history.scope)?;
    let request_scope = requested_scope(spec.scope, &history)?;
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut workspace = mneme_store::Workspace::create(temp.path(), workspace_config())
        .map_err(|error| error.to_string())?;
    let (subjects, sources) = ingest(&mut workspace, &history, &commit_scope)?;
    let revision = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let generation = workspace
        .eligibility_generation()
        .map_err(|error| error.to_string())?;
    let mut session = Session {
        workspace,
        scope: request_scope.clone(),
        committed_scope: commit_scope.clone(),
        revision,
        limits: spec.limits,
        subjects,
        sources,
    };
    let oracle = oracle_replays(&session, &history, &event_bytes)?;
    let identity = RunIdentity {
        history_id: history.history_id.clone(),
        history_digest: digest_text(&file_bytes),
        task_input_digest: known_pattern_task_digest(&history)?,
        fixture_digest: fixture_manifest_digest(root)?,
        corpus_digest: corpus_digest(&history),
        revision: revision.to_hex(),
        generation,
    };
    let modes = {
        let context = ModeContext {
            history: &history,
            event_bytes: &event_bytes,
            oracle: &oracle,
        };
        run_modes(&mut session, &context, &identity, spec)?
    };
    let run = Run {
        history_id: identity.history_id,
        scope: request_scope.to_string(),
        commit_scope: commit_scope.to_string(),
        history_digest: identity.history_digest,
        task_input_digest: identity.task_input_digest,
        fixture_digest: identity.fixture_digest,
        corpus_digest: identity.corpus_digest,
        revision: identity.revision,
        generation: identity.generation,
        scored_questions: count_scored_questions(&history)?,
        answerable_known: count_answerable_known(&history),
        oracle: oracle.into_iter().map(|replay| replay.record).collect(),
        modes,
    };
    for mode in &run.modes {
        require_equal(
            &format!("{} scored questions", mode.mode.name()),
            mode.scored(),
            run.scored_questions,
        )?;
    }
    Ok(run)
}

/// The identities every mode run of one execution shares.
struct RunIdentity {
    history_id: String,
    history_digest: String,
    task_input_digest: String,
    fixture_digest: String,
    corpus_digest: String,
    revision: String,
    generation: u64,
}

fn run_modes(
    session: &mut Session,
    context: &ModeContext<'_>,
    identity: &RunIdentity,
    spec: &RunSpec<'_>,
) -> Result<Vec<ModeRun>, String> {
    let mut modes = Vec::with_capacity(spec.modes.len());
    for mode in spec.modes {
        let (measured, elapsed_ms) =
            crate::suites::evaluation::measure(|| run_mode(session, context, *mode));
        let measurement = measured?;
        let manifest = build_manifest(&ManifestInputs {
            history_id: &identity.history_id,
            history_digest: &identity.history_digest,
            fixture_digest: &identity.fixture_digest,
            split: spec.split,
            seed: spec.seed,
            mode: *mode,
            limits: spec.limits,
            question_count: context.history.questions.len(),
            revision: &identity.revision,
            generation: identity.generation,
            index_versions: &measurement.index_versions,
        });
        manifest.validate()?;
        modes.push(ModeRun {
            mode: *mode,
            manifest,
            index_versions: measurement.index_versions,
            context_bytes: measurement.context_bytes,
            elapsed_ms: u128::from(elapsed_ms),
            questions: measurement.questions,
        });
    }
    Ok(modes)
}

fn run_mode(
    session: &mut Session,
    context: &ModeContext<'_>,
    mode: Mode,
) -> Result<ModeMeasurement, String> {
    let mut questions = Vec::with_capacity(context.history.questions.len());
    let mut index_versions = std::collections::BTreeSet::new();
    let mut context_bytes = 0_u64;
    for question in &context.history.questions {
        let measurement = question_record(session, context, mode, question)?;
        if measurement.record.is_scored {
            context_bytes = context_bytes.saturating_add(measurement.record.context_bytes);
        }
        index_versions.extend(measurement.index_versions);
        questions.push(measurement.record);
    }
    Ok(ModeMeasurement {
        questions,
        context_bytes,
        index_versions: index_versions.into_iter().collect(),
    })
}

fn question_record(
    session: &mut Session,
    context: &ModeContext<'_>,
    mode: Mode,
    question: &crate::receipts::HistoryQuestion,
) -> Result<QuestionMeasurement, String> {
    let subject = session.subject(&question.subject)?;
    let response = if mode == Mode::NoMemory {
        None
    } else {
        let request = session.request(mode, question);
        let response = session.serve(request)?;
        check_response(&response, mode, session.revision)?;
        Some(response)
    };
    let items = response
        .as_ref()
        .map(|response| context_items(response, &session.sources))
        .unwrap_or_default();
    let asked = crate::reader::Question {
        claim_id: &question.claim_id,
        subject,
        predicate: &question.predicate,
        pattern: &question.pattern,
    };
    let answer = crate::reader::answer(&asked, &items)?;
    let budget = u64::try_from(session.limits.max_context_bytes)
        .map_err(|_| "the declared context budget is too large".to_owned())?;
    let evaluation = measured_question(
        context,
        &session.sources,
        &ScoreInputs {
            question,
            subject,
            response: response.as_ref(),
            answer: &answer,
        },
        budget,
    )?;
    let citations = answer.citations.len();
    let is_cited_exactly = citations_inside(context.event_bytes, &answer);
    let answer_value = answer.value;
    let candidate_context = response
        .as_ref()
        .map(|response| candidate_lines(response, &session.committed_scope))
        .unwrap_or_default();
    let label = question_label(context.history, question)?;
    let is_scored = !matches!(label, crate::receipts::ExpectedLabel::Unscored { .. });
    let record = QuestionRecord {
        question: question.id.clone(),
        claim: question.claim_id.clone(),
        is_scored,
        verdict: verdict(
            is_scored,
            &evaluation.retrieval,
            &evaluation.reading,
            &evaluation.oracle_reading,
        ),
        answer: answer_value,
        retrieval: evaluation.retrieval.stage,
        reading: evaluation.reading.stage,
        oracle: evaluation.oracle_reading.stage,
        context_bytes: response
            .as_ref()
            .map_or(0, |response| response.budget.text_bytes_used),
        citations,
        citations_inside_sources: is_cited_exactly,
        context: candidate_context,
    };
    Ok(QuestionMeasurement {
        record,
        index_versions: response.as_ref().map_or_else(Vec::new, mode_versions),
    })
}

/// The measured stage inputs one question is scored from.
struct ScoreInputs<'a> {
    question: &'a crate::receipts::HistoryQuestion,
    subject: mneme_core::RecordId,
    response: Option<&'a mneme_recall::Response>,
    answer: &'a crate::interpretation::ReaderAnswer,
}

/// Score one question: citations from what recall returned, the reader's own
/// answer, and its oracle replay, against the narrowed history.
fn measured_question(
    context: &ModeContext<'_>,
    sources: &SourceMap,
    inputs: &ScoreInputs<'_>,
    budget: u64,
) -> Result<crate::interpretation::MeasuredEvaluation, String> {
    let question = inputs.question;
    let oracle = context
        .oracle
        .iter()
        .find(|replay| replay.record.question == question.id)
        .ok_or_else(|| {
            format!(
                "no oracle replay for question {}; expected one",
                question.id
            )
        })?;
    let retrieval = inputs.response.map_or_else(Vec::new, |response| {
        retrieval_citations(question, inputs.subject, response, sources)
    });
    let narrowed = narrow_history(context.history, &question.claim_id);
    let ingestion = ingestion_record(&narrowed, context.event_bytes)?;
    crate::interpretation::evaluate_measured(
        &narrowed,
        &crate::interpretation::MeasuredInputs {
            ingestion: &ingestion,
            retrieval: &retrieval,
            answer: inputs.answer,
            oracle_answer: &oracle.answer,
            context_budget_bytes: Some(budget),
        },
    )
}

fn verdict(
    is_scored: bool,
    retrieval: &crate::interpretation::RetrievalEvaluation,
    reading: &crate::interpretation::MeasuredReading,
    oracle: &crate::interpretation::MeasuredReading,
) -> Verdict {
    if !is_scored {
        return Verdict::Unscored;
    }
    if reading.stage.status == crate::interpretation::StageStatus::Passed {
        return Verdict::Correct;
    }
    // An unknown label has no evidence to retrieve, so a wrong answer is a
    // reading failure.
    if reading.expects_unknown {
        return Verdict::ReadingFailure;
    }
    // Only a retrieval that missed the required evidence is a retrieval miss;
    // evidence that was returned but not used is a reading failure, never the
    // other way round.
    if retrieval.stage.status != crate::interpretation::StageStatus::Passed {
        return if oracle.stage.status == crate::interpretation::StageStatus::Passed {
            Verdict::RetrievalMiss
        } else {
            Verdict::ReadingFailure
        };
    }
    Verdict::ReadingFailure
}

/// Whether every citation of one answer is the exact bytes of its event.
fn citations_inside(
    event_bytes: &std::collections::BTreeMap<String, Vec<u8>>,
    answer: &crate::interpretation::ReaderAnswer,
) -> bool {
    answer
        .citations
        .iter()
        .all(|citation| crate::interpretation::citation_is_exact(event_bytes, citation))
}

fn check_response(
    response: &mneme_recall::Response,
    mode: Mode,
    revision: mneme_core::WorkspaceRevisionId,
) -> Result<(), String> {
    require_equal(
        "recall execution",
        response.status.name().to_owned(),
        mneme_recall::Execution::Complete.name().to_owned(),
    )?;
    require_equal(
        "served revision",
        response.context.served_revision.to_hex(),
        revision.to_hex(),
    )?;
    for name in mode.recall_names() {
        let report = response
            .modes
            .iter()
            .find(|report| report.mode.name() == name)
            .ok_or_else(|| format!("recall reported no {name} mode; expected one"))?;
        if !matches!(
            report.status,
            mneme_recall::ModeStatus::Used | mneme_recall::ModeStatus::Partial
        ) {
            return Err(format!(
                "recall {name} mode is {}, expected used or partial",
                report.status.name()
            ));
        }
    }
    Ok(())
}

fn mode_versions(response: &mneme_recall::Response) -> Vec<String> {
    let mut versions: Vec<String> = response
        .modes
        .iter()
        .filter_map(|report| report.index_version.clone())
        .collect();
    versions.sort();
    versions.dedup();
    versions
}

/// One line per candidate recall returned, with the scope it was committed
/// under, so a confinement failure can show where an answer came from.
fn candidate_lines(response: &mneme_recall::Response, scope: &mneme_core::ScopeId) -> Vec<String> {
    let mut lines = Vec::with_capacity(response.candidates.len());
    for candidate in &response.candidates {
        lines.push(describe_candidate(candidate, scope));
    }
    lines
}

fn describe_candidate(candidate: &mneme_recall::Candidate, scope: &mneme_core::ScopeId) -> String {
    let record = candidate
        .source
        .or(candidate.assertion)
        .or(candidate.episode)
        .or(candidate.entity);
    let identity = record.map_or_else(|| "none".to_owned(), |record| record.to_hex());
    let span = candidate.span.map_or_else(
        || "none".to_owned(),
        |span| format!("{}..{}", span.start(), span.end()),
    );
    let text: String = candidate.text.chars().take(40).collect();
    format!(
        "{} record={identity} scope={scope} span={span} text={text:?}",
        candidate.content_kind.name()
    )
}

/// One mode's measured lines, for a failure message that names every
/// retrieved candidate and where each question's answer belongs.
fn describe_mode(run: &ModeRun) -> String {
    let mut lines = Vec::with_capacity(run.questions.len() + 1);
    lines.push(format!(
        "{}: {} scored, {} correct, {} retrieval misses, {} reading failures",
        run.mode.name(),
        run.scored(),
        run.correct(),
        run.retrieval_misses(),
        run.reading_failures()
    ));
    for record in &run.questions {
        lines.push(format!(
            "  {} ({}): {}; retrieval {}, reading {}, oracle {}, answer {:?}; context [{}]",
            record.question,
            record.claim,
            record.verdict.name(),
            record.retrieval.status.name(),
            record.reading.status.name(),
            record.oracle.status.name(),
            record.answer,
            record.context.join(" | ")
        ));
    }
    lines.join("\n")
}

fn check_mode(name: &str, observed: &ModeRun, declared: &ModeExpectation) -> Result<(), String> {
    let mut mismatches = Vec::new();
    if observed.correct() != declared.correct {
        mismatches.push(format!(
            "correct answers is {}, expected {}",
            observed.correct(),
            declared.correct
        ));
    }
    if observed.retrieval_misses() != declared.retrieval_misses {
        mismatches.push(format!(
            "retrieval misses is {}, expected {}",
            observed.retrieval_misses(),
            declared.retrieval_misses
        ));
    }
    if observed.reading_failures() != declared.reading_failures {
        mismatches.push(format!(
            "reading failures is {}, expected {}",
            observed.reading_failures(),
            declared.reading_failures
        ));
    }
    if mismatches.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{name} {}\n{}",
        mismatches.join("; "),
        describe_mode(observed)
    ))
}

fn structured_request(predicate: &str, limit: usize) -> mneme_recall::StructuredRequest {
    mneme_recall::StructuredRequest {
        bundle: claim_bundle(predicate),
        query: mneme_datalog::Query::all("claim", limit),
        limits: mneme_datalog::Limits {
            max_work: 100_000,
            max_time_ms: 2_000,
            max_result_rows: 1_000,
            max_supports_per_fact: 8,
            max_recursion_depth: 32,
        },
        incomplete_extents: std::collections::BTreeSet::new(),
        hydrate_citable: false,
    }
}

fn claim_bundle(predicate: &str) -> mneme_datalog::RuleBundle {
    mneme_datalog::RuleBundle::new(mneme_datalog::RuleBundleOptions {
        id: "executed-history-claim".to_owned(),
        version: "1".to_owned(),
        schema_version: 3,
        base_predicates: std::collections::BTreeMap::from([("assertion".to_owned(), 4)]),
        complete_predicates: std::collections::BTreeSet::from(["assertion".to_owned()]),
        rules: vec![mneme_datalog::Rule::new(
            "claim",
            mneme_datalog::Atom::new(
                "claim",
                vec![
                    mneme_datalog::Term::var("subject"),
                    mneme_datalog::Term::var("value"),
                ],
            ),
            vec![mneme_datalog::Literal::Positive(mneme_datalog::Atom::new(
                "assertion",
                vec![
                    mneme_datalog::Term::var("subject"),
                    mneme_datalog::Term::constant(mneme_core::Value::symbol(predicate)),
                    mneme_datalog::Term::var("value"),
                    mneme_datalog::Term::var("id"),
                ],
            ))],
        )],
    })
}

pub(crate) fn context_items<'a>(
    response: &'a mneme_recall::Response,
    sources: &'a SourceMap,
) -> Vec<crate::reader::ContextItem<'a>> {
    let mut items = Vec::with_capacity(response.candidates.len());
    for candidate in &response.candidates {
        items.push(context_item(candidate, sources));
    }
    items
}

fn context_item<'a>(
    candidate: &'a mneme_recall::Candidate,
    sources: &'a SourceMap,
) -> crate::reader::ContextItem<'a> {
    let claim = candidate.claim_status.as_ref();
    crate::reader::ContextItem {
        kind: match candidate.content_kind {
            mneme_recall::ContentKind::SourceExcerpt => crate::reader::Kind::Excerpt,
            mneme_recall::ContentKind::Claim => crate::reader::Kind::Claim,
            mneme_recall::ContentKind::EpisodeSummary
            | mneme_recall::ContentKind::TypedField
            | mneme_recall::ContentKind::StructuredRow => crate::reader::Kind::Other,
        },
        text: &candidate.text,
        entity: candidate.entity,
        predicate: candidate
            .field_path
            .strip_prefix("assertion.")
            .filter(|_| candidate.content_kind == mneme_recall::ContentKind::Claim),
        lifecycle: claim.map(|status| status.lifecycle.as_str()),
        stance: claim.map(|status| status.stance.as_str()),
        attribution: match candidate.content_kind {
            mneme_recall::ContentKind::SourceExcerpt => excerpt_attribution(candidate, sources),
            mneme_recall::ContentKind::Claim => claim_attribution(candidate, sources),
            mneme_recall::ContentKind::EpisodeSummary
            | mneme_recall::ContentKind::TypedField
            | mneme_recall::ContentKind::StructuredRow => None,
        },
    }
}

fn excerpt_attribution<'a>(
    candidate: &mneme_recall::Candidate,
    sources: &'a SourceMap,
) -> Option<crate::reader::Attribution<'a>> {
    let (Some(source), Some(revision), Some(span)) =
        (candidate.source, candidate.source_revision, candidate.span)
    else {
        return None;
    };
    sources
        .get(&(source, revision))
        .map(|entry| crate::reader::Attribution {
            event_id: &entry.event_id,
            span,
            bytes: &entry.bytes,
        })
}

fn claim_attribution<'a>(
    candidate: &mneme_recall::Candidate,
    sources: &'a SourceMap,
) -> Option<crate::reader::Attribution<'a>> {
    candidate.evidence.iter().find_map(|evidence| {
        if evidence.withdrawn || evidence.availability.name() != "retained" {
            return None;
        }
        let revision = evidence.source_revision?;
        let span = evidence.span?;
        sources
            .get(&(evidence.source, revision))
            .map(|entry| crate::reader::Attribution {
                event_id: &entry.event_id,
                span,
                bytes: &entry.bytes,
            })
    })
}

fn retrieval_citations(
    question: &crate::receipts::HistoryQuestion,
    subject: mneme_core::RecordId,
    response: &mneme_recall::Response,
    sources: &SourceMap,
) -> Vec<crate::interpretation::EvidenceCitation> {
    let mut citations = Vec::with_capacity(response.candidates.len());
    for candidate in &response.candidates {
        match candidate.content_kind {
            mneme_recall::ContentKind::SourceExcerpt => {
                if let Some(citation) = excerpt_citation(question, candidate, sources) {
                    citations.push(citation);
                }
            }
            mneme_recall::ContentKind::Claim => {
                let is_asked_claim = candidate.entity == Some(subject)
                    && candidate.field_path == format!("assertion.{}", question.predicate);
                if is_asked_claim {
                    citations.extend(claim_citations(question, candidate, sources));
                }
            }
            mneme_recall::ContentKind::EpisodeSummary
            | mneme_recall::ContentKind::TypedField
            | mneme_recall::ContentKind::StructuredRow => {}
        }
    }
    citations
}

fn excerpt_citation(
    question: &crate::receipts::HistoryQuestion,
    candidate: &mneme_recall::Candidate,
    sources: &SourceMap,
) -> Option<crate::interpretation::EvidenceCitation> {
    let (Some(source), Some(revision), Some(span)) =
        (candidate.source, candidate.source_revision, candidate.span)
    else {
        return None;
    };
    let entry = sources.get(&(source, revision))?;
    Some(crate::interpretation::EvidenceCitation {
        claim_id: question.claim_id.clone(),
        event_id: entry.event_id.clone(),
        start: span.start(),
        end: span.end(),
        quote: span_quote(&entry.bytes, span)?,
    })
}

fn claim_citations(
    question: &crate::receipts::HistoryQuestion,
    candidate: &mneme_recall::Candidate,
    sources: &SourceMap,
) -> Vec<crate::interpretation::EvidenceCitation> {
    let mut citations = Vec::with_capacity(candidate.evidence.len());
    for evidence in &candidate.evidence {
        if evidence.withdrawn || evidence.availability.name() != "retained" {
            continue;
        }
        let (Some(revision), Some(span)) = (evidence.source_revision, evidence.span) else {
            continue;
        };
        let Some(entry) = sources.get(&(evidence.source, revision)) else {
            continue;
        };
        let Some(quote) = span_quote(&entry.bytes, span) else {
            continue;
        };
        citations.push(crate::interpretation::EvidenceCitation {
            claim_id: question.claim_id.clone(),
            event_id: entry.event_id.clone(),
            start: span.start(),
            end: span.end(),
            quote,
        });
    }
    citations
}

fn span_quote(bytes: &[u8], span: mneme_core::SourceSpan) -> Option<String> {
    let start = usize::try_from(span.start()).ok()?;
    let end = usize::try_from(span.end())
        .ok()
        .and_then(|end| end.checked_add(1))
        .filter(|end| *end <= bytes.len() && *end > start)?;
    String::from_utf8(bytes.get(start..end)?.to_vec()).ok()
}

/// The ingestion record the runner committed for the asked claim: the authored
/// value and the exact quote of its first authored evidence span.
fn ingestion_record(
    history: &crate::receipts::SyntheticHistory,
    event_bytes: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<Vec<crate::interpretation::ExtractionCandidate>, String> {
    let mut candidates = Vec::with_capacity(history.expected_claims.len());
    for claim in &history.expected_claims {
        let crate::receipts::ExpectedLabel::Known { value } = &claim.label else {
            continue;
        };
        let Some(evidence) = claim.evidence.first() else {
            continue;
        };
        let bytes = event_bytes.get(&evidence.span.event_id).ok_or_else(|| {
            format!(
                "expected claim {} cites missing event {}",
                claim.id, evidence.span.event_id
            )
        })?;
        let span = mneme_core::SourceSpan::new(evidence.span.start, evidence.span.end)
            .map_err(|error| format!("expected claim {} span: {error}", claim.id))?;
        let quote = span_quote(bytes, span)
            .ok_or_else(|| format!("expected claim {} span is outside its event", claim.id))?;
        candidates.push(crate::interpretation::ExtractionCandidate {
            claim_id: claim.id.clone(),
            value: value.clone(),
            event_id: evidence.span.event_id.clone(),
            start: span.start(),
            end: span.end(),
            quote,
        });
    }
    Ok(candidates)
}

fn narrow_history(
    history: &crate::receipts::SyntheticHistory,
    claim_id: &str,
) -> crate::receipts::SyntheticHistory {
    let mut narrowed = history.clone();
    narrowed
        .expected_claims
        .retain(|claim| claim.id == claim_id);
    narrowed
}

fn oracle_replays(
    session: &Session,
    history: &crate::receipts::SyntheticHistory,
    event_bytes: &std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<Vec<OracleReplay>, String> {
    let oracle = crate::interpretation::oracle_evidence(history, event_bytes)?;
    let mut replays = Vec::with_capacity(history.questions.len());
    for question in &history.questions {
        let subject = session.subject(&question.subject)?;
        let retrieval: Vec<crate::interpretation::EvidenceCitation> = oracle
            .iter()
            .filter(|citation| citation.claim_id == question.claim_id)
            .cloned()
            .collect();
        let items = oracle_items(&retrieval, event_bytes)?;
        let asked = crate::reader::Question {
            claim_id: &question.claim_id,
            subject,
            predicate: &question.predicate,
            pattern: &question.pattern,
        };
        let answer = crate::reader::answer(&asked, &items)?;
        let narrowed = narrow_history(history, &question.claim_id);
        let evaluation = crate::interpretation::evaluate_measured(
            &narrowed,
            &crate::interpretation::MeasuredInputs {
                ingestion: &[],
                retrieval: &retrieval,
                answer: &answer,
                oracle_answer: &answer,
                context_budget_bytes: None,
            },
        )?;
        let record = OracleRecord {
            question: question.id.clone(),
            claim: question.claim_id.clone(),
            expects_unknown: evaluation.oracle_reading.expects_unknown,
            stage: evaluation.oracle_reading.stage,
            retrieval: evaluation.retrieval.stage,
            answer: answer.value.clone(),
            citations: answer.citations.len(),
            citations_inside_sources: citations_inside(event_bytes, &answer),
        };
        replays.push(OracleReplay { record, answer });
    }
    Ok(replays)
}

fn oracle_items<'a>(
    citations: &'a [crate::interpretation::EvidenceCitation],
    event_bytes: &'a std::collections::BTreeMap<String, Vec<u8>>,
) -> Result<Vec<crate::reader::ContextItem<'a>>, String> {
    let mut items = Vec::with_capacity(citations.len());
    for citation in citations {
        let bytes = event_bytes.get(&citation.event_id).ok_or_else(|| {
            format!(
                "oracle evidence cites missing event {}; expected one",
                citation.event_id
            )
        })?;
        let span = mneme_core::SourceSpan::new(citation.start, citation.end)
            .map_err(|error| format!("oracle evidence span: {error}"))?;
        items.push(crate::reader::ContextItem {
            kind: crate::reader::Kind::Excerpt,
            text: &citation.quote,
            entity: None,
            predicate: None,
            lifecycle: None,
            stance: None,
            attribution: Some(crate::reader::Attribution {
                event_id: &citation.event_id,
                span,
                bytes,
            }),
        });
    }
    Ok(items)
}

fn build_manifest(inputs: &ManifestInputs<'_>) -> crate::runmanifest::RunManifest {
    let question_count = inputs.question_count.max(1);
    let context_budget = inputs
        .limits
        .max_context_bytes
        .saturating_mul(question_count);
    let time_budget = inputs
        .limits
        .max_time_ms
        .saturating_mul(question_count as u128);
    let item_budget = inputs.limits.max_items.saturating_mul(question_count);
    crate::runmanifest::RunManifest {
        format: crate::runmanifest::RUN_MANIFEST_FORMAT.to_owned(),
        version: crate::runmanifest::RUN_SCHEMA_VERSION,
        run_id: manifest_run_id(inputs.history_id, inputs.mode, inputs.revision),
        run_kind: crate::runmanifest::RunKind::AuthoredIngestion,
        fixture_manifest_digest: inputs.fixture_digest.to_owned(),
        backend: crate::runmanifest::BackendAdapterDescriptor {
            format: crate::runmanifest::BACKEND_ADAPTER_FORMAT.to_owned(),
            version: crate::runmanifest::RUN_SCHEMA_VERSION,
            adapter: format!("mneme-recall-{}", inputs.mode.name()),
            source_revision: format!("recall-index:{}", inputs.index_versions.join("+")),
            license: "unresolved".to_owned(),
            availability: crate::runmanifest::BackendAvailability::Available,
            capabilities: vec![inputs.mode.name().to_owned()],
            max_items: item_budget,
            max_context_bytes: context_budget,
            max_time_ms: time_budget,
        },
        reader: crate::reader::descriptor(context_budget),
        split: inputs.split.to_owned(),
        seed: inputs.seed,
        max_time_ms: time_budget,
        notes: Some(format!(
            "workspace revision {}; eligibility generation {}; history {}; per-question limits: \
             items {}, context bytes {}, quote bytes {}, time {} ms",
            inputs.revision,
            inputs.generation,
            inputs.history_digest,
            inputs.limits.max_items,
            inputs.limits.max_context_bytes,
            inputs.limits.max_quote_bytes,
            inputs.limits.max_time_ms
        )),
    }
}

fn manifest_run_id(history_id: &str, mode: Mode, revision: &str) -> String {
    format!("{history_id}:{}:{revision}", mode.name())
}

fn default_split() -> String {
    "held-out".to_owned()
}

/// The per-question attribution rows one executed case states in the report.
pub fn observations(case: &str, run: &Run) -> Vec<crate::summary::ExecutedObservation> {
    let total = run.modes.iter().fold(0_usize, |total, mode| {
        total.saturating_add(mode.questions.len())
    });
    let mut rows = Vec::with_capacity(total);
    for mode in &run.modes {
        for record in &mode.questions {
            rows.push(crate::summary::ExecutedObservation {
                case: case.to_owned(),
                mode: mode.mode.name().to_owned(),
                question: record.question.clone(),
                claim: record.claim.clone(),
                verdict: record.verdict.name().to_owned(),
                retrieval: record.retrieval.status.name().to_owned(),
                reading: record.reading.status.name().to_owned(),
                oracle: record.oracle.status.name().to_owned(),
                answer: record.answer.clone(),
                context_bytes: record.context_bytes,
                citations: record.citations,
                citations_inside_sources: record.citations_inside_sources,
                context: record.context.clone(),
            });
        }
    }
    rows
}

fn requested_scope(
    override_scope: Option<&str>,
    history: &crate::receipts::SyntheticHistory,
) -> Result<mneme_core::ScopeId, String> {
    match override_scope {
        Some(label) => scope_label(label),
        None => scope_label(&history.scope),
    }
}

fn scope_label(label: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = label
        .split_once(':')
        .ok_or_else(|| format!("scope {label:?} must be class:local"))?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| format!("scope {label:?} names an unknown scope class"))?;
    mneme_core::ScopeId::new(class, local)
        .map_err(|message| format!("scope {label:?} is invalid: {message}"))
}

fn count_scored_questions(history: &crate::receipts::SyntheticHistory) -> Result<u64, String> {
    let mut scored = 0_usize;
    for question in &history.questions {
        let label = question_label(history, question)?;
        if !matches!(label, crate::receipts::ExpectedLabel::Unscored { .. }) {
            scored += 1;
        }
    }
    Ok(metric_count(scored))
}

fn count_answerable_known(history: &crate::receipts::SyntheticHistory) -> u64 {
    metric_count(
        history
            .expected_claims
            .iter()
            .filter(|claim| {
                matches!(claim.label, crate::receipts::ExpectedLabel::Known { .. })
                    && !claim.evidence.is_empty()
            })
            .count(),
    )
}

fn question_label<'a>(
    history: &'a crate::receipts::SyntheticHistory,
    question: &crate::receipts::HistoryQuestion,
) -> Result<&'a crate::receipts::ExpectedLabel, String> {
    history
        .expected_claims
        .iter()
        .find(|claim| claim.id == question.claim_id)
        .map(|claim| &claim.label)
        .ok_or_else(|| {
            format!(
                "question {} references unknown claim {}; expected one",
                question.id, question.claim_id
            )
        })
}

fn digest_text(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(bytes, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    )
}

/// Hash only fields available to the known-pattern adapter, never private
/// expected claims or their labels.
fn known_pattern_task_digest(
    history: &crate::receipts::SyntheticHistory,
) -> Result<String, String> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct VisibleInput<'a> {
        history_id: &'a str,
        scope: &'a str,
        events: &'a [crate::receipts::HistoryEvent],
        questions: &'a [crate::receipts::HistoryQuestion],
    }

    let visible = VisibleInput {
        history_id: &history.history_id,
        scope: &history.scope,
        events: &history.events,
        questions: &history.questions,
    };
    serde_json::to_vec(&visible)
        .map(|bytes| digest_text(&bytes))
        .map_err(|error| format!("cannot encode visible task input: {error}"))
}

/// `sha256:` of the fixture manifest that lists the executed fixtures.
fn fixture_manifest_digest(root: &std::path::Path) -> Result<String, String> {
    let path = root.join("manifest.json");
    let bytes =
        std::fs::read(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(digest_text(&bytes))
}

/// `sha256:` over the history's ordered event identities and source digests.
fn corpus_digest(history: &crate::receipts::SyntheticHistory) -> String {
    let canonical = history
        .events
        .iter()
        .map(|event| format!("{}:{}", event.id, event.source_digest))
        .collect::<Vec<_>>()
        .join("\n");
    digest_text(canonical.as_bytes())
}

fn evaluation_instant() -> mneme_core::Timestamp {
    mneme_core::Timestamp::from_nanos(10_000)
}

pub(crate) fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(1_000),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

/// Commit the history into a scratch workspace.
fn ingest(
    workspace: &mut mneme_store::Workspace,
    history: &crate::receipts::SyntheticHistory,
    scope: &mneme_core::ScopeId,
) -> Result<
    (
        std::collections::BTreeMap<String, mneme_core::RecordId>,
        SourceMap,
    ),
    String,
> {
    if history.questions.is_empty() {
        return Err("the executed history declares no questions; expected at least one".to_owned());
    }
    if history.events.len() > MAX_HISTORY_RECORDS {
        return Err(format!(
            "the executed history declares {} events, above the {MAX_HISTORY_RECORDS} record bound",
            history.events.len()
        ));
    }
    let subjects = subject_entities(history)?;
    commit_subjects(workspace, scope, &subjects)?;
    let sources = commit_sources(workspace, history, scope, &subjects)?;
    let assertions = commit_claims(workspace, history, scope, &subjects, &sources)?;
    accept_claims(workspace, scope, &assertions)?;
    Ok((subjects, sources))
}

fn subject_entities(
    history: &crate::receipts::SyntheticHistory,
) -> Result<std::collections::BTreeMap<String, mneme_core::RecordId>, String> {
    let mut labels: Vec<&str> = history
        .questions
        .iter()
        .map(|question| question.subject.as_str())
        .collect();
    labels.sort_unstable();
    labels.dedup();
    labels
        .into_iter()
        .enumerate()
        .map(|(index, label)| record_id(0x10, index).map(|record| (label.to_owned(), record)))
        .collect()
}

fn commit_subjects(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    subjects: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Result<(), String> {
    let mut records = Vec::with_capacity(subjects.len());
    for (index, (label, record)) in subjects.iter().enumerate() {
        records.push(mneme_store::RecordDraft {
            schema_version: 1,
            kind: mneme_core::RecordKind::Entity,
            record_id: *record,
            revision_id: revision_id(0x20, index)?,
            predecessor: None,
            scope: scope.clone(),
            payload: entity_payload(label),
        });
    }
    commit(workspace, scope, "executed-subjects", records, Vec::new())
}

pub(crate) fn commit_sources(
    workspace: &mut mneme_store::Workspace,
    history: &crate::receipts::SyntheticHistory,
    scope: &mneme_core::ScopeId,
    subjects: &std::collections::BTreeMap<String, mneme_core::RecordId>,
) -> Result<SourceMap, String> {
    let entity = subjects.values().next().copied();
    let mut entries = Vec::with_capacity(history.events.len());
    let mut records = Vec::with_capacity(history.events.len());
    let mut blobs = Vec::with_capacity(history.events.len());
    for (index, event) in history.events.iter().enumerate() {
        let record = record_id(0x30, index)?;
        let revision = revision_id(0x40, index)?;
        let bytes = mneme_core::base64::decode(&event.source_bytes_base64)
            .map_err(|error| format!("event {} has invalid base64: {error}", event.id))?;
        let (draft, blob) = mneme_memory::build_source(
            record,
            revision,
            scope,
            mneme_memory::SourceOptions {
                bytes: &bytes,
                media_type: &event.media_type,
                entity,
                path_hint: Some(&event.id),
            },
        )
        .map_err(|error| error.to_string())?;
        records.push(draft);
        blobs.push(blob);
        entries.push((
            (record, revision),
            SourceEntry {
                event_id: event.id.clone(),
                bytes,
            },
        ));
    }
    commit(workspace, scope, "executed-sources", records, blobs)?;
    Ok(entries.into_iter().collect())
}

/// The authored inputs one answerable claim's records are built from.
struct ClaimTargets<'a> {
    question: &'a crate::receipts::HistoryQuestion,
    evidence: &'a crate::receipts::ExpectedEvidence,
    value: &'a str,
    subject: mneme_core::RecordId,
    assertion: mneme_core::RecordId,
    scope: &'a mneme_core::ScopeId,
    index: usize,
}

fn commit_claims(
    workspace: &mut mneme_store::Workspace,
    history: &crate::receipts::SyntheticHistory,
    scope: &mneme_core::ScopeId,
    subjects: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    sources: &SourceMap,
) -> Result<Vec<mneme_core::RecordId>, String> {
    let mut assertions = Vec::with_capacity(history.expected_claims.len());
    let mut records = Vec::with_capacity(history.expected_claims.len().saturating_mul(2));
    let mut index = 0_usize;
    for claim in &history.expected_claims {
        let Some(targets) = claim_targets(history, claim, subjects, scope, index)? else {
            continue;
        };
        let (evidence, proposed) = claim_drafts(&targets, sources)?;
        assertions.push(targets.assertion);
        records.push(evidence);
        records.push(proposed);
        index += 1;
    }
    if !records.is_empty() {
        commit(workspace, scope, "executed-claims", records, Vec::new())?;
    }
    Ok(assertions)
}

/// The targets of one answerable claim, or `None` when it is not ingested.
fn claim_targets<'a>(
    history: &'a crate::receipts::SyntheticHistory,
    claim: &'a crate::receipts::ExpectedClaim,
    subjects: &std::collections::BTreeMap<String, mneme_core::RecordId>,
    scope: &'a mneme_core::ScopeId,
    index: usize,
) -> Result<Option<ClaimTargets<'a>>, String> {
    let crate::receipts::ExpectedLabel::Known { value } = &claim.label else {
        return Ok(None);
    };
    let Some(evidence) = claim.evidence.first() else {
        return Ok(None);
    };
    let question = history
        .questions
        .iter()
        .find(|question| question.claim_id == claim.id)
        .ok_or_else(|| {
            format!(
                "expected claim {} has no question; the run needs its subject and predicate",
                claim.id
            )
        })?;
    let subject = subjects.get(&question.subject).copied().ok_or_else(|| {
        format!(
            "question subject {:?} has no committed entity",
            question.subject
        )
    })?;
    Ok(Some(ClaimTargets {
        question,
        evidence,
        value,
        subject,
        assertion: record_id(0x70, index)?,
        scope,
        index,
    }))
}

/// The evidence and proposed-claim records one answerable claim commits.
fn claim_drafts(
    targets: &ClaimTargets<'_>,
    sources: &SourceMap,
) -> Result<(mneme_store::RecordDraft, mneme_store::RecordDraft), String> {
    let (source, source_revision) = event_source(sources, &targets.evidence.span.event_id)?;
    let evidence_record = record_id(0x50, targets.index)?;
    let span = mneme_core::SourceSpan::new(targets.evidence.span.start, targets.evidence.span.end)
        .map_err(|error| format!("evidence span: {error}"))?;
    let evidence = mneme_memory::build_evidence(
        evidence_record,
        revision_id(0x60, targets.index)?,
        targets.scope,
        mneme_memory::EvidenceOptions {
            assertion: targets.assertion,
            source,
            source_revision,
            span: Some(span),
            anchor: Some(&targets.question.id),
            relation: mneme_memory::SupportRelation::Supports,
            origin: mneme_core::Origin::AuthoredStatement,
            ancestry: &[],
        },
    );
    let proposed = mneme_memory::build_proposed_assertion(
        targets.assertion,
        revision_id(0x80, targets.index)?,
        targets.scope,
        mneme_memory::ProposedAssertionOptions {
            subject: targets.subject,
            predicate: &targets.question.predicate,
            value: mneme_core::Value::string(targets.value.to_owned()),
            stance: mneme_memory::Stance::Affirm,
            origin: mneme_core::Origin::AuthoredStatement,
            asserted_by: ACTOR,
            valid_time: mneme_core::ValidTime::always(),
            evidence: &[mneme_core::Reference::local(
                evidence_record,
                mneme_core::RecordKind::Evidence,
            )],
            extraction: None,
            superseded_by: None,
        },
    );
    Ok((evidence, proposed))
}

fn accept_claims(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    assertions: &[mneme_core::RecordId],
) -> Result<(), String> {
    let input_revision = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let mut records = Vec::with_capacity(assertions.len().saturating_mul(2));
    for (index, assertion) in assertions.iter().enumerate() {
        let current = workspace
            .record_revisions(*assertion)
            .map_err(|error| error.to_string())?
            .into_iter()
            .next_back()
            .ok_or_else(|| "committed assertion has no revision".to_owned())?;
        let decision = record_id(0x90, index)?;
        records.push(mneme_memory::build_decision(
            decision,
            revision_id(0xA0, index)?,
            scope,
            mneme_memory::DecisionOptions {
                kind: mneme_memory::DecisionKind::Acceptance,
                target: *assertion,
                actor: ACTOR,
                policy: "executed-history/v1",
                input_revision,
                outcome: "accepted",
                rationale: "executed evaluation ingestion",
                evidence: &[],
                related: &[],
            },
        ));
        records.push(mneme_memory::build_assertion_revision(
            &current,
            revision_id(0xB0, index)?,
            mneme_core::Lifecycle::Accepted,
            mneme_core::Reference::local(decision, mneme_core::RecordKind::Decision),
            None,
        ));
    }
    if records.is_empty() {
        return Ok(());
    }
    commit(workspace, scope, "executed-acceptance", records, Vec::new())
}

fn entity_payload(label: &str) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("entity-type"),
            mneme_core::Value::symbol("project"),
        ),
        (
            mneme_core::Symbol::from("label"),
            mneme_core::Value::string(label.to_owned()),
        ),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ])
}

fn commit(
    workspace: &mut mneme_store::Workspace,
    scope: &mneme_core::ScopeId,
    key: &str,
    records: Vec<mneme_store::RecordDraft>,
    blobs: Vec<mneme_store::SourceBlobDraft>,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: ACTOR.to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records,
            source_blobs: blobs,
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// The committed source record and revision for one history event.
fn event_source(
    sources: &SourceMap,
    event_id: &str,
) -> Result<(mneme_core::RecordId, mneme_core::RevisionId), String> {
    sources
        .iter()
        .find_map(|(key, entry)| (entry.event_id == event_id).then_some(*key))
        .ok_or_else(|| format!("event {event_id} has no committed source; expected one"))
}

fn record_id(base: u8, index: usize) -> Result<mneme_core::RecordId, String> {
    let byte = indexed_byte(base, index)?;
    Ok(mneme_core::RecordId::from_bytes([byte; 16]))
}

fn revision_id(base: u8, index: usize) -> Result<mneme_core::RevisionId, String> {
    let byte = indexed_byte(base, index)?;
    Ok(mneme_core::RevisionId::from_bytes([byte; 16]))
}

fn indexed_byte(base: u8, index: usize) -> Result<u8, String> {
    if index >= MAX_HISTORY_RECORDS {
        return Err(format!(
            "the executed history exceeds its {MAX_HISTORY_RECORDS} record index bound"
        ));
    }
    let index = u8::try_from(index).map_err(|_| "the record index is too large".to_owned())?;
    base.checked_add(index)
        .ok_or_else(|| "the record index byte overflows".to_owned())
}

/// Compare two observations, naming both when they differ.
fn require_equal<T: PartialEq + std::fmt::Display>(
    subject: &str,
    observed: T,
    expected: T,
) -> Result<(), String> {
    if observed == expected {
        return Ok(());
    }
    Err(format!("{subject} is {observed}, expected {expected}"))
}

/// A collection count as a reportable `u64`.
///
/// A count wider than `u64` is reported at the maximum instead of wrapping;
/// collection lengths are bounded far below it.
fn metric_count(count: usize) -> u64 {
    let wide = count as u128;
    if wide > u128::from(u64::MAX) {
        return u64::MAX;
    }
    narrowed_count(wide)
}

/// Narrow a count whose caller has proved it fits a `u64`.
#[allow(unknown_lints, unchecked_narrowing)] // metric_count compares against u64::MAX first
fn narrowed_count(wide: u128) -> u64 {
    wide as u64
}

/// Check one executed harness case against its authored expectation.
pub fn check_harness(run: &Run, expectation: &HarnessExpectation) -> Result<(), String> {
    require_equal(
        "scored questions",
        run.scored_questions,
        expectation.scored_questions,
    )?;
    require_equal(
        "answerable known questions",
        run.answerable_known,
        expectation.answerable_known,
    )?;
    require_equal(
        "oracle correct answers",
        run.oracle_correct(),
        expectation.oracle_correct,
    )?;
    let mut observed_modes: Vec<&str> = run.modes.iter().map(|mode| mode.mode.name()).collect();
    observed_modes.sort_unstable();
    let mut declared_modes: Vec<String> = expectation.per_mode.keys().cloned().collect();
    declared_modes.sort();
    require_equal(
        "executed modes",
        observed_modes.join(","),
        declared_modes.join(","),
    )?;
    for (name, declared) in &expectation.per_mode {
        let observed = run
            .mode(name)
            .ok_or_else(|| format!("the run holds no {name} mode; expected one"))?;
        check_mode(name, observed, declared)?;
    }
    require_equal(
        "every cited span inside its source bytes",
        run.all_citations_inside_sources(),
        expectation.citations_inside_sources,
    )?;
    require_equal(
        "every manifest binding the workspace revision",
        run.manifests_bind_workspace(),
        expectation.manifest_binds_workspace,
    )
}

/// Check one executed baseline case against its authored expectation.
pub fn check_baselines(
    run: &Run,
    baselines: &[crate::comparisons::BaselineRun],
    comparison: &crate::comparisons::BaselineComparison,
    expectation: &BaselineExpectation,
) -> Result<(), String> {
    check_comparison_shape(comparison, expectation)?;
    check_scores(comparison, &expectation.scores)?;
    require_equal(
        "scored questions",
        run.scored_questions,
        expectation.scored_questions,
    )?;
    require_equal(
        "oracle correct answers",
        run.oracle_correct(),
        expectation.oracle_correct,
    )?;
    check_baseline_metrics(run, baselines, expectation)?;
    require_equal(
        "every cited span inside its source bytes",
        run.all_citations_inside_sources(),
        expectation.citations_inside_sources,
    )?;
    require_equal(
        "every measured manifest binding the workspace revision",
        run.manifests_bind_workspace(),
        expectation.manifest_binds_workspace,
    )
}

fn check_comparison_shape(
    comparison: &crate::comparisons::BaselineComparison,
    expectation: &BaselineExpectation,
) -> Result<(), String> {
    require_equal(
        "comparison groups",
        comparison.groups.len(),
        expectation.groups,
    )?;
    if let Some(per_group) = expectation.available_per_group {
        for (index, group) in comparison.groups.iter().enumerate() {
            require_equal(
                &format!("group {index} available runs"),
                group.available.len(),
                per_group,
            )?;
        }
    }
    let observed_labels = comparison_labels(comparison);
    let declared_labels = {
        let mut labels = expectation.labels.clone();
        labels.sort();
        labels.dedup();
        labels
    };
    require_equal(
        "comparison labels",
        observed_labels.join(","),
        declared_labels.join(","),
    )?;
    let observed_missing = comparison_missing(comparison);
    let declared_missing = {
        let mut missing = expectation.missing.clone();
        missing.sort();
        missing.dedup();
        missing
    };
    require_equal(
        "missing baseline families",
        observed_missing.join(","),
        declared_missing.join(","),
    )
}

fn comparison_labels(comparison: &crate::comparisons::BaselineComparison) -> Vec<String> {
    let mut labels: Vec<String> = comparison
        .groups
        .iter()
        .flat_map(|group| group.available.keys().cloned())
        .collect();
    labels.sort();
    labels.dedup();
    labels
}

fn comparison_missing(comparison: &crate::comparisons::BaselineComparison) -> Vec<String> {
    let mut missing: Vec<String> = comparison
        .groups
        .iter()
        .flat_map(|group| group.missing.keys().map(|family| family.name().to_owned()))
        .collect();
    missing.sort();
    missing.dedup();
    missing
}

fn check_scores(
    comparison: &crate::comparisons::BaselineComparison,
    expected: &std::collections::BTreeMap<String, f64>,
) -> Result<(), String> {
    for (label, score) in expected {
        let observed = comparison
            .groups
            .iter()
            .find_map(|group| group.available.get(label))
            .ok_or_else(|| format!("the comparison holds no run labelled {label}"))?;
        require_equal(&format!("{label} score"), observed.score, *score)?;
    }
    Ok(())
}

fn check_baseline_metrics(
    run: &Run,
    baselines: &[crate::comparisons::BaselineRun],
    expectation: &BaselineExpectation,
) -> Result<(), String> {
    for mode in &run.modes {
        let name = mode.mode.name();
        let baseline = baselines
            .iter()
            .find(|baseline| baseline.family == mode.mode.family())
            .ok_or_else(|| format!("the run holds no measured baseline for {name}"))?;
        require_equal(
            &format!("{name} baseline cases"),
            metric_count(baseline.metrics.cases),
            run.scored_questions,
        )?;
        let declared = expectation
            .correct_per_mode
            .get(name)
            .copied()
            .ok_or_else(|| format!("no expected correct count for mode {name}; expected one"))?;
        require_equal(
            &format!("{name} baseline correct answers"),
            metric_count(baseline.metrics.correct),
            declared,
        )?;
        require_equal(
            &format!("{name} task input digest"),
            baseline.task_input_digest.clone(),
            run.task_input_digest.clone(),
        )?;
        require_equal(
            &format!("{name} fixture digest"),
            baseline.manifest.fixture_manifest_digest.clone(),
            run.fixture_digest.clone(),
        )?;
        require_equal(
            &format!("{name} manifest revision"),
            baseline.manifest.run_id.clone(),
            manifest_run_id(&run.history_id, mode.mode, &run.revision),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_indices_are_bounded_and_distinct() {
        assert!(record_id(0x10, 0).is_ok());
        assert!(record_id(0x10, MAX_HISTORY_RECORDS - 1).is_ok());
        assert!(record_id(0x10, MAX_HISTORY_RECORDS).is_err());
        assert_ne!(
            record_id(0x10, 0).expect("first"),
            record_id(0x10, 1).expect("second")
        );
        assert!(record_id(0xF8, MAX_HISTORY_RECORDS - 1).is_err());
    }

    #[test]
    fn narrowing_keeps_only_the_asked_claim() {
        let history = crate::receipts::SyntheticHistory {
            format: crate::receipts::HISTORY_FORMAT.to_owned(),
            version: crate::receipts::HISTORY_SCHEMA_VERSION,
            history_id: "history".to_owned(),
            scope: "project:cedar".to_owned(),
            description: "narrowing".to_owned(),
            events: Vec::new(),
            expected_claims: vec![
                crate::receipts::ExpectedClaim {
                    id: "claim-a".to_owned(),
                    label: crate::receipts::ExpectedLabel::Known {
                        value: "alpha".to_owned(),
                    },
                    evidence: Vec::new(),
                },
                crate::receipts::ExpectedClaim {
                    id: "claim-b".to_owned(),
                    label: crate::receipts::ExpectedLabel::Known {
                        value: "beta".to_owned(),
                    },
                    evidence: Vec::new(),
                },
            ],
            questions: Vec::new(),
        };
        let narrowed = narrow_history(&history, "claim-b");
        assert_eq!(narrowed.expected_claims.len(), 1);
        assert_eq!(narrowed.expected_claims[0].id, "claim-b");
    }

    #[test]
    fn run_manifest_names_the_history_mode_and_revision() {
        assert_eq!(
            manifest_run_id("history", Mode::LexicalStructured, "revision"),
            "history:lexical-structured:revision"
        );
    }
}
