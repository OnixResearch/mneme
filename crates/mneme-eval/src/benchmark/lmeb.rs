//! LMEB retrieval: every query ranked over the candidate documents of its
//! scene, as `src/abstasks/SubsetRetrieval.py` builds it and MTEB scores it.
//!
//! A task directory either holds one `corpus.jsonl` and `candidates.jsonl`
//! shared by its subset directories, or one of each inside every subset
//! directory. Each subset directory holds `queries.jsonl` and `qrels.tsv`.

use serde::Deserialize;

/// The reference harness this protocol follows.
pub const HARNESS_REVISION: &str =
    "github.com/KaLM-Embedding/LMEB@a02ae842598183ed162fc90c58ffaae5eec89f12";
/// The reference cut-offs.
pub const K_VALUES: [usize; 5] = [1, 5, 10, 25, 50];

const CONSTRAINTS: [&str; 3] = [
    "every dataset keeps its upstream licence (LoCoMo: CC BY-NC 4.0); read from a local copy that the repository never commits or downloads",
    "retrieval only: no reader, judge or online call takes part",
    "results are not question-answering accuracy",
];

const PREPROCESSING: &str = "document text is title + \" \" + text (LocalRetrieval.py); a query \
     is ranked over the candidate documents of its scene, the scene whose identifier equals the \
     query identifier or else '_'.join(id.split('_')[:2]) (SubsetRetrieval.py); BM25 corpus \
     statistics cover the whole corpus file; queries without a relevant label are left out of \
     the averages, as pytrec_eval leaves them out";

#[derive(Debug, Deserialize)]
struct Document {
    id: String,
    title: Option<String>,
    text: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Query {
    id: String,
    text: String,
}

#[derive(Debug, Deserialize)]
struct Candidates {
    scene_id: String,
    candidate_doc_ids: Vec<String>,
}

/// Documents and scenes shared by one or more subsets.
struct Collection {
    ids: Vec<String>,
    texts: Vec<String>,
    scenes: std::collections::HashMap<String, Vec<usize>>,
    subsets: Vec<Subset>,
}

struct Subset {
    name: String,
    queries: Vec<Query>,
    labels: std::collections::HashMap<String, std::collections::BTreeMap<String, i64>>,
}

impl Collection {
    fn query(&self, member: Member) -> Option<(&Subset, &Query)> {
        let subset = self.subsets.get(member.subset)?;
        Some((subset, subset.queries.get(member.query)?))
    }
}

/// One selected query: its collection position, subset, query and report
/// order.
#[derive(Clone, Copy)]
struct Member {
    subset: usize,
    query: usize,
    order: usize,
}

/// Rank every query of an LMEB task directory and score the rankings.
///
/// `progress` is called with the number of queries done and the total.
pub fn run(
    task: &std::path::Path,
    options: &super::Options,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<super::Report, String> {
    let mut inputs = Vec::new();
    let collections = load(task, &mut inputs)?;
    let dataset_queries: usize = collections
        .iter()
        .flat_map(|collection| &collection.subsets)
        .map(|subset| subset.queries.len())
        .sum();
    let total = options
        .limit
        .unwrap_or(dataset_queries)
        .min(dataset_queries);
    let mut remaining = total;
    let mut order = 0_usize;
    let mut rows: Vec<(usize, super::QueryRow)> = Vec::with_capacity(total);
    let mut ingest = Vec::new();
    for collection in &collections {
        let members = select(collection, &mut remaining, &mut order);
        if members.is_empty() {
            continue;
        }
        let mut context = Context {
            collection,
            options,
            ingest: &mut ingest,
        };
        rank_collection(&mut context, &members, &mut rows, &mut |done| {
            progress(done, total);
        });
    }
    rows.sort_by_key(|(position, _)| *position);
    let rows: Vec<super::QueryRow> = rows.into_iter().map(|(_, row)| row).collect();
    let name = task
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    report(
        rows,
        Totals {
            inputs,
            dataset_queries,
            ingest,
        },
        &name,
        options,
    )
}

/// Queries of one collection, in subset and file order, within the limit.
fn select(collection: &Collection, remaining: &mut usize, order: &mut usize) -> Vec<Member> {
    let available: usize = collection
        .subsets
        .iter()
        .map(|entry| entry.queries.len())
        .sum();
    let mut members = Vec::with_capacity(available.min(*remaining));
    for (subset, entry) in collection.subsets.iter().enumerate() {
        for query in 0..entry.queries.len() {
            if *remaining == 0 {
                return members;
            }
            members.push(Member {
                subset,
                query,
                order: *order,
            });
            *remaining = remaining.saturating_sub(1);
            *order = order.saturating_add(1);
        }
    }
    members
}

/// What a run read and spent, for its report.
struct Totals {
    inputs: Vec<super::InputFile>,
    dataset_queries: usize,
    ingest: Vec<u64>,
}

fn report(
    rows: Vec<super::QueryRow>,
    totals: Totals,
    task: &str,
    options: &super::Options,
) -> Result<super::Report, String> {
    let adapter = super::declaration(
        crate::comparisons::ExternalBenchmark::Lmeb,
        &options.dataset_revision,
        HARNESS_REVISION,
        PREPROCESSING,
        &CONSTRAINTS,
    )?;
    let incomplete_reasons =
        super::incomplete_reasons(&rows, totals.dataset_queries, &options.retrievers);
    Ok(super::Report {
        format: super::REPORT_FORMAT.to_owned(),
        version: super::REPORT_VERSION,
        benchmark: "lmeb".to_owned(),
        adapter,
        binary_version: super::binary_version(),
        source_revision: super::source_revision(),
        generated_at: options.generated_at.clone(),
        inputs: totals.inputs,
        granularity: None,
        task: Some(task.to_owned()),
        k_values: K_VALUES.to_vec(),
        ranked_depth: options.ranked_depth,
        limit: options.limit,
        dataset_queries: totals.dataset_queries,
        complete: incomplete_reasons.is_empty(),
        incomplete_reasons,
        exclusions: super::exclusions(&rows),
        ingest: (!totals.ingest.is_empty()).then(|| super::Timing::from_samples(&totals.ingest)),
        headline: ["ndcg@10", "recall@10", "rcap@10"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect(),
        averaging: super::Averaging::Subsets,
        retrievers: super::summarize(&rows, &options.retrievers),
        queries: rows,
    })
}

/// Everything ranking one collection needs.
struct Context<'a> {
    collection: &'a Collection,
    options: &'a super::Options,
    ingest: &'a mut Vec<u64>,
}

/// BM25 statistics over one whole corpus, for one tokeniser.
struct Baseline {
    retriever: super::Retriever,
    tokenizer: super::bm25::Tokenizer,
    statistics: super::bm25::Statistics,
}

fn rank_collection(
    context: &mut Context<'_>,
    members: &[Member],
    rows: &mut Vec<(usize, super::QueryRow)>,
    progress: &mut dyn FnMut(usize),
) {
    let baselines: Vec<Baseline> = context
        .options
        .retrievers
        .iter()
        .filter_map(|retriever| {
            retriever.tokenizer().map(|tokenizer| Baseline {
                retriever: *retriever,
                tokenizer,
                statistics: super::bm25::Statistics::new(
                    context
                        .collection
                        .texts
                        .iter()
                        .map(|text| tokenizer.tokens(text)),
                ),
            })
        })
        .collect();
    let mut scenes: std::collections::BTreeMap<String, Vec<Member>> =
        std::collections::BTreeMap::new();
    for member in members {
        let scene = context.scene_of(*member);
        scenes.entry(scene).or_default().push(*member);
    }
    for (scene, group) in scenes {
        rows.extend(context.rank_scene(&scene, &group, &baselines));
        progress(rows.len());
    }
}

impl Context<'_> {
    /// The scene a query is ranked in: the scene named exactly like the query,
    /// else the first two `_` segments of its identifier.
    fn scene_of(&self, member: Member) -> String {
        let Some((_, query)) = self.collection.query(member) else {
            return String::new();
        };
        if self.collection.scenes.contains_key(&query.id) {
            return query.id.clone();
        }
        query.id.split('_').take(2).collect::<Vec<_>>().join("_")
    }

    fn rank_scene(
        &mut self,
        scene: &str,
        members: &[Member],
        baselines: &[Baseline],
    ) -> Vec<(usize, super::QueryRow)> {
        let collection = self.collection;
        let candidates = collection
            .scenes
            .get(scene)
            .filter(|positions| !positions.is_empty());
        let Some(candidates) = candidates else {
            return self.fail_scene(scene, members, "the scene has no candidate documents");
        };
        let ids: Vec<&str> = candidates
            .iter()
            .filter_map(|position| collection.ids.get(*position).map(String::as_str))
            .collect();
        let texts: Vec<&str> = candidates
            .iter()
            .filter_map(|position| collection.texts.get(*position).map(String::as_str))
            .collect();
        let queries: Vec<&str> = members
            .iter()
            .filter_map(|member| {
                collection
                    .query(*member)
                    .map(|(_, query)| query.text.as_str())
            })
            .collect();
        let mut rankings = bm25_rankings(baselines, &texts, &queries);
        rankings.extend(self.mneme_rankings(&texts, &queries));
        members
            .iter()
            .enumerate()
            .map(|(index, member)| {
                (
                    member.order,
                    self.row(scene, *member, &ids, &rankings, index),
                )
            })
            .collect()
    }

    fn mneme_rankings(&mut self, texts: &[&str], queries: &[&str]) -> Vec<Rankings> {
        let selected: Vec<(super::Retriever, super::recall::Configuration)> = self
            .options
            .retrievers
            .iter()
            .filter_map(|retriever| {
                retriever
                    .recall()
                    .map(|configuration| (*retriever, configuration))
            })
            .collect();
        if selected.is_empty() {
            return Vec::new();
        }
        let (scene, commit_micros) = super::measure(|| super::recall::Scene::ingest(texts));
        let mut scene = match scene {
            Ok(scene) => scene,
            Err(reason) => {
                return selected
                    .iter()
                    .map(|(retriever, _)| Rankings::failed(*retriever, queries.len(), &reason))
                    .collect();
            }
        };
        let configurations: Vec<super::recall::Configuration> = selected
            .iter()
            .map(|(_, configuration)| *configuration)
            .collect();
        let answers = scene.rank(queries, &configurations);
        self.ingest
            .push(commit_micros.saturating_add(answers.index_micros));
        selected
            .iter()
            .enumerate()
            .map(|(column, (retriever, _))| Rankings {
                retriever: *retriever,
                ranked: answers
                    .ranked
                    .iter()
                    .map(|row| row.get(column).cloned().unwrap_or_else(missing_answer))
                    .collect(),
            })
            .collect()
    }

    fn row(
        &self,
        scene: &str,
        member: Member,
        ids: &[&str],
        rankings: &[Rankings],
        index: usize,
    ) -> super::QueryRow {
        let (subset, query) = match self.collection.query(member) {
            Some((subset, query)) => (subset.name.clone(), query),
            None => return unknown_row(scene),
        };
        let labels = self
            .collection
            .subsets
            .get(member.subset)
            .and_then(|entry| entry.labels.get(&query.id));
        let judgements = labels.map(super::metrics::Judgements::new);
        let relevant = judgements
            .as_ref()
            .map_or(0, super::metrics::Judgements::relevant);
        let results = rankings
            .iter()
            .map(|rankings| {
                let ranked = rankings
                    .ranked
                    .get(index)
                    .cloned()
                    .unwrap_or_else(missing_answer);
                let values = metrics(&ranked.order, ids, judgements.as_ref());
                let result = super::result(
                    super::Ranking {
                        order: &ranked.order,
                        status: ranked.status,
                        reason: ranked.reason,
                        micros: ranked.micros,
                    },
                    ids,
                    self.options.ranked_depth,
                    values,
                );
                (rankings.retriever.id().to_owned(), result)
            })
            .collect();
        super::QueryRow {
            id: query.id.clone(),
            subset,
            scene: Some(scene.to_owned()),
            excluded: (relevant == 0).then(|| "no-relevance".to_owned()),
            results,
        }
    }

    fn fail_scene(
        &self,
        scene: &str,
        members: &[Member],
        reason: &str,
    ) -> Vec<(usize, super::QueryRow)> {
        let rankings: Vec<Rankings> = self
            .options
            .retrievers
            .iter()
            .map(|retriever| Rankings::failed(*retriever, members.len(), reason))
            .collect();
        members
            .iter()
            .enumerate()
            .map(|(index, member)| {
                (
                    member.order,
                    self.row(scene, *member, &[], &rankings, index),
                )
            })
            .collect()
    }
}

/// One retriever's rankings of a scene's queries, by candidate position.
struct Rankings {
    retriever: super::Retriever,
    ranked: Vec<super::recall::Ranked>,
}

impl Rankings {
    fn failed(retriever: super::Retriever, queries: usize, reason: &str) -> Self {
        let ranked = super::recall::Ranked {
            order: Vec::new(),
            status: "failed",
            reason: Some(reason.to_owned()),
            micros: 0,
        };
        Rankings {
            retriever,
            ranked: vec![ranked; queries],
        }
    }
}

fn missing_answer() -> super::recall::Ranked {
    super::recall::Ranked {
        order: Vec::new(),
        status: "failed",
        reason: Some("no ranking was produced for this query".to_owned()),
        micros: 0,
    }
}

fn unknown_row(scene: &str) -> super::QueryRow {
    super::QueryRow {
        id: String::new(),
        subset: String::new(),
        scene: Some(scene.to_owned()),
        excluded: Some("unreadable".to_owned()),
        results: std::collections::BTreeMap::new(),
    }
}

/// BM25 over the candidates of one scene, with whole-corpus statistics.
fn bm25_rankings(baselines: &[Baseline], texts: &[&str], queries: &[&str]) -> Vec<Rankings> {
    baselines
        .iter()
        .map(|baseline| {
            let documents: Vec<Vec<String>> = texts
                .iter()
                .map(|text| baseline.tokenizer.tokens(text))
                .collect();
            let scorer = super::bm25::Scorer::new(&baseline.statistics, &documents);
            let ranked = queries
                .iter()
                .map(|query| {
                    let (order, micros) =
                        super::measure(|| scorer.ranking(&baseline.tokenizer.tokens(query)));
                    super::recall::Ranked {
                        order,
                        status: "complete",
                        reason: None,
                        micros,
                    }
                })
                .collect();
            Rankings {
                retriever: baseline.retriever,
                ranked,
            }
        })
        .collect()
}

/// nDCG, recall and capped recall at every cut-off.
fn metrics(
    order: &[usize],
    ids: &[&str],
    judgements: Option<&super::metrics::Judgements<'_>>,
) -> std::collections::BTreeMap<String, f64> {
    let ranked: Vec<&str> = order
        .iter()
        .filter_map(|position| ids.get(*position).copied())
        .collect();
    K_VALUES
        .iter()
        .flat_map(|k| {
            let (ndcg, recall, capped) = judgements.map_or((0.0, 0.0, 0.0), |judgements| {
                (
                    judgements.ndcg(&ranked, *k),
                    judgements.recall(&ranked, *k),
                    judgements.capped_recall(&ranked, *k),
                )
            });
            [
                (format!("ndcg@{k}"), ndcg),
                (format!("recall@{k}"), recall),
                (format!("rcap@{k}"), capped),
            ]
        })
        .collect()
}

/// Read every collection of a task directory.
fn load(
    task: &std::path::Path,
    inputs: &mut Vec<super::InputFile>,
) -> Result<Vec<Collection>, String> {
    let directories = subset_directories(task)?;
    if directories.is_empty() {
        return Err(format!(
            "{} has no subset directory with queries.jsonl",
            task.display()
        ));
    }
    if task.join("corpus.jsonl").is_file() {
        let mut collection = collection(task, inputs)?;
        for directory in &directories {
            collection.subsets.push(subset(directory, inputs)?);
        }
        return Ok(vec![collection]);
    }
    directories
        .iter()
        .map(|directory| {
            let mut collection = collection(directory, inputs)?;
            collection.subsets.push(subset(directory, inputs)?);
            Ok(collection)
        })
        .collect()
}

fn subset_directories(task: &std::path::Path) -> Result<Vec<std::path::PathBuf>, String> {
    let entries = std::fs::read_dir(task)
        .map_err(|error| format!("cannot list {}: {error}", task.display()))?;
    let paths = entries
        .map(|entry| {
            entry
                .map(|entry| entry.path())
                .map_err(|error| format!("cannot list {}: {error}", task.display()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut directories: Vec<std::path::PathBuf> = paths
        .into_iter()
        .filter(|path| path.join("queries.jsonl").is_file())
        .collect();
    directories.sort();
    Ok(directories)
}

fn collection(
    directory: &std::path::Path,
    inputs: &mut Vec<super::InputFile>,
) -> Result<Collection, String> {
    let documents: Vec<Document> = read_lines(&directory.join("corpus.jsonl"), inputs)?;
    let mut positions = std::collections::HashMap::with_capacity(documents.len());
    let mut ids = Vec::with_capacity(documents.len());
    let mut texts = Vec::with_capacity(documents.len());
    for (position, document) in documents.into_iter().enumerate() {
        if positions.insert(document.id.clone(), position).is_some() {
            return Err(format!("corpus document {} appears twice", document.id));
        }
        texts.push(format!(
            "{} {}",
            document.title.unwrap_or_default(),
            document.text.unwrap_or_default()
        ));
        ids.push(document.id);
    }
    let lists: Vec<Candidates> = read_lines(&directory.join("candidates.jsonl"), inputs)?;
    let mut scenes = std::collections::HashMap::with_capacity(lists.len());
    for list in lists {
        let mut members = Vec::with_capacity(list.candidate_doc_ids.len());
        for id in &list.candidate_doc_ids {
            let position = positions.get(id).ok_or_else(|| {
                format!("scene {} names {id}, which the corpus lacks", list.scene_id)
            })?;
            members.push(*position);
        }
        scenes.insert(list.scene_id, members);
    }
    Ok(Collection {
        ids,
        texts,
        scenes,
        subsets: Vec::new(),
    })
}

fn subset(
    directory: &std::path::Path,
    inputs: &mut Vec<super::InputFile>,
) -> Result<Subset, String> {
    let queries: Vec<Query> = read_lines(&directory.join("queries.jsonl"), inputs)?;
    let path = directory.join("qrels.tsv");
    let (input, bytes) = super::InputFile::read(&path)?;
    inputs.push(input);
    let text = String::from_utf8(bytes)
        .map_err(|error| format!("{} is not UTF-8: {error}", path.display()))?;
    let mut labels: std::collections::HashMap<String, std::collections::BTreeMap<String, i64>> =
        std::collections::HashMap::new();
    for (number, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let [query, document, score] = fields.as_slice() else {
            return Err(format!(
                "{} line {} does not hold three tab-separated fields",
                path.display(),
                number.saturating_add(1)
            ));
        };
        let score: i64 = score.trim().parse().map_err(|error| {
            format!(
                "{} line {}: {error}",
                path.display(),
                number.saturating_add(1)
            )
        })?;
        labels
            .entry((*query).to_owned())
            .or_default()
            .insert((*document).to_owned(), score);
    }
    let name = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(Subset {
        name,
        queries,
        labels,
    })
}

fn read_lines<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
    inputs: &mut Vec<super::InputFile>,
) -> Result<Vec<T>, String> {
    let (input, bytes) = super::InputFile::read(path)?;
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
