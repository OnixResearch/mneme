use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RankedSet {
    pub retriever: super::super::Retriever,
    pub ranked: Vec<super::super::recall::Ranked>,
}

pub(super) fn generate(
    corpus: &loader::Corpus,
    queries: &[loader::Query],
    retrievers: &[super::super::Retriever],
) -> (Vec<RankedSet>, Vec<u64>) {
    let texts: Vec<&str> = corpus.texts.iter().map(String::as_str).collect();
    let query_texts: Vec<&str> = queries.iter().map(|query| query.text.as_str()).collect();
    let mut ranked = bm25_rankings(&texts, queries, retrievers);
    let (recall, ingest) = recall_rankings(&texts, &query_texts, retrievers);
    ranked.extend(recall);
    (ranked, ingest)
}

fn bm25_rankings(
    texts: &[&str],
    queries: &[loader::Query],
    retrievers: &[super::super::Retriever],
) -> Vec<RankedSet> {
    let mut groups = Vec::with_capacity(retrievers.len());
    for retriever in retrievers {
        let Some(tokenizer) = retriever.tokenizer() else {
            continue;
        };
        let documents: Vec<Vec<String>> = texts.iter().map(|text| tokenizer.tokens(text)).collect();
        let statistics = super::super::bm25::Statistics::new(&documents);
        let scorer = super::super::bm25::Scorer::new(&statistics, &documents);
        let ranked = queries
            .iter()
            .map(|query| {
                let (order, micros) =
                    super::super::measure(|| scorer.ranking(&tokenizer.tokens(&query.text)));
                super::super::recall::Ranked {
                    order,
                    status: "complete",
                    reason: None,
                    micros,
                }
            })
            .collect();
        groups.push(RankedSet {
            retriever: *retriever,
            ranked,
        });
    }
    groups
}

fn recall_rankings(
    texts: &[&str],
    queries: &[&str],
    retrievers: &[super::super::Retriever],
) -> (Vec<RankedSet>, Vec<u64>) {
    let selected: Vec<(super::super::Retriever, super::super::recall::Configuration)> = retrievers
        .iter()
        .filter_map(|retriever| retriever.recall().map(|mode| (*retriever, mode)))
        .collect();
    if selected.is_empty() || queries.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let (scene, commit_micros) =
        super::super::measure(|| super::super::recall::Scene::ingest(texts));
    let mut scene = match scene {
        Ok(scene) => scene,
        Err(reason) => {
            return (
                failed_rankings(&selected, queries.len(), &reason),
                Vec::new(),
            );
        }
    };
    let configurations: Vec<super::super::recall::Configuration> = selected
        .iter()
        .map(|(_, configuration)| *configuration)
        .collect();
    let answers = scene.rank(queries, &configurations);
    let mut groups = selected
        .iter()
        .map(|(retriever, _)| RankedSet {
            retriever: *retriever,
            ranked: Vec::with_capacity(queries.len()),
        })
        .collect::<Vec<_>>();
    for row in answers.ranked {
        for (group, result) in groups.iter_mut().zip(row) {
            group.ranked.push(result);
        }
    }
    (
        groups,
        vec![commit_micros.saturating_add(answers.index_micros)],
    )
}

fn failed_rankings(
    selected: &[(super::super::Retriever, super::super::recall::Configuration)],
    query_count: usize,
    reason: &str,
) -> Vec<RankedSet> {
    selected
        .iter()
        .map(|(retriever, _)| RankedSet {
            retriever: *retriever,
            ranked: vec![
                super::super::recall::Ranked {
                    order: Vec::new(),
                    status: "failed",
                    reason: Some(reason.to_owned()),
                    micros: 0,
                };
                query_count
            ],
        })
        .collect()
}

pub(super) fn without_excluded(order: &[usize], ids: &[&str], excluded: &[String]) -> Vec<usize> {
    let mut filtered = Vec::with_capacity(order.len());
    for position in order {
        if ids.get(*position).is_some_and(|id| {
            excluded
                .binary_search_by(|excluded_id| excluded_id.as_str().cmp(id))
                .is_err()
        }) {
            filtered.push(*position);
        }
    }
    filtered
}
