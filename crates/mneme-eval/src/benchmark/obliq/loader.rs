use super::*;

type QrelLabels = std::collections::BTreeMap<String, i64>;
type QrelMap = std::collections::HashMap<String, QrelLabels>;
type ExclusionMap = std::collections::HashMap<String, Vec<String>>;
type QrelInput = (QrelMap, super::super::report::InputFile);
type ExclusionInput = (Exclusions, Option<super::super::report::InputFile>);

/// Documents masked from rankings before scoring: per query (math and
/// writing: snippets from the query's own source) or for the whole task
/// (wildchat: scripted duplicate conversations). Each list is sorted.
#[derive(Debug)]
pub(super) enum Exclusions {
    PerQuery(ExclusionMap),
    TaskWide(Vec<String>),
}

impl Exclusions {
    /// The sorted documents masked from this query's ranking, if any.
    pub(super) fn for_query(&self, query: &str) -> Option<&[String]> {
        match self {
            Exclusions::PerQuery(map) => map.get(query).map(Vec::as_slice),
            Exclusions::TaskWide(documents) => Some(documents.as_slice()),
        }
    }
}

/// Wildchat's task-wide exclusion file (dataset v1.1): every listed
/// conversation is removed from qrels and rankings for all queries.
#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskWideFile {
    task: String,
    rule: String,
    min_copies: u64,
    n_docs: usize,
    doc_ids: Vec<String>,
}

struct QrelValidation<'a> {
    path: &'a std::path::Path,
    query_ids: &'a std::collections::HashSet<&'a str>,
    corpus_ids: &'a std::collections::HashSet<&'a str>,
    corpus_scope: CorpusScope,
}

impl QrelValidation<'_> {
    fn validate(&self, query: &str, document: &str, number: usize) -> Result<(), String> {
        if !self.query_ids.contains(query) {
            return Err(format!(
                "{} line {number} references missing query id {query:?}",
                self.path.display()
            ));
        }
        if self.corpus_scope == CorpusScope::Full && !self.corpus_ids.contains(document) {
            return Err(format!(
                "{} line {number} references missing corpus id {document:?}",
                self.path.display()
            ));
        }
        Ok(())
    }
}

#[derive(Debug, serde::Deserialize)]
struct Document {
    #[serde(rename = "_id")]
    id: String,
    text: String,
}

#[derive(Debug, serde::Deserialize)]
pub(super) struct Query {
    #[serde(rename = "_id")]
    pub id: String,
    pub text: String,
}

#[derive(Debug)]
pub(super) struct Corpus {
    pub ids: Vec<String>,
    pub texts: Vec<String>,
}

#[derive(Debug)]
pub(super) struct TaskData {
    pub task: Task,
    pub inputs: Vec<super::super::report::InputFile>,
    pub corpus: Corpus,
    pub queries: Vec<Query>,
    pub qrels: QrelMap,
    pub exclusions: Exclusions,
}

impl TaskData {
    pub(super) fn candidate_input_sha256(
        &self,
        revision: &str,
        scope: CorpusScope,
        preprocessing: &str,
    ) -> Result<String, String> {
        let corpus_sha256 = self
            .inputs
            .first()
            .ok_or_else(|| "OBLIQ task is missing its corpus input digest".to_owned())?;
        let queries_sha256 = self
            .inputs
            .get(1)
            .ok_or_else(|| "OBLIQ task is missing its query input digest".to_owned())?;
        let identity = format!(
            "obliq-candidates/v1\0{revision}\0{}\0{}\0{}\0{}",
            self.task.id(),
            scope.id(),
            corpus_sha256.sha256,
            queries_sha256.sha256,
        );
        let bound = format!("{identity}\0{preprocessing}");
        Ok(format!(
            "sha256:{}",
            mneme_core::ContentDigest::of_source_bytes(bound.as_bytes()).to_hex()
        ))
    }

    pub(super) fn exclusions_sha256(&self) -> Result<std::borrow::Cow<'_, str>, String> {
        let Some(file) = self.task.exclusion_file() else {
            return Ok(std::borrow::Cow::Owned(
                mneme_core::ContentDigest::of_source_bytes(b"{}").to_hex(),
            ));
        };
        self.inputs
            .iter()
            .find(|input| std::path::Path::new(&input.path).ends_with(file))
            .map(|input| std::borrow::Cow::Borrowed(input.sha256.as_str()))
            .ok_or_else(|| format!("OBLIQ report is missing exclusion input {file:?}"))
    }
}

pub(super) fn load(
    data_dir: &std::path::Path,
    task: Task,
    judgements: Judgements,
    corpus_scope: CorpusScope,
    revision: &str,
) -> Result<TaskData, String> {
    let task_dir = data_dir.join(task.path());
    let qrels_dir = task_dir.join("queries+qrels");
    if judgements == Judgements::Pooled && matches!(task, Task::Writing | Task::Congress) {
        return Err(format!(
            "OBLIQ {} publishes gold qrels only; pooled judgments are unavailable",
            task.id()
        ));
    }
    let (corpus, corpus_input) = load_corpus(&task_dir.join("corpus/corpus.jsonl"))?;
    let (queries, query_input) = load_queries(&qrels_dir.join("queries.jsonl"))?;
    validate_upstream_counts(task, corpus_scope, revision, &corpus, &queries)?;
    let corpus_ids: std::collections::HashSet<&str> =
        corpus.ids.iter().map(String::as_str).collect();
    let query_ids: std::collections::HashSet<&str> =
        queries.iter().map(|query| query.id.as_str()).collect();
    let qrels_path = qrels_dir.join(judgements.file());
    let (qrels, qrels_input) = read_qrels(&qrels_path, &query_ids, &corpus_ids, corpus_scope)?;
    validate_qrels(&qrels, &queries, &qrels_path)?;
    let (exclusions, exclusion_input) =
        load_exclusions(&qrels_dir, task, &query_ids, &corpus_ids, corpus_scope)?;
    refuse_judged_exclusions(&exclusions, &qrels, &qrels_path)?;
    let mut inputs = vec![corpus_input, query_input, qrels_input];
    if let Some(input) = exclusion_input {
        inputs.push(input);
    }
    Ok(TaskData {
        task,
        inputs,
        corpus,
        queries,
        qrels,
        exclusions,
    })
}

fn validate_upstream_counts(
    task: Task,
    scope: CorpusScope,
    revision: &str,
    corpus: &Corpus,
    queries: &[Query],
) -> Result<(), String> {
    if revision == CURRENT_REVISION {
        if scope == CorpusScope::Full && corpus.ids.len() != task.corpus_documents() {
            return Err(format!(
                "full {} corpus has {} documents; revision {} declares {}",
                task.id(),
                corpus.ids.len(),
                revision,
                task.corpus_documents()
            ));
        }
        if queries.len() != task.query_count() {
            return Err(format!(
                "{} task has {} queries; revision {} declares {}",
                task.id(),
                queries.len(),
                revision,
                task.query_count()
            ));
        }
    }
    Ok(())
}

fn load_corpus(
    path: &std::path::Path,
) -> Result<(Corpus, super::super::report::InputFile), String> {
    let (input, documents): (super::super::report::InputFile, Vec<Document>) = read_lines(path)?;
    validate_corpus(path, &documents)?;
    let (ids, texts) = documents
        .into_iter()
        .map(|document| (document.id, document.text))
        .unzip();
    Ok((Corpus { ids, texts }, input))
}

fn validate_corpus(path: &std::path::Path, documents: &[Document]) -> Result<(), String> {
    if documents.is_empty() {
        return Err(format!("{} has no corpus documents", path.display()));
    }
    let mut seen = std::collections::HashSet::with_capacity(documents.len());
    for (index, document) in documents.iter().enumerate() {
        validate_document(path, index, document, &mut seen)?;
    }
    Ok(())
}

fn validate_document<'a>(
    path: &std::path::Path,
    index: usize,
    document: &'a Document,
    seen: &mut std::collections::HashSet<&'a str>,
) -> Result<(), String> {
    if document.id.trim().is_empty() {
        return Err(format!(
            "{} line {} has an empty document id",
            path.display(),
            index.saturating_add(1)
        ));
    }
    if !seen.insert(document.id.as_str()) {
        return Err(format!(
            "{} repeats corpus document id {:?}",
            path.display(),
            document.id
        ));
    }
    Ok(())
}

fn load_queries(
    path: &std::path::Path,
) -> Result<(Vec<Query>, super::super::report::InputFile), String> {
    let (input, queries): (super::super::report::InputFile, Vec<Query>) = read_lines(path)?;
    validate_queries(path, &queries)?;
    Ok((queries, input))
}

fn validate_queries(path: &std::path::Path, queries: &[Query]) -> Result<(), String> {
    if queries.is_empty() {
        return Err(format!("{} has no queries", path.display()));
    }
    let mut seen = std::collections::HashSet::with_capacity(queries.len());
    for query in &queries {
        validate_query(path, query, &mut seen)?;
    }
    Ok(())
}

fn validate_query<'a>(
    path: &std::path::Path,
    query: &'a Query,
    seen: &mut std::collections::HashSet<&'a str>,
) -> Result<(), String> {
    if query.id.trim().is_empty() || query.text.trim().is_empty() {
        return Err(format!("{} has an empty query id or text", path.display()));
    }
    if !seen.insert(query.id.as_str()) {
        return Err(format!(
            "{} repeats query id {:?}",
            path.display(),
            query.id
        ));
    }
    Ok(())
}

fn read_lines<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> Result<(super::super::report::InputFile, Vec<T>), String> {
    let (input, bytes) = super::super::report::InputFile::read(path)?;
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("{} is not UTF-8: {error}", path.display()))?;
    let rows = parse_lines(&text, path)?;
    Ok((input, rows))
}

fn parse_lines<T: serde::de::DeserializeOwned>(
    text: &str,
    path: &std::path::Path,
) -> Result<Vec<T>, String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(index, line)| {
            serde_json::from_str(line).map_err(|error| {
                format!(
                    "{} line {}: {error}",
                    path.display(),
                    index.saturating_add(1)
                )
            })
        })
        .collect()
}

fn read_qrels(
    path: &std::path::Path,
    query_ids: &std::collections::HashSet<&str>,
    corpus_ids: &std::collections::HashSet<&str>,
    corpus_scope: CorpusScope,
) -> Result<QrelInput, String> {
    let (input, bytes) = super::super::report::InputFile::read(path)?;
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("{} is not UTF-8: {error}", path.display()))?;
    let qrels = parse_qrels(&text, path, query_ids, corpus_ids, corpus_scope)?;
    Ok((qrels, input))
}

fn parse_qrels(
    text: &str,
    path: &std::path::Path,
    query_ids: &std::collections::HashSet<&str>,
    corpus_ids: &std::collections::HashSet<&str>,
    corpus_scope: CorpusScope,
) -> Result<QrelMap, String> {
    let validation = QrelValidation {
        path,
        query_ids,
        corpus_ids,
        corpus_scope,
    };
    let mut lines = text.lines().enumerate();
    let Some((_, header)) = lines.next() else {
        return Err(format!("{} has no qrels header", path.display()));
    };
    // The published tasks spell the header two ways: math and twitter use
    // hyphens, writing uses underscores.
    if !matches!(
        header.trim_end_matches('\r'),
        "query-id\tcorpus-id\tscore" | "query_id\tcorpus_id\tscore"
    ) {
        return Err(format!("{} has an invalid qrels header", path.display()));
    }
    let mut qrels = std::collections::HashMap::new();
    for (index, line) in lines {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            continue;
        }
        let line_number = index.saturating_add(1);
        let (query, document, score) = parse_qrel(line, path, line_number)?;
        validation.validate(&query, &document, line_number)?;
        let labels = qrels
            .entry(query.clone())
            .or_insert_with(std::collections::BTreeMap::new);
        if labels.insert(document.clone(), score).is_some() {
            return Err(format!(
                "{} line {} duplicates qrel for query {:?} and corpus {:?}",
                path.display(),
                line_number,
                query,
                document
            ));
        }
    }
    Ok(qrels)
}

fn parse_qrel(
    line: &str,
    path: &std::path::Path,
    number: usize,
) -> Result<(String, String, i64), String> {
    let mut fields = line.split('\t');
    let (Some(query), Some(document), Some(raw_score)) =
        (fields.next(), fields.next(), fields.next())
    else {
        return Err(format!(
            "{} line {number} must contain three nonempty TSV fields",
            path.display()
        ));
    };
    if fields.next().is_some()
        || query.trim().is_empty()
        || document.trim().is_empty()
        || raw_score.trim().is_empty()
    {
        return Err(format!(
            "{} line {number} must contain three nonempty TSV fields",
            path.display()
        ));
    }
    let score = raw_score.parse::<i64>().map_err(|error| {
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
    Ok((query.to_owned(), document.to_owned(), score))
}

fn validate_qrels(
    qrels: &QrelMap,
    queries: &[Query],
    path: &std::path::Path,
) -> Result<(), String> {
    if qrels.len() != queries.len() {
        return Err(format!(
            "{} judges {} of {} task queries",
            path.display(),
            qrels.len(),
            queries.len()
        ));
    }
    for query in queries {
        let labels = qrels
            .get(&query.id)
            .ok_or_else(|| format!("{} has no qrels for query {:?}", path.display(), query.id))?;
        if !labels.values().any(|score| *score > 0) {
            return Err(format!(
                "{} has no positive relevance for query {:?}",
                path.display(),
                query.id
            ));
        }
    }
    Ok(())
}

fn load_exclusions(
    directory: &std::path::Path,
    task: Task,
    query_ids: &std::collections::HashSet<&str>,
    corpus_ids: &std::collections::HashSet<&str>,
    corpus_scope: CorpusScope,
) -> Result<ExclusionInput, String> {
    let Some(file) = task.exclusion_file() else {
        return Ok((Exclusions::PerQuery(std::collections::HashMap::new()), None));
    };
    let path = directory.join(file);
    let (input, bytes) = super::super::report::InputFile::read(&path)?;
    if task == Task::Wildchat {
        let documents = parse_task_wide(&bytes, &path, task, corpus_ids, corpus_scope)?;
        return Ok((Exclusions::TaskWide(documents), Some(input)));
    }
    let UniqueExclusionMap(raw) = serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "{} is not an exclusion map of query ids to document ids: {error}",
            path.display()
        )
    })?;
    let exclusions = parse_exclusions(raw, &path, query_ids, corpus_ids, corpus_scope)?;
    Ok((Exclusions::PerQuery(exclusions), Some(input)))
}

/// The sorted task-wide exclusions, refusing a file for another task, a
/// declared count that does not match its list, and empty, repeated or (for
/// a full corpus) unknown document ids.
fn parse_task_wide(
    bytes: &[u8],
    path: &std::path::Path,
    task: Task,
    corpus_ids: &std::collections::HashSet<&str>,
    corpus_scope: CorpusScope,
) -> Result<Vec<String>, String> {
    let file: TaskWideFile = serde_json::from_slice(bytes).map_err(|error| {
        format!(
            "{} is not a task-wide exclusion file: {error}",
            path.display()
        )
    })?;
    if file.task != task.id() || file.rule.trim().is_empty() || file.min_copies == 0 {
        return Err(format!(
            "{} declares task {:?}, not {}, or lacks its rule",
            path.display(),
            file.task,
            task.id()
        ));
    }
    if file.n_docs != file.doc_ids.len() {
        return Err(format!(
            "{} declares {} documents but lists {}",
            path.display(),
            file.n_docs,
            file.doc_ids.len()
        ));
    }
    let mut documents = file.doc_ids;
    if let Some(document) = documents.iter().find(|document| {
        document.trim().is_empty()
            || (corpus_scope == CorpusScope::Full && !corpus_ids.contains(document.as_str()))
    }) {
        return Err(format!(
            "{} excludes an empty or unknown document id {document:?}",
            path.display()
        ));
    }
    documents.sort_unstable();
    if documents.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(format!(
            "{} repeats an excluded document id",
            path.display()
        ));
    }
    Ok(documents)
}

/// Refuse judgements that name a task-wide exclusion: the dataset removes
/// those documents from its qrels, so a label for one means the qrels and
/// the exclusion file come from different revisions.
fn refuse_judged_exclusions(
    exclusions: &Exclusions,
    qrels: &QrelMap,
    path: &std::path::Path,
) -> Result<(), String> {
    let Exclusions::TaskWide(documents) = exclusions else {
        return Ok(());
    };
    for (query, labels) in qrels {
        if let Some(document) = labels
            .keys()
            .find(|document| documents.binary_search(document).is_ok())
        {
            return Err(format!(
                "{} judges {document:?} for {query:?}, which the task-wide exclusions remove",
                path.display()
            ));
        }
    }
    Ok(())
}

fn parse_exclusions(
    raw: std::collections::BTreeMap<String, Vec<String>>,
    path: &std::path::Path,
    query_ids: &std::collections::HashSet<&str>,
    corpus_ids: &std::collections::HashSet<&str>,
    corpus_scope: CorpusScope,
) -> Result<ExclusionMap, String> {
    let mut exclusions = std::collections::HashMap::with_capacity(raw.len());
    for (query, documents) in raw {
        if !query_ids.contains(query.as_str()) {
            return Err(format!(
                "{} references missing query id {query:?}",
                path.display()
            ));
        }
        let mut seen = Vec::with_capacity(documents.len());
        for document in documents {
            if document.trim().is_empty() {
                return Err(format!(
                    "{} has an empty excluded document id",
                    path.display()
                ));
            }
            if corpus_scope == CorpusScope::Full && !corpus_ids.contains(document.as_str()) {
                return Err(format!(
                    "{} references missing corpus id {document:?}",
                    path.display()
                ));
            }
            seen.push(document);
        }
        seen.sort_unstable();
        if seen.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(format!(
                "{} repeats an excluded document id for {query:?}",
                path.display()
            ));
        }
        exclusions.insert(query, seen);
    }
    Ok(exclusions)
}

/// A per-query exclusion map that refuses a repeated query key: a repeated key
/// would keep only its last list and silently un-mask the documents of the
/// first.
struct UniqueExclusionMap(std::collections::BTreeMap<String, Vec<String>>);

/// Queries one exclusion file may name: far beyond any OBLIQ task.
const MAX_EXCLUDED_QUERIES: usize = 1 << 20;

impl<'de> serde::Deserialize<'de> for UniqueExclusionMap {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(UniqueExclusionMapVisitor)
    }
}

struct UniqueExclusionMapVisitor;

impl<'de> serde::de::Visitor<'de> for UniqueExclusionMapVisitor {
    type Value = UniqueExclusionMap;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("a map of query ids to document id lists")
    }

    fn visit_map<A: serde::de::MapAccess<'de>>(
        self,
        mut entries: A,
    ) -> Result<UniqueExclusionMap, A::Error> {
        let mut map = std::collections::BTreeMap::new();
        while let Some(query) = entries.next_key::<String>()? {
            let documents = entries.next_value::<Vec<String>>()?;
            if map.len() >= MAX_EXCLUDED_QUERIES {
                return Err(serde::de::Error::custom(format!(
                    "the exclusion file names more than {MAX_EXCLUDED_QUERIES} queries"
                )));
            }
            if map.contains_key(&query) {
                return Err(serde::de::Error::custom(format!(
                    "query {query:?} is listed twice"
                )));
            }
            map.insert(query, documents);
        }
        Ok(UniqueExclusionMap(map))
    }
}
