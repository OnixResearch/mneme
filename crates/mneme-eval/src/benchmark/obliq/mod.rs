//! OBLIQ-Bench retrieval over one named task and one judgement condition.

mod loader;
mod ranking;

/// The upstream dataset revision used for the current corpus-size checks.
pub const CURRENT_REVISION: &str = "e5014c0371b0a8d03ce6c2a5b5ccbd4c0df5023c";
/// The stable protocol identity for this adapter.
pub const HARNESS_REVISION: &str = "mneme-eval::benchmark::obliq@1";
/// Required metric cut-offs.
pub const K_VALUES: [usize; 3] = [10, 50, 100];

const PREPROCESSING: &str = "OBLIQ-Bench retrieval protocol v1: use the original _id and text fields; \
     retain corpus file order and every query in query file order; generate candidate rankings \
     and indexes from corpus and query text only, never qrels; apply per-query or task-wide exclusions to the \
     complete candidate order before metrics and ranked-depth truncation; score only with the \
     separately selected gold or pooled TREC qrels; Recall uses positive labels and nDCG uses \
     graded labels; absent upstream exclusion files mean the canonical empty map {}; metrics are \
     Recall@10/50/100 and nDCG@10/50";

const CONSTRAINTS: [&str; 3] = [
    "OBLIQ-Bench is CC-BY-4.0; cite Tchuindjo, Shah and Khattab (2026)",
    "retrieval only: no reader, judge, model call or oracle evidence is used",
    "corpus and query files are caller-supplied local inputs and are never published",
];

/// One of the dataset's five independent retrieval tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// Math proof-strategy analogues.
    Math,
    /// Cross-topic author writing-style analogues.
    Writing,
    /// Implicit geopolitical stance in tweets.
    Twitter,
    /// Behavioral failures in conversations.
    Wildchat,
    /// Fuzzy congressional-hearing retrieval.
    Congress,
}

impl Task {
    /// Parse one documented task id.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "math" => Some(Task::Math),
            "writing" => Some(Task::Writing),
            "twitter" => Some(Task::Twitter),
            "wildchat" => Some(Task::Wildchat),
            "congress" => Some(Task::Congress),
            _ => None,
        }
    }

    /// Stable task identifier used in commands and reports.
    pub const fn id(self) -> &'static str {
        match self {
            Task::Math => "math",
            Task::Writing => "writing",
            Task::Twitter => "twitter",
            Task::Wildchat => "wildchat",
            Task::Congress => "congress",
        }
    }

    pub(super) const fn path(self) -> &'static str {
        match self {
            Task::Math => "analogues/math",
            Task::Writing => "analogues/writing",
            Task::Twitter => "descriptive/twitter",
            Task::Wildchat => "descriptive/wildchat",
            Task::Congress => "tip-of-tongue/congress",
        }
    }

    pub(super) const fn exclusion_file(self) -> Option<&'static str> {
        match self {
            Task::Math | Task::Writing => Some("per_query_excluded_ids.json"),
            Task::Wildchat => Some("excluded_ids.json"),
            Task::Twitter | Task::Congress => None,
        }
    }

    pub(super) const fn corpus_documents(self) -> usize {
        match self {
            Task::Math => 3_508,
            Task::Writing => 10_389,
            Task::Twitter => 72_122,
            Task::Wildchat => 507_729,
            Task::Congress => 213_650,
        }
    }

    pub(super) const fn query_count(self) -> usize {
        match self {
            Task::Math => 151,
            Task::Writing => 512,
            Task::Twitter => 281,
            Task::Wildchat => 40,
            Task::Congress => 254,
        }
    }
}

/// Gold labels or the expanded pooled judgments, never both in one run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judgements {
    /// Original task qrels.
    Gold,
    /// Expanded pooled qrels where published.
    Pooled,
}

impl Judgements {
    /// Parse one documented condition.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "gold" => Some(Judgements::Gold),
            "pooled" => Some(Judgements::Pooled),
            _ => None,
        }
    }

    /// Stable condition id used in reports.
    pub const fn id(self) -> &'static str {
        match self {
            Judgements::Gold => "gold",
            Judgements::Pooled => "pooled",
        }
    }

    pub(super) const fn file(self) -> &'static str {
        match self {
            Judgements::Gold => "qrels.tsv",
            Judgements::Pooled => "qrels_pool.tsv",
        }
    }
}

/// Declares whether the supplied corpus is complete or intentionally reduced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorpusScope {
    /// The complete upstream task corpus.
    Full,
    /// A locally declared corpus subset.
    Reduced,
}

impl CorpusScope {
    /// Parse the explicit corpus scope.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "full" => Some(CorpusScope::Full),
            "reduced" => Some(CorpusScope::Reduced),
            _ => None,
        }
    }

    /// Stable scope id used in reports.
    pub const fn id(self) -> &'static str {
        match self {
            CorpusScope::Full => "full",
            CorpusScope::Reduced => "reduced",
        }
    }
}

/// Inputs for one task, judgment condition and corpus scope.
pub struct RunRequest<'a> {
    /// Caller-supplied dataset snapshot directory.
    pub data_dir: &'a std::path::Path,
    /// The independently evaluated dataset task.
    pub task: Task,
    /// The sole qrels condition used for scoring.
    pub judgements: Judgements,
    /// Whether the supplied corpus is complete or intentionally reduced.
    pub corpus_scope: CorpusScope,
    /// Shared benchmark ranking and report options.
    pub options: &'a super::Options,
}

/// Run one task against exactly one qrels condition.
pub fn run(
    request: RunRequest<'_>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<super::Report, String> {
    validate_revision(&request.options.dataset_revision)?;
    if request.options.retrievers.is_empty() {
        return Err("OBLIQ requires at least one BM25 or native retriever".to_owned());
    }
    let loaded = loader::load(
        request.data_dir,
        request.task,
        request.judgements,
        request.corpus_scope,
        &request.options.dataset_revision,
    )?;
    let selected = request
        .options
        .limit
        .unwrap_or(loaded.queries.len())
        .min(loaded.queries.len());
    let queries = &loaded.queries[..selected];
    let ids: Vec<&str> = loaded.corpus.ids.iter().map(String::as_str).collect();
    let (rankings, ingest) =
        ranking::generate(&loaded.corpus, queries, &request.options.retrievers);
    let scoring = QueryScoring {
        loaded: &loaded,
        rankings: &rankings,
        ids: &ids,
        options: request.options,
    };
    let mut rows = Vec::with_capacity(selected);
    for (index, query) in queries.iter().enumerate() {
        rows.push(scoring.query_row(query, index)?);
        progress(index.saturating_add(1), selected);
    }
    build_report(
        rows,
        loaded,
        (request.task, request.judgements, request.corpus_scope),
        ingest,
        request.options,
    )
}

fn validate_revision(revision: &str) -> Result<(), String> {
    if revision.len() != 40
        || !revision
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    {
        return Err(
            "OBLIQ --dataset-revision must be a 40-character lowercase immutable commit SHA"
                .to_owned(),
        );
    }
    Ok(())
}

struct QueryScoring<'a> {
    loaded: &'a loader::TaskData,
    rankings: &'a [ranking::RankedSet],
    ids: &'a [&'a str],
    options: &'a super::Options,
}

impl QueryScoring<'_> {
    fn query_row(
        &self,
        query: &loader::Query,
        index: usize,
    ) -> Result<super::report::QueryRow, String> {
        let judgements = super::metrics::Judgements::new(self.labels(query)?);
        let excluded = self.loaded.exclusions.for_query(&query.id);
        let results = self
            .rankings
            .iter()
            .map(|set| self.score_result(query, index, set, excluded, &judgements))
            .collect::<Result<_, _>>()?;
        Ok(super::report::QueryRow {
            id: query.id.clone(),
            subset: self.loaded.task.id().to_owned(),
            scene: None,
            excluded: None,
            results,
        })
    }

    fn labels<'a>(
        &'a self,
        query: &loader::Query,
    ) -> Result<&'a std::collections::BTreeMap<String, i64>, String> {
        self.loaded
            .qrels
            .get(&query.id)
            .ok_or_else(|| format!("query {:?} has no selected qrels", query.id))
    }

    fn score_result(
        &self,
        query: &loader::Query,
        index: usize,
        set: &ranking::RankedSet,
        excluded: Option<&[String]>,
        judgements: &super::metrics::Judgements<'_>,
    ) -> Result<(String, super::report::QueryResult), String> {
        let ranked = set.ranked.get(index).ok_or_else(|| {
            format!(
                "no ranking for query {:?} in {}",
                query.id,
                set.retriever.id()
            )
        })?;
        let filtered = filter_order(&ranked.order, self.ids, excluded);
        let result = self.scored_result(ranked, &filtered, judgements);
        Ok((set.retriever.id().to_owned(), result))
    }

    fn scored_result(
        &self,
        ranked: &super::recall::Ranked,
        filtered: &[usize],
        judgements: &super::metrics::Judgements<'_>,
    ) -> super::report::QueryResult {
        let values = super::metrics::score_ranking(filtered, self.ids, Some(judgements), &K_VALUES);
        super::result(
            super::Ranking {
                order: filtered,
                status: ranked.status,
                reason: ranked.reason.clone(),
                micros: ranked.micros,
            },
            self.ids,
            self.options.ranked_depth,
            required_metrics(values),
        )
    }
}

fn filter_order<'a>(
    order: &'a [usize],
    ids: &[&str],
    excluded: Option<&[String]>,
) -> std::borrow::Cow<'a, [usize]> {
    let Some(excluded) = excluded.filter(|items| !items.is_empty()) else {
        return std::borrow::Cow::Borrowed(order);
    };
    std::borrow::Cow::Owned(ranking::without_excluded(order, ids, excluded))
}

fn required_metrics(
    values: std::collections::BTreeMap<String, f64>,
) -> std::collections::BTreeMap<String, f64> {
    ["recall@10", "recall@50", "recall@100", "ndcg@10", "ndcg@50"]
        .into_iter()
        .filter_map(|name| values.get(name).map(|value| (name.to_owned(), *value)))
        .collect()
}

fn build_report(
    rows: Vec<super::report::QueryRow>,
    loaded: loader::TaskData,
    identity: (Task, Judgements, CorpusScope),
    ingest: Vec<u64>,
    options: &super::Options,
) -> Result<super::Report, String> {
    let (task, judgements, corpus_scope) = identity;
    debug_assert!(rows.len() <= loaded.queries.len());
    let retrievers = super::summarize(&rows, &options.retrievers);
    debug_assert_eq!(retrievers.len(), options.retrievers.len());
    let preprocessing = preprocessing(task, judgements, corpus_scope);
    let preprocessed_sha256 = sha256_prefixed(preprocessing.as_bytes());
    let candidate_sha256 =
        loaded.candidate_input_sha256(&options.dataset_revision, corpus_scope, PREPROCESSING)?;
    let exclusions_sha256 = format!("sha256:{}", loaded.exclusions_sha256()?);
    let revision = format!(
        "huggingface.co/datasets/dianetc/OBLIQ-Bench@{}",
        options.dataset_revision
    );
    let adapter = super::declaration(
        crate::comparisons::ExternalBenchmark::Obliq,
        &revision,
        HARNESS_REVISION,
        &preprocessing,
        &CONSTRAINTS,
    )?;
    let dataset_queries = loaded.queries.len();
    let incomplete_reasons = super::incomplete_reasons(&rows, dataset_queries, &options.retrievers);
    Ok(super::Report {
        format: super::REPORT_FORMAT.to_owned(),
        version: super::REPORT_VERSION,
        benchmark: "obliq".to_owned(),
        adapter,
        binary_version: super::binary_version(),
        source_revision: super::source_revision(),
        generated_at: options.generated_at.clone(),
        inputs: loaded.inputs,
        granularity: None,
        task: Some(task.id().to_owned()),
        condition: Some(judgements.id().to_owned()),
        corpus_scope: Some(corpus_scope.id().to_owned()),
        preprocessing_sha256: Some(preprocessed_sha256),
        exclusions_sha256: Some(exclusions_sha256),
        candidate_input_sha256: Some(candidate_sha256),
        k_values: K_VALUES.to_vec(),
        ranked_depth: options.ranked_depth,
        limit: options.limit,
        dataset_queries,
        complete: incomplete_reasons.is_empty(),
        incomplete_reasons,
        exclusions: super::exclusions(&rows),
        ingest: (!ingest.is_empty()).then(|| super::timing(&ingest)),
        headline: ["recall@10", "recall@50", "recall@100", "ndcg@10", "ndcg@50"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        averaging: super::Averaging::Queries,
        retrievers,
        queries: rows,
    })
}

fn preprocessing(task: Task, judgements: Judgements, corpus_scope: CorpusScope) -> String {
    format!(
        "{PREPROCESSING}; task={}; judgement-set={}; corpus-scope={}",
        task.id(),
        judgements.id(),
        corpus_scope.id()
    )
}

fn sha256_prefixed(bytes: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes(bytes).to_hex()
    )
}

#[cfg(test)]
mod tests;
