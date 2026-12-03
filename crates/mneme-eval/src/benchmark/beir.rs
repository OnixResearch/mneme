//! BEIR retrieval over one shared corpus, with the standard local corpus,
//! query and qrels files.

use serde::Deserialize;

/// This adapter follows the BEIR input protocol without claiming an upstream
/// harness revision that the local dataset does not provide.
pub const HARNESS_REVISION: &str = "mneme-eval::benchmark::beir@1";
/// Cut-offs used by the existing TREC-style benchmark metrics.
pub const K_VALUES: [usize; 5] = super::metrics::TREC_K_VALUES;

const CONSTRAINTS: [&str; 3] = [
    "the dataset's upstream licence applies; read from a local copy that the repository never commits or downloads",
    "retrieval only: no reader, judge or online call takes part",
    "results are not question-answering accuracy",
];

const PREPROCESSING: &str = "flat BM25 baselines index title + \" \" + text in corpus file order; \
     Mneme recall indexes non-empty title as Markdown H1 (TitleOrLabel) and text as body \
     (BodyOrValue) in corpus file order; only query IDs named in qrels are judged, kept in \
     queries.jsonl order; each query ranks against the full shared corpus; qrels are \
     query-id/corpus-id/score TSV with graded nonnegative labels; nDCG, recall and capped \
     recall use the existing TREC-style metrics";

#[derive(Debug, Deserialize)]
struct Document {
    #[serde(rename = "_id")]
    id: String,
    #[serde(default = "String::new")]
    title: String,
    text: String,
}

#[derive(Debug, Deserialize)]
struct Query {
    #[serde(rename = "_id")]
    id: String,
    text: String,
}

struct Corpus {
    ids: Vec<String>,
    flat_texts: Vec<String>,
    fielded_texts: Vec<String>,
}

struct Dataset {
    inputs: Vec<super::report::InputFile>,
    corpus: Corpus,
    queries: Vec<Query>,
    qrels: std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
}

struct Rankings {
    retriever: super::Retriever,
    ranked: Vec<super::recall::Ranked>,
}

struct QueryScorer<'a> {
    ids: &'a [&'a str],
    qrels: &'a std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
    rankings: &'a [Rankings],
    ranked_depth: usize,
}

/// Rank every selected query over the one shared BEIR corpus.
///
/// `progress` is called with the number of selected queries done and the total.
pub fn run(
    data_dir: &std::path::Path,
    split: &str,
    options: &super::Options,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<super::Report, String> {
    let dataset = load(data_dir, split)?;
    let judged_queries: Vec<&Query> = dataset
        .queries
        .iter()
        .filter(|query| dataset.qrels.contains_key(&query.id))
        .collect();
    let selected = options
        .limit
        .unwrap_or(judged_queries.len())
        .min(judged_queries.len());
    let queries = &judged_queries[..selected];
    debug_assert_eq!(
        queries.len(),
        selected,
        "the selected slice must hold exactly the requested query count"
    );
    let ids: Vec<&str> = dataset.corpus.ids.iter().map(String::as_str).collect();
    let flat_texts: Vec<&str> = dataset
        .corpus
        .flat_texts
        .iter()
        .map(String::as_str)
        .collect();
    let fielded_texts: Vec<&str> = dataset
        .corpus
        .fielded_texts
        .iter()
        .map(String::as_str)
        .collect();
    let mut ingest = Vec::new();
    let mut rankings = bm25_rankings(&flat_texts, queries, &options.retrievers);
    rankings.extend(recall_rankings(
        &fielded_texts,
        queries,
        &options.retrievers,
        &mut ingest,
    ));
    let scorer = QueryScorer {
        ids: &ids,
        qrels: &dataset.qrels,
        rankings: &rankings,
        ranked_depth: options.ranked_depth,
    };
    let mut rows = Vec::with_capacity(selected);
    for (index, query) in queries.iter().enumerate() {
        rows.push(query_row(query, split, index, &scorer)?);
        progress(index.saturating_add(1), selected);
    }
    debug_assert_eq!(
        rows.len(),
        selected,
        "every selected query must produce exactly one report row"
    );
    report(rows, dataset, (data_dir, split), ingest, options)
}

fn load(data_dir: &std::path::Path, split: &str) -> Result<Dataset, String> {
    validate_split(split)?;
    let mut inputs = Vec::with_capacity(3);
    let corpus_path = data_dir.join("corpus.jsonl");
    let corpus = load_corpus(&corpus_path, &mut inputs)?;
    let queries_path = data_dir.join("queries.jsonl");
    let queries = load_queries(&queries_path, &mut inputs)?;
    let corpus_ids: std::collections::HashSet<&str> =
        corpus.ids.iter().map(String::as_str).collect();
    let query_ids: std::collections::HashSet<&str> =
        queries.iter().map(|query| query.id.as_str()).collect();
    let qrels_path = data_dir.join("qrels").join(format!("{split}.tsv"));
    let qrels = read_qrels(&qrels_path, &query_ids, &corpus_ids, &mut inputs)?;
    validate_relevance(&qrels, &qrels_path)?;
    Ok(Dataset {
        inputs,
        corpus,
        queries,
        qrels,
    })
}

fn validate_split(split: &str) -> Result<(), String> {
    if split.trim().is_empty()
        || split == "."
        || split == ".."
        || split.contains('/')
        || split.contains('\\')
    {
        return Err(format!("invalid BEIR split name {split:?}"));
    }
    Ok(())
}

fn load_corpus(
    path: &std::path::Path,
    inputs: &mut Vec<super::report::InputFile>,
) -> Result<Corpus, String> {
    let documents: Vec<Document> = read_json_lines(path, inputs)?;
    if documents.is_empty() {
        return Err(format!("{} has no corpus documents", path.display()));
    }
    let mut ids = Vec::with_capacity(documents.len());
    let mut flat_texts = Vec::with_capacity(documents.len());
    let mut fielded_texts = Vec::with_capacity(documents.len());
    for (index, document) in documents.into_iter().enumerate() {
        if document.id.trim().is_empty() {
            return Err(format!(
                "{} line {} has an empty corpus document id",
                path.display(),
                index.saturating_add(1)
            ));
        }
        flat_texts.push(format!("{} {}", document.title, document.text));
        fielded_texts.push(format_fielded_document(DocumentText {
            title: document.title.as_str(),
            text: document.text.as_str(),
        }));
        ids.push(document.id);
    }
    debug_assert_eq!(
        ids.len(),
        flat_texts.len(),
        "each corpus id must have one flat retrieval text"
    );
    debug_assert_eq!(
        ids.len(),
        fielded_texts.len(),
        "each corpus id must have one fielded retrieval text"
    );
    let mut corpus_ids = std::collections::HashSet::with_capacity(ids.len());
    for id in &ids {
        if !corpus_ids.insert(id.as_str()) {
            return Err(format!(
                "{} repeats corpus document id {id:?}",
                path.display()
            ));
        }
    }
    Ok(Corpus {
        ids,
        flat_texts,
        fielded_texts,
    })
}

/// The two BEIR document fields that feed one formatted retrieval text.
struct DocumentText<'a> {
    title: &'a str,
    text: &'a str,
}

/// Format BEIR title and text so Mneme's BM25F routes the title into
/// `TitleOrLabel` (via Markdown H1) and the text into `BodyOrValue`.
fn format_fielded_document(document: DocumentText<'_>) -> String {
    let single_line: String = document
        .title
        .chars()
        .map(|ch| if ch == '\r' || ch == '\n' { ' ' } else { ch })
        .collect();
    let clean_title = single_line.trim();
    if clean_title.is_empty() {
        document.text.to_owned()
    } else {
        format!("# {clean_title}\n\n{}", document.text)
    }
}

fn load_queries(
    path: &std::path::Path,
    inputs: &mut Vec<super::report::InputFile>,
) -> Result<Vec<Query>, String> {
    let queries: Vec<Query> = read_json_lines(path, inputs)?;
    if queries.is_empty() {
        return Err(format!("{} has no queries", path.display()));
    }
    let mut query_ids = std::collections::HashSet::with_capacity(queries.len());
    for query in &queries {
        if query.id.trim().is_empty() {
            return Err(format!("{} has an empty query id", path.display()));
        }
        if !query_ids.insert(query.id.as_str()) {
            return Err(format!(
                "{} repeats query id {:?}",
                path.display(),
                query.id
            ));
        }
    }
    Ok(queries)
}

fn validate_relevance(
    qrels: &std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
    path: &std::path::Path,
) -> Result<(), String> {
    if qrels.is_empty() {
        return Err(format!("{} has no judged queries", path.display()));
    }
    for (query_id, labels) in qrels {
        if !labels.values().any(|score| *score > 0) {
            return Err(format!(
                "{} has an empty relevant set for query {:?}",
                path.display(),
                query_id
            ));
        }
    }
    Ok(())
}

fn read_json_lines<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
    inputs: &mut Vec<super::report::InputFile>,
) -> Result<Vec<T>, String> {
    let (input, bytes) = super::report::InputFile::read(path)?;
    inputs.push(input);
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("{} is not UTF-8: {error}", path.display()))?;
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(number, line)| {
            serde_json::from_str(line).map_err(|error| {
                format!(
                    "{} line {}: {error}",
                    path.display(),
                    number.saturating_add(1)
                )
            })
        })
        .collect()
}

fn read_qrels(
    path: &std::path::Path,
    query_ids: &std::collections::HashSet<&str>,
    corpus_ids: &std::collections::HashSet<&str>,
    inputs: &mut Vec<super::report::InputFile>,
) -> Result<std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>, String> {
    let (input, text) = read_text(path)?;
    inputs.push(input);
    let mut lines = text.lines().enumerate();
    let Some((_, header)) = lines.next() else {
        return Err(format!("{} has no qrels header", path.display()));
    };
    validate_qrels_header(header, path)?;
    read_qrel_rows(
        lines,
        path,
        QrelIds {
            queries: query_ids,
            corpus: corpus_ids,
        },
    )
}

fn read_text(path: &std::path::Path) -> Result<(super::report::InputFile, String), String> {
    let (input, bytes) = super::report::InputFile::read(path)?;
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("{} is not UTF-8: {error}", path.display()))?;
    Ok((input, text))
}

#[derive(Clone, Copy)]
struct QrelIds<'a> {
    queries: &'a std::collections::HashSet<&'a str>,
    corpus: &'a std::collections::HashSet<&'a str>,
}

fn validate_qrels_header(header: &str, path: &std::path::Path) -> Result<(), String> {
    if header.trim_end_matches('\r') != "query-id\tcorpus-id\tscore" {
        return Err(format!(
            "{} has an invalid qrels header; expected query-id, corpus-id, score",
            path.display()
        ));
    }
    Ok(())
}

fn read_qrel_rows<'a>(
    lines: impl Iterator<Item = (usize, &'a str)>,
    path: &std::path::Path,
    ids: QrelIds<'_>,
) -> Result<std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>, String> {
    let mut qrels: std::collections::HashMap<String, std::collections::BTreeMap<String, i64>> =
        std::collections::HashMap::new();
    for (number, line) in lines {
        read_qrel_row(&mut qrels, number, line, path, ids)?;
    }
    Ok(qrels)
}

fn read_qrel_row(
    qrels: &mut std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
    number: usize,
    line: &str,
    path: &std::path::Path,
    ids: QrelIds<'_>,
) -> Result<(), String> {
    let line = line.strip_suffix('\r').unwrap_or(line);
    if line.trim().is_empty() {
        return Ok(());
    }
    let line_number = number.saturating_add(1);
    let (query_id, corpus_id, score) =
        parse_qrel(path, line_number, line, ids.queries, ids.corpus)?;
    insert_qrel(qrels, path, line_number, (query_id, corpus_id, score))
}

fn insert_qrel(
    qrels: &mut std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
    path: &std::path::Path,
    line_number: usize,
    qrel: (String, String, i64),
) -> Result<(), String> {
    let (query_id, corpus_id, score) = qrel;
    if let Some(previous) = existing_qrel(qrels, (&query_id, &corpus_id)) {
        let qrel = QrelRef {
            path,
            line_number,
            query_id: &query_id,
            corpus_id: &corpus_id,
            previous,
        };
        return Err(qrel.message(score));
    }
    qrels.entry(query_id).or_default().insert(corpus_id, score);
    Ok(())
}

fn existing_qrel(
    qrels: &std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
    ids: (&str, &str),
) -> Option<i64> {
    let (query_id, corpus_id) = ids;
    qrels
        .get(query_id)
        .and_then(|judgments| judgments.get(corpus_id))
        .copied()
}

struct QrelRef<'a> {
    path: &'a std::path::Path,
    line_number: usize,
    query_id: &'a str,
    corpus_id: &'a str,
    previous: i64,
}

impl QrelRef<'_> {
    fn message(&self, score: i64) -> String {
        if self.previous == score {
            self.duplicate()
        } else {
            self.conflict()
        }
    }

    fn duplicate(&self) -> String {
        format!(
            "{} line {} duplicates qrel for query {:?} and corpus {:?}",
            self.path.display(),
            self.line_number,
            self.query_id,
            self.corpus_id
        )
    }

    fn conflict(&self) -> String {
        format!(
            "{} line {} conflicts with an earlier qrel for query {:?} and corpus {:?}",
            self.path.display(),
            self.line_number,
            self.query_id,
            self.corpus_id
        )
    }
}

fn parse_qrel(
    path: &std::path::Path,
    number: usize,
    line: &str,
    query_ids: &std::collections::HashSet<&str>,
    corpus_ids: &std::collections::HashSet<&str>,
) -> Result<(String, String, i64), String> {
    let mut fields = line.split('\t');
    let (Some(query_id), Some(corpus_id), Some(score)) =
        (fields.next(), fields.next(), fields.next())
    else {
        return Err(format!(
            "{} line {number} does not hold three tab-separated fields",
            path.display()
        ));
    };
    if fields.next().is_some() {
        return Err(format!(
            "{} line {number} does not hold three tab-separated fields",
            path.display()
        ));
    }
    if query_id.trim().is_empty() || corpus_id.trim().is_empty() {
        return Err(format!(
            "{} line {number} has an empty query or corpus id",
            path.display()
        ));
    }
    if !query_ids.contains(query_id) {
        return Err(format!(
            "{} line {number} references missing query id {:?}",
            path.display(),
            query_id
        ));
    }
    if !corpus_ids.contains(corpus_id) {
        return Err(format!(
            "{} line {number} references missing corpus id {:?}",
            path.display(),
            corpus_id
        ));
    }
    let score = score.parse::<i64>().map_err(|error| {
        format!(
            "{} line {number} has an invalid relevance score: {error}",
            path.display()
        )
    })?;
    if score < 0 {
        return Err(format!(
            "{} line {number} has negative relevance score {score}",
            path.display()
        ));
    }
    Ok((query_id.to_owned(), corpus_id.to_owned(), score))
}

fn bm25_rankings(
    texts: &[&str],
    queries: &[&Query],
    retrievers: &[super::Retriever],
) -> Vec<Rankings> {
    let mut rankings = Vec::with_capacity(retrievers.len());
    for retriever in retrievers {
        let Some(tokenizer) = retriever.tokenizer() else {
            continue;
        };
        let documents: Vec<Vec<String>> = texts.iter().map(|text| tokenizer.tokens(text)).collect();
        let statistics = super::bm25::Statistics::new(&documents);
        let scorer = super::bm25::Scorer::new(&statistics, &documents);
        let ranked = queries
            .iter()
            .map(|query| {
                let (order, micros) =
                    super::measure(|| scorer.ranking(&tokenizer.tokens(&query.text)));
                super::recall::Ranked {
                    order,
                    status: "complete",
                    reason: None,
                    micros,
                }
            })
            .collect();
        rankings.push(Rankings {
            retriever: *retriever,
            ranked,
        });
    }
    rankings
}

fn recall_rankings(
    texts: &[&str],
    queries: &[&Query],
    retrievers: &[super::Retriever],
    ingest: &mut Vec<u64>,
) -> Vec<Rankings> {
    let selected: Vec<(super::Retriever, super::recall::Configuration)> = retrievers
        .iter()
        .filter_map(|retriever| {
            retriever
                .recall()
                .map(|configuration| (*retriever, configuration))
        })
        .collect();
    if selected.is_empty() || queries.is_empty() {
        return Vec::new();
    }
    let (scene, commit_micros) = super::measure(|| super::recall::Scene::ingest(texts));
    let mut scene = match scene {
        Ok(scene) => scene,
        Err(reason) => {
            return selected
                .iter()
                .map(|(retriever, _)| failed_rankings(*retriever, queries.len(), &reason))
                .collect();
        }
    };
    let configurations: Vec<super::recall::Configuration> = selected
        .iter()
        .map(|(_, configuration)| *configuration)
        .collect();
    let query_texts: Vec<&str> = queries.iter().map(|query| query.text.as_str()).collect();
    let answers = scene.rank(&query_texts, &configurations);
    ingest.push(commit_micros.saturating_add(answers.index_micros));
    let mut rankings: Vec<Rankings> = selected
        .iter()
        .map(|(retriever, _)| Rankings {
            retriever: *retriever,
            ranked: Vec::with_capacity(queries.len()),
        })
        .collect();
    for row in answers.ranked {
        for (column, answer) in rankings.iter_mut().zip(row) {
            column.ranked.push(answer);
        }
    }
    rankings
}

fn failed_rankings(retriever: super::Retriever, queries: usize, reason: &str) -> Rankings {
    Rankings {
        retriever,
        ranked: vec![
            super::recall::Ranked {
                order: Vec::new(),
                status: "failed",
                reason: Some(reason.to_owned()),
                micros: 0,
            };
            queries
        ],
    }
}

fn query_row(
    query: &Query,
    split: &str,
    index: usize,
    scorer: &QueryScorer<'_>,
) -> Result<super::report::QueryRow, String> {
    let labels = query_labels(query, scorer)?;
    let judgements = super::metrics::Judgements::new(labels);
    let results = scorer
        .rankings
        .iter()
        .map(|rankings| query_result(query, index, scorer, &judgements, rankings))
        .collect::<Result<_, String>>()?;
    Ok(super::report::QueryRow {
        id: query.id.clone(),
        subset: split.to_owned(),
        scene: None,
        excluded: None,
        results,
    })
}

fn query_labels<'a>(
    query: &Query,
    scorer: &'a QueryScorer<'_>,
) -> Result<&'a std::collections::BTreeMap<String, i64>, String> {
    scorer
        .qrels
        .get(&query.id)
        .ok_or_else(|| format!("query {:?} has no qrels", query.id))
}

fn query_result(
    query: &Query,
    index: usize,
    scorer: &QueryScorer<'_>,
    judgements: &super::metrics::Judgements<'_>,
    rankings: &Rankings,
) -> Result<(String, super::report::QueryResult), String> {
    let ranked = rankings.ranked.get(index).ok_or_else(|| {
        format!(
            "no ranking for query {:?} in {}",
            query.id,
            rankings.retriever.id()
        )
    })?;
    let metrics =
        super::metrics::score_ranking(&ranked.order, scorer.ids, Some(judgements), &K_VALUES);
    let result = result_for(ranked, scorer.ids, scorer.ranked_depth, metrics);
    Ok((rankings.retriever.id().to_owned(), result))
}

fn result_for(
    ranked: &super::recall::Ranked,
    ids: &[&str],
    depth: usize,
    metrics: std::collections::BTreeMap<String, f64>,
) -> super::report::QueryResult {
    super::result(
        super::Ranking {
            order: &ranked.order,
            status: ranked.status,
            reason: ranked.reason.clone(),
            micros: ranked.micros,
        },
        ids,
        depth,
        metrics,
    )
}

fn report(
    rows: Vec<super::report::QueryRow>,
    dataset: Dataset,
    (data_dir, split): (&std::path::Path, &str),
    ingest: Vec<u64>,
    options: &super::Options,
) -> Result<super::Report, String> {
    let dataset_queries = dataset.qrels.len();
    debug_assert!(rows.len() <= dataset_queries);
    let retrievers = super::summarize(&rows, &options.retrievers);
    debug_assert_eq!(retrievers.len(), options.retrievers.len());
    let adapter = adapter(options)?;
    let incomplete_reasons = super::incomplete_reasons(&rows, dataset_queries, &options.retrievers);
    let task = task_name(data_dir);
    Ok(super::Report {
        format: super::REPORT_FORMAT.to_owned(),
        version: super::REPORT_VERSION,
        benchmark: "beir".to_owned(),
        adapter,
        binary_version: super::binary_version(),
        source_revision: super::source_revision(),
        generated_at: options.generated_at.clone(),
        inputs: dataset.inputs,
        granularity: Some(split.to_owned()),
        task: Some(task),
        condition: None,
        corpus_scope: None,
        preprocessing_sha256: None,
        exclusions_sha256: None,
        candidate_input_sha256: None,
        k_values: K_VALUES.to_vec(),
        ranked_depth: options.ranked_depth,
        limit: options.limit,
        dataset_queries,
        complete: incomplete_reasons.is_empty(),
        incomplete_reasons,
        exclusions: super::exclusions(&rows),
        ingest: (!ingest.is_empty()).then(|| super::timing(&ingest)),
        headline: ["ndcg@10", "recall@10", "rcap@10"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        averaging: super::Averaging::Queries,
        retrievers,
        queries: rows,
    })
}

fn adapter(
    options: &super::Options,
) -> Result<crate::comparisons::ExternalBenchmarkAdapter, String> {
    super::declaration(
        crate::comparisons::ExternalBenchmark::Beir,
        &options.dataset_revision,
        HARNESS_REVISION,
        PREPROCESSING,
        &CONSTRAINTS,
    )
}

fn task_name(data_dir: &std::path::Path) -> String {
    data_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "local dataset".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_routes_into_title_field_and_beats_body_only_match() {
        let dir = tempfile::tempdir().expect("tempdir");
        let task = dir.path().join("SciFactMini");
        std::fs::create_dir_all(task.join("qrels")).expect("qrels dir");
        let corpus = [
            serde_json::json!({
                "_id": "d-body",
                "title": "General Metabolism Notes",
                "text": "General clinical review covering baseline nutrition, insulin sensitivity, and aspirin dosage trials across several cohorts."
            }),
            serde_json::json!({
                "_id": "d-title",
                "title": "Aspirin Dosage Trials",
                "text": "General clinical review covering baseline nutrition, insulin sensitivity, and daily metabolic markers across several cohorts."
            }),
        ];
        let corpus_lines: String = corpus.iter().map(|v| format!("{v}\n")).collect();
        std::fs::write(task.join("corpus.jsonl"), corpus_lines).expect("corpus");
        let query_line = format!(
            "{}\n",
            serde_json::json!({ "_id": "q1", "text": "trials aspirin" })
        );
        std::fs::write(task.join("queries.jsonl"), query_line).expect("queries");
        std::fs::write(
            task.join("qrels/test.tsv"),
            "query-id\tcorpus-id\tscore\nq1\td-title\t1\n",
        )
        .expect("qrels");

        let options = crate::benchmark::Options {
            dataset_revision: "scifact-mini@1".to_owned(),
            retrievers: vec![
                crate::benchmark::Retriever::Bm25MnemeTerms,
                crate::benchmark::Retriever::MnemeLexical,
            ],
            limit: None,
            ranked_depth: 0,
            generated_at: "2026-11-26T00:00:00Z".to_owned(),
        };
        let report = run(&task, "test", &options, &mut |_, _| {}).expect("beir run");
        let lexical = &report.queries[0].results["mneme-lexical"];
        assert_eq!(lexical.ranked.first().map(String::as_str), Some("d-title"));
        assert!((lexical.metrics["ndcg@1"] - 1.0).abs() < 1e-12);
    }
}
