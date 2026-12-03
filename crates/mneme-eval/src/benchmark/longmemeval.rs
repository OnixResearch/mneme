//! LongMemEval retrieval: every question's haystack ranked at session or turn
//! granularity, as `src/retrieval/run_retrieval.py` builds and scores it.

use serde::Deserialize;

/// The reference harness this protocol follows.
pub const HARNESS_REVISION: &str =
    "github.com/xiaowu0162/LongMemEval@9e0b455f4ef0e2ab8f2e582289761153549043fc";
/// The reference cut-offs.
pub const K_VALUES: [usize; 6] = [1, 3, 5, 10, 30, 50];

const CONSTRAINTS: [&str; 3] = [
    "MIT licence; read from a local copy that the repository never commits or downloads",
    "retrieval only: no reader, judge or online call takes part",
    "results are not question-answering accuracy and are not comparable with QA leaderboards",
];

/// What one corpus document is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Granularity {
    /// One document per haystack session: its user turns joined by a space.
    Session,
    /// One document per user turn.
    Turn,
}

impl Granularity {
    /// The granularity named `session` or `turn`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "session" => Some(Granularity::Session),
            "turn" => Some(Granularity::Turn),
            _ => None,
        }
    }

    /// The reference name.
    pub const fn name(self) -> &'static str {
        match self {
            Granularity::Session => "session",
            Granularity::Turn => "turn",
        }
    }

    fn headline(self) -> Vec<String> {
        let names: &[&str] = match self {
            Granularity::Session => &[
                "session/recall_all@5",
                "session/ndcg_any@5",
                "session/recall_all@10",
                "session/ndcg_any@10",
            ],
            Granularity::Turn => &[
                "turn/recall_all@5",
                "turn/ndcg_any@5",
                "turn/recall_all@10",
                "turn/ndcg_any@10",
                "turn/recall_all@50",
                "turn/ndcg_any@50",
            ],
        };
        names.iter().map(|name| (*name).to_owned()).collect()
    }
}

/// One evaluation instance, with the fields the retrieval protocol reads.
#[derive(Debug, Deserialize)]
struct Instance {
    question_id: String,
    question_type: String,
    question: String,
    haystack_session_ids: Vec<String>,
    haystack_sessions: Vec<Vec<Turn>>,
}

#[derive(Debug, Deserialize)]
struct Turn {
    role: String,
    content: String,
    has_answer: Option<bool>,
}

/// One question's corpus: document texts and their reference identifiers.
#[derive(Debug, PartialEq, Eq)]
struct Corpus {
    texts: Vec<String>,
    ids: Vec<String>,
}

/// `process_item_flat_index` over the whole haystack. Evidence documents keep
/// `answer` in their identifier; an answer session or turn without a labelled
/// user turn is renamed to `noans`.
fn corpus(instance: &Instance, granularity: Granularity) -> Result<Corpus, String> {
    if instance.haystack_session_ids.len() != instance.haystack_sessions.len() {
        return Err(format!(
            "{} haystack session ids for {} sessions",
            instance.haystack_session_ids.len(),
            instance.haystack_sessions.len()
        ));
    }
    let mut corpus = Corpus {
        texts: Vec::new(),
        ids: Vec::new(),
    };
    for (session_id, turns) in instance
        .haystack_session_ids
        .iter()
        .zip(&instance.haystack_sessions)
    {
        match granularity {
            Granularity::Session => add_session(&mut corpus, session_id, turns),
            Granularity::Turn => add_turns(&mut corpus, session_id, turns),
        }
    }
    Ok(corpus)
}

fn add_session(corpus: &mut Corpus, session_id: &str, turns: &[Turn]) {
    let user: Vec<&Turn> = turns.iter().filter(|turn| turn.role == "user").collect();
    let text = user
        .iter()
        .map(|turn| turn.content.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let is_unlabelled = user.iter().all(|turn| turn.has_answer != Some(true));
    let id = if session_id.contains("answer") && is_unlabelled {
        session_id.replace("answer", "noans")
    } else {
        session_id.to_owned()
    };
    corpus.texts.push(text);
    corpus.ids.push(id);
}

fn add_turns(corpus: &mut Corpus, session_id: &str, turns: &[Turn]) {
    for (index, turn) in turns.iter().enumerate() {
        if turn.role != "user" {
            continue;
        }
        let id = format!("{session_id}_{}", index.saturating_add(1));
        let id = if session_id.contains("answer") && turn.has_answer != Some(true) {
            id.replace("answer", "noans")
        } else {
            id
        };
        corpus.texts.push(turn.content.clone());
        corpus.ids.push(id);
    }
}

/// Why the reference leaves a question out of its averages.
fn exclusion(instance: &Instance) -> Option<&'static str> {
    if instance.question_id.contains("_abs") {
        return Some("abstention");
    }
    let has_label = instance
        .haystack_sessions
        .iter()
        .flatten()
        .any(|turn| turn.role == "user" && turn.has_answer == Some(true));
    (!has_label).then_some("no-target")
}

/// Metrics at every cut-off for one ranking.
fn metrics(
    order: &[usize],
    correct: &std::collections::BTreeSet<&str>,
    ids: &[&str],
    granularity: Granularity,
) -> std::collections::BTreeMap<String, f64> {
    let mut values = std::collections::BTreeMap::new();
    for k in K_VALUES {
        match granularity {
            Granularity::Session => {
                let recall = super::metrics::longmemeval_recall(order, correct, ids, k);
                insert_recall(&mut values, "session", k, recall);
            }
            Granularity::Turn => {
                let turn = super::metrics::longmemeval_recall(order, correct, ids, k);
                insert_recall(&mut values, "turn", k, turn);
                let session = super::metrics::longmemeval_turn_to_session(order, correct, ids, k);
                insert_recall(&mut values, "session", k, session);
            }
        }
    }
    values
}

fn insert_recall(
    values: &mut std::collections::BTreeMap<String, f64>,
    level: &str,
    k: usize,
    recall: super::metrics::Recall,
) {
    values.insert(format!("{level}/recall_any@{k}"), recall.any);
    values.insert(format!("{level}/recall_all@{k}"), recall.all);
    values.insert(format!("{level}/ndcg_any@{k}"), recall.ndcg);
}

/// Rank every question of a LongMemEval file and score the rankings.
///
/// `progress` is called with the number of questions done and the total.
pub fn run(
    path: &std::path::Path,
    granularity: Granularity,
    options: &super::Options,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<super::Report, String> {
    let (input, instances) = read_instances(path)?;
    let selected = options
        .limit
        .unwrap_or(instances.len())
        .min(instances.len());
    let (rows, ingest) = rank_instances(&instances, selected, granularity, options, progress);
    report(
        rows,
        inputs(input, instances.len(), ingest),
        granularity,
        options,
    )
}

fn rank_instances(
    instances: &[Instance],
    selected: usize,
    granularity: Granularity,
    options: &super::Options,
    progress: &mut dyn FnMut(usize, usize),
) -> (Vec<super::report::QueryRow>, Vec<u64>) {
    let mut rows = Vec::with_capacity(selected);
    let mut ingest = Vec::with_capacity(selected);
    for (done, instance) in instances.iter().take(selected).enumerate() {
        rows.push(question(instance, granularity, options, &mut ingest));
        progress(done.saturating_add(1), selected);
    }
    (rows, ingest)
}

fn inputs(input: super::report::InputFile, dataset_queries: usize, ingest: Vec<u64>) -> Inputs {
    Inputs {
        input,
        dataset_queries,
        ingest,
    }
}

fn read_instances(
    path: &std::path::Path,
) -> Result<(super::report::InputFile, Vec<Instance>), String> {
    let (input, bytes) = super::report::InputFile::read(path)?;
    let instances: Vec<Instance> = serde_json::from_slice(&bytes)
        .map_err(|error| format!("{} is not a LongMemEval file: {error}", path.display()))?;
    drop(bytes);
    Ok((input, instances))
}

/// What a run read and spent, for its report.
struct Inputs {
    input: super::report::InputFile,
    dataset_queries: usize,
    ingest: Vec<u64>,
}

fn report(
    rows: Vec<super::report::QueryRow>,
    inputs: Inputs,
    granularity: Granularity,
    options: &super::Options,
) -> Result<super::Report, String> {
    debug_assert!(rows.len() <= inputs.dataset_queries);
    let retrievers = super::summarize(&rows, &options.retrievers);
    debug_assert_eq!(retrievers.len(), options.retrievers.len());
    let adapter = adapter(options, granularity)?;
    let incomplete_reasons =
        super::incomplete_reasons(&rows, inputs.dataset_queries, &options.retrievers);
    Ok(super::Report {
        format: super::REPORT_FORMAT.to_owned(),
        version: super::REPORT_VERSION,
        benchmark: "longmemeval".to_owned(),
        adapter,
        binary_version: super::binary_version(),
        source_revision: super::source_revision(),
        generated_at: options.generated_at.clone(),
        inputs: vec![inputs.input],
        granularity: Some(granularity.name().to_owned()),
        task: None,
        condition: None,
        corpus_scope: None,
        preprocessing_sha256: None,
        exclusions_sha256: None,
        candidate_input_sha256: None,
        k_values: K_VALUES.to_vec(),
        ranked_depth: options.ranked_depth,
        limit: options.limit,
        dataset_queries: inputs.dataset_queries,
        complete: incomplete_reasons.is_empty(),
        incomplete_reasons,
        exclusions: super::exclusions(&rows),
        ingest: (!inputs.ingest.is_empty()).then(|| super::timing(&inputs.ingest)),
        headline: granularity.headline(),
        averaging: super::Averaging::Queries,
        retrievers,
        queries: rows,
    })
}

fn adapter(
    options: &super::Options,
    granularity: Granularity,
) -> Result<crate::comparisons::ExternalBenchmarkAdapter, String> {
    super::declaration(
        crate::comparisons::ExternalBenchmark::LongMemEval,
        &options.dataset_revision,
        HARNESS_REVISION,
        &preprocessing(granularity),
        &CONSTRAINTS,
    )
}

fn preprocessing(granularity: Granularity) -> String {
    let unit = match granularity {
        Granularity::Session => {
            "one document per haystack session, its user turns joined by a space"
        }
        Granularity::Turn => "one document per user turn, identified as <session>_<turn position>",
    };
    format!(
        "{unit}; the query is the question text; documents whose identifier contains \
         \"answer\" are the evidence; abstention questions and questions without a labelled \
         user turn are left out of the averages (run_retrieval.py, eval_utils.py)"
    )
}

/// Rank one question with every retriever.
fn question(
    instance: &Instance,
    granularity: Granularity,
    options: &super::Options,
    ingest: &mut Vec<u64>,
) -> super::report::QueryRow {
    let mut row = row_header(instance);
    let corpus = match corpus(instance, granularity) {
        Ok(corpus) => corpus,
        Err(reason) => {
            fail_all(&mut row, &options.retrievers, &reason, granularity);
            return row;
        }
    };
    let scorer = Scorer::new(&corpus, granularity, options.ranked_depth);
    row.results = scorer.results(&corpus, instance, &options.retrievers, ingest);
    row
}

fn row_header(instance: &Instance) -> super::report::QueryRow {
    super::report::QueryRow {
        id: instance.question_id.clone(),
        subset: instance.question_type.clone(),
        scene: None,
        excluded: exclusion(instance).map(str::to_owned),
        results: std::collections::BTreeMap::new(),
    }
}

/// Scores the rankings of one question.
struct Scorer<'a> {
    ids: Vec<&'a str>,
    correct: std::collections::BTreeSet<&'a str>,
    granularity: Granularity,
    depth: usize,
}

impl<'a> Scorer<'a> {
    fn new(corpus: &'a Corpus, granularity: Granularity, depth: usize) -> Self {
        let ids: Vec<&str> = corpus.ids.iter().map(String::as_str).collect();
        let correct: std::collections::BTreeSet<&str> = ids
            .iter()
            .copied()
            .filter(|id| id.contains("answer"))
            .collect();
        Scorer {
            ids,
            correct,
            granularity,
            depth,
        }
    }

    fn empty(granularity: Granularity) -> Self {
        Scorer {
            ids: Vec::new(),
            correct: std::collections::BTreeSet::new(),
            granularity,
            depth: 0,
        }
    }

    fn score(&self, ranking: super::Ranking<'_>) -> super::report::QueryResult {
        let values = metrics(ranking.order, &self.correct, &self.ids, self.granularity);
        super::result(ranking, &self.ids, self.depth, values)
    }

    fn results(
        &self,
        corpus: &Corpus,
        instance: &Instance,
        retrievers: &[super::Retriever],
        ingest: &mut Vec<u64>,
    ) -> std::collections::BTreeMap<String, super::report::QueryResult> {
        let mut results = self.bm25_all(&corpus.texts, &instance.question, retrievers);
        let texts: Vec<&str> = corpus.texts.iter().map(String::as_str).collect();
        results.extend(
            self.mneme(&texts, &instance.question, retrievers, ingest)
                .into_iter()
                .map(|(retriever, result)| (retriever.id().to_owned(), result)),
        );
        results
    }

    fn bm25_all(
        &self,
        texts: &[String],
        query: &str,
        retrievers: &[super::Retriever],
    ) -> std::collections::BTreeMap<String, super::report::QueryResult> {
        let mut results = std::collections::BTreeMap::new();
        for retriever in retrievers {
            if let Some(tokenizer) = retriever.tokenizer() {
                let result = self.bm25(texts, query, tokenizer);
                results.insert(retriever.id().to_owned(), result);
            }
        }
        results
    }

    fn bm25(
        &self,
        texts: &[String],
        query: &str,
        tokenizer: super::bm25::Tokenizer,
    ) -> super::report::QueryResult {
        let documents: Vec<Vec<String>> = texts.iter().map(|text| tokenizer.tokens(text)).collect();
        let statistics = super::bm25::Statistics::new(&documents);
        let index = super::bm25::Scorer::new(&statistics, &documents);
        let (order, micros) = super::measure(|| index.ranking(&tokenizer.tokens(query)));
        self.score(super::Ranking {
            order: &order,
            status: "complete",
            reason: None,
            micros,
        })
    }

    fn mneme(
        &self,
        texts: &[&str],
        query: &str,
        retrievers: &[super::Retriever],
        ingest: &mut Vec<u64>,
    ) -> Vec<(super::Retriever, super::report::QueryResult)> {
        let selected = selected_retrievers(retrievers);
        if selected.is_empty() {
            return Vec::new();
        }
        let configurations = configurations(&selected);
        let answers = match rank_scene(texts, query, &configurations, ingest) {
            Ok(answers) => answers,
            Err(reason) => return self.failed_for(&selected, &reason),
        };
        self.answer_results(&selected, answers)
    }

    fn answer_results(
        &self,
        selected: &[(super::Retriever, super::recall::Configuration)],
        answers: Vec<super::recall::Ranked>,
    ) -> Vec<(super::Retriever, super::report::QueryResult)> {
        let mut answers = answers.into_iter();
        selected
            .iter()
            .map(|(retriever, _)| {
                let result = match answers.next() {
                    Some(ranked) => self.scored(ranked),
                    None => self.failed("recall returned no answer for this configuration"),
                };
                (*retriever, result)
            })
            .collect()
    }

    fn scored(&self, ranked: super::recall::Ranked) -> super::report::QueryResult {
        self.score(super::Ranking {
            order: &ranked.order,
            status: ranked.status,
            reason: ranked.reason,
            micros: ranked.micros,
        })
    }

    fn failed_for(
        &self,
        selected: &[(super::Retriever, super::recall::Configuration)],
        reason: &str,
    ) -> Vec<(super::Retriever, super::report::QueryResult)> {
        selected
            .iter()
            .map(|(retriever, _)| (*retriever, self.failed(reason)))
            .collect()
    }

    fn failed(&self, reason: &str) -> super::report::QueryResult {
        self.score(super::Ranking {
            order: &[],
            status: "failed",
            reason: Some(reason.to_owned()),
            micros: 0,
        })
    }
}

fn selected_retrievers(
    retrievers: &[super::Retriever],
) -> Vec<(super::Retriever, super::recall::Configuration)> {
    retrievers
        .iter()
        .filter_map(|retriever| {
            retriever
                .recall()
                .map(|configuration| (*retriever, configuration))
        })
        .collect()
}

fn configurations(
    selected: &[(super::Retriever, super::recall::Configuration)],
) -> Vec<super::recall::Configuration> {
    selected
        .iter()
        .map(|(_, configuration)| *configuration)
        .collect()
}

fn rank_scene(
    texts: &[&str],
    query: &str,
    configurations: &[super::recall::Configuration],
    ingest: &mut Vec<u64>,
) -> Result<Vec<super::recall::Ranked>, String> {
    let (scene, commit_micros) = super::measure(|| super::recall::Scene::ingest(texts));
    let mut scene = scene?;
    let answers = scene.rank(&[query], configurations);
    ingest.push(commit_micros.saturating_add(answers.index_micros));
    Ok(answers.ranked.into_iter().next().unwrap_or_default())
}

/// Every retriever fails a question whose haystack cannot be read.
fn fail_all(
    row: &mut super::report::QueryRow,
    retrievers: &[super::Retriever],
    reason: &str,
    granularity: Granularity,
) {
    let scorer = Scorer::empty(granularity);
    for retriever in retrievers {
        row.results
            .insert(retriever.id().to_owned(), scorer.failed(reason));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(role: &str, content: &str, has_answer: Option<bool>) -> Turn {
        Turn {
            role: role.to_owned(),
            content: content.to_owned(),
            has_answer,
        }
    }

    fn instance() -> Instance {
        Instance {
            question_id: "q1".to_owned(),
            question_type: "single-session-user".to_owned(),
            question: "Where did I park?".to_owned(),
            haystack_session_ids: vec!["s1".to_owned(), "answer_a1".to_owned()],
            haystack_sessions: vec![
                vec![turn("user", "hello", None), turn("assistant", "hi", None)],
                vec![
                    turn("user", "I parked on level 3", Some(true)),
                    turn("assistant", "noted", None),
                    turn("user", "thanks", Some(false)),
                ],
            ],
        }
    }

    #[test]
    fn session_documents_join_user_turns_and_keep_labelled_answers() {
        let corpus = corpus(&instance(), Granularity::Session).expect("corpus");
        assert_eq!(corpus.ids, vec!["s1", "answer_a1"]);
        assert_eq!(corpus.texts[1], "I parked on level 3 thanks");
    }

    #[test]
    fn turn_documents_rename_unlabelled_turns_of_answer_sessions() {
        let corpus = corpus(&instance(), Granularity::Turn).expect("corpus");
        assert_eq!(corpus.ids, vec!["s1_1", "answer_a1_1", "noans_a1_3"]);
        assert_eq!(corpus.texts, vec!["hello", "I parked on level 3", "thanks"]);
    }

    #[test]
    fn an_answer_session_without_a_labelled_user_turn_is_not_evidence() {
        let mut unlabelled = instance();
        unlabelled.haystack_sessions[1][0].has_answer = Some(false);
        let corpus = corpus(&unlabelled, Granularity::Session).expect("corpus");
        assert_eq!(corpus.ids, vec!["s1", "noans_a1"]);
        assert_eq!(exclusion(&unlabelled), Some("no-target"));
    }

    #[test]
    fn abstention_questions_are_excluded_first() {
        let mut abstention = instance();
        abstention.question_id = "q1_abs".to_owned();
        assert_eq!(exclusion(&abstention), Some("abstention"));
        assert_eq!(exclusion(&instance()), None);
    }

    #[test]
    fn mismatched_haystacks_are_refused() {
        let mut broken = instance();
        broken.haystack_session_ids.pop();
        assert!(corpus(&broken, Granularity::Session).is_err());
    }
}
