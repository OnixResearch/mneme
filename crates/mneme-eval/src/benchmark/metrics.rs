//! Retrieval metrics, each a literal port of the reference definition it is
//! compared against.
//!
//! The LongMemEval functions follow `src/retrieval/eval_utils.py` of
//! `xiaowu0162/LongMemEval` at the harness revision the adapter pins. The LMEB
//! functions follow the `pytrec_eval` measures MTEB scores with (`ndcg_cut`,
//! `recall`) and the capped recall of LMEB's `metric.py`.

/// One retrieval outcome at one cut-off.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recall {
    /// 1 when any labelled document is ranked within the cut-off.
    pub any: f64,
    /// 1 when every labelled document is ranked within the cut-off; an empty
    /// label set counts as fully recalled, as in the reference.
    pub all: f64,
    /// NDCG over binary labels.
    pub ndcg: f64,
}

/// LongMemEval's discounted cumulative gain: the first position is
/// undiscounted and position `i` from 2 on is divided by `log2(i)`.
pub fn longmemeval_dcg(relevances: &[f64], k: usize) -> f64 {
    let top = relevances
        .get(..k.min(relevances.len()))
        .unwrap_or_default();
    let Some((first, rest)) = top.split_first() else {
        return 0.0;
    };
    let mut discounted = 0.0;
    for (offset, relevance) in rest.iter().enumerate() {
        discounted += relevance / position_log2(offset.saturating_add(2));
    }
    first + discounted
}

/// LongMemEval's `ndcg`: the ideal ranking sorts the labels of the whole
/// corpus, not only the ranked documents.
pub fn longmemeval_ndcg(
    ranking: &[usize],
    correct: &std::collections::BTreeSet<&str>,
    corpus_ids: &[&str],
    k: usize,
) -> f64 {
    let relevances: Vec<f64> = corpus_ids
        .iter()
        .map(|id| if correct.contains(id) { 1.0 } else { 0.0 })
        .collect();
    let ranked: Vec<f64> = ranking
        .iter()
        .take(k)
        .filter_map(|index| relevances.get(*index).copied())
        .collect();
    let mut ideal = relevances;
    ideal.sort_by(|left, right| right.total_cmp(left));
    let ideal_dcg = longmemeval_dcg(&ideal, k);
    if ideal_dcg <= 0.0 {
        return 0.0;
    }
    longmemeval_dcg(&ranked, k) / ideal_dcg
}

/// LongMemEval's `evaluate_retrieval` at one cut-off.
pub fn longmemeval_recall(
    ranking: &[usize],
    correct: &std::collections::BTreeSet<&str>,
    corpus_ids: &[&str],
    k: usize,
) -> Recall {
    let recalled: std::collections::BTreeSet<&str> = ranking
        .iter()
        .take(k)
        .filter_map(|index| corpus_ids.get(*index).copied())
        .collect();
    let is_any_recalled = correct.iter().any(|id| recalled.contains(id));
    let is_all_recalled = correct.iter().all(|id| recalled.contains(id));
    Recall {
        any: indicator(is_any_recalled),
        all: indicator(is_all_recalled),
        ndcg: longmemeval_ndcg(ranking, correct, corpus_ids, k),
    }
}

/// LongMemEval's `evaluate_retrieval_turn2session`: turn identifiers lose their
/// last `_` segment, and the cut-off grows until it covers `k` distinct
/// sessions or passes the corpus size.
pub fn longmemeval_turn_to_session(
    ranking: &[usize],
    correct: &std::collections::BTreeSet<&str>,
    corpus_ids: &[&str],
    k: usize,
) -> Recall {
    let sessions: Vec<&str> = corpus_ids.iter().map(|id| strip_turn(id)).collect();
    let correct_sessions: std::collections::BTreeSet<&str> =
        correct.iter().map(|id| strip_turn(id)).collect();
    let mut effective_k = k;
    let mut seen: std::collections::BTreeSet<&str> = ranking
        .iter()
        .take(effective_k)
        .filter_map(|index| sessions.get(*index).copied())
        .collect();
    while effective_k <= sessions.len() && seen.len() < k {
        effective_k = effective_k.saturating_add(1);
        if let Some(session) = ranking
            .get(effective_k.saturating_sub(1))
            .and_then(|index| sessions.get(*index))
        {
            seen.insert(session);
        }
    }
    longmemeval_recall(ranking, &correct_sessions, &sessions, effective_k)
}

/// The reference's `'_'.join(docid.split('_')[:-1])`.
fn strip_turn(id: &str) -> &str {
    id.rsplit_once('_').map_or("", |(session, _)| session)
}

/// One query's graded labels, as `pytrec_eval` reads a qrels file.
pub struct Judgements<'a> {
    labels: &'a std::collections::BTreeMap<String, i64>,
    ideal: Vec<f64>,
    relevant: usize,
}

pub(crate) const TREC_K_VALUES: [usize; 5] = [1, 5, 10, 25, 50];

impl<'a> Judgements<'a> {
    /// Judgements over one query's labels. Labels of 0 or below are not
    /// relevant, as in `trec_eval`.
    pub fn new(labels: &'a std::collections::BTreeMap<String, i64>) -> Self {
        let mut ideal: Vec<f64> = labels.values().map(|label| gain(*label)).collect();
        ideal.sort_by(|left, right| right.total_cmp(left));
        let relevant = labels.values().filter(|label| **label > 0).count();
        Judgements {
            labels,
            ideal,
            relevant,
        }
    }

    /// Number of relevant documents.
    pub fn relevant(&self) -> usize {
        self.relevant
    }

    /// `ndcg_cut_k`: gains from the labels, discount `log2(i + 1)`.
    pub fn ndcg(&self, ranked: &[&str], k: usize) -> f64 {
        let ideal = trec_dcg(self.ideal.iter().copied(), k);
        if ideal <= 0.0 {
            return 0.0;
        }
        trec_dcg(ranked.iter().map(|id| self.gain_of(id)), k) / ideal
    }

    /// `recall_k`: relevant documents within the cut-off over all relevant
    /// documents.
    pub fn recall(&self, ranked: &[&str], k: usize) -> f64 {
        ratio(self.hits(ranked, k), self.relevant)
    }

    /// LMEB's `R_cap@k`: hits over `min(relevant, k)`.
    pub fn capped_recall(&self, ranked: &[&str], k: usize) -> f64 {
        ratio(self.hits(ranked, k), self.relevant.min(k))
    }

    fn hits(&self, ranked: &[&str], k: usize) -> usize {
        ranked
            .iter()
            .take(k)
            .filter(|id| self.labels.get(**id).is_some_and(|label| *label > 0))
            .count()
    }

    fn gain_of(&self, id: &str) -> f64 {
        self.labels.get(id).map_or(0.0, |label| gain(*label))
    }
}

/// nDCG, recall and capped recall for one ranking at each requested cut-off.
pub(crate) fn score_ranking(
    order: &[usize],
    ids: &[&str],
    judgements: Option<&Judgements<'_>>,
    cutoffs: &[usize],
) -> std::collections::BTreeMap<String, f64> {
    let ranked: Vec<&str> = order
        .iter()
        .filter_map(|position| ids.get(*position).copied())
        .collect();
    cutoffs
        .iter()
        .flat_map(|cutoff| {
            let (ndcg, recall, capped) = judgements.map_or((0.0, 0.0, 0.0), |judgements| {
                (
                    judgements.ndcg(&ranked, *cutoff),
                    judgements.recall(&ranked, *cutoff),
                    judgements.capped_recall(&ranked, *cutoff),
                )
            });
            [
                (format!("ndcg@{cutoff}"), ndcg),
                (format!("recall@{cutoff}"), recall),
                (format!("rcap@{cutoff}"), capped),
            ]
        })
        .collect()
}

fn trec_dcg(gains: impl Iterator<Item = f64>, k: usize) -> f64 {
    let mut total = 0.0;
    for (offset, value) in gains.take(k).enumerate() {
        total += value / position_log2(offset.saturating_add(2));
    }
    total
}

const fn gain(label: i64) -> f64 {
    // Relevance labels are small integers, exactly representable as `f64`.
    if label > 0 { label as f64 } else { 0.0 }
}

fn position_log2(position: usize) -> f64 {
    count(position).log2()
}

fn ratio(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        return 0.0;
    }
    count(numerator) / count(denominator)
}

/// A count as a float. Counts in a benchmark run stay far below 2^53, where
/// every integer is exact.
pub(crate) fn count(value: usize) -> f64 {
    value as f64
}

fn indicator(value: bool) -> f64 {
    if value { 1.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set<'a>(ids: &[&'a str]) -> std::collections::BTreeSet<&'a str> {
        ids.iter().copied().collect()
    }

    #[test]
    fn longmemeval_dcg_discounts_from_the_second_position() {
        // 1 + 0/log2(2) + 1/log2(3)
        let value = longmemeval_dcg(&[1.0, 0.0, 1.0], 3);
        assert!((value - (1.0 + 1.0 / 3.0_f64.log2())).abs() < 1e-12);
        assert!((longmemeval_dcg(&[1.0, 0.0, 1.0], 2) - 1.0).abs() < 1e-12);
        assert!(longmemeval_dcg(&[], 5).abs() < 1e-12);
    }

    #[test]
    fn longmemeval_recall_counts_any_and_all_labels() {
        let ids = ["a", "answer_1", "b", "answer_2"];
        let correct = set(&["answer_1", "answer_2"]);
        let ranking = [1, 0, 2, 3];
        let at_one = longmemeval_recall(&ranking, &correct, &ids, 1);
        assert!((at_one.any - 1.0).abs() < 1e-12);
        assert!(at_one.all.abs() < 1e-12);
        let at_four = longmemeval_recall(&ranking, &correct, &ids, 4);
        assert!((at_four.all - 1.0).abs() < 1e-12);
        // DCG 1 + 1/log2(4) over ideal 1 + 1/log2(2).
        let expected = (1.0 + 1.0 / 4.0_f64.log2()) / 2.0;
        assert!((at_four.ndcg - expected).abs() < 1e-12);
    }

    #[test]
    fn an_empty_label_set_is_fully_but_never_partly_recalled() {
        let ids = ["a", "b"];
        let outcome = longmemeval_recall(&[0, 1], &set(&[]), &ids, 1);
        assert!(outcome.any.abs() < 1e-12);
        assert!((outcome.all - 1.0).abs() < 1e-12);
        assert!(outcome.ndcg.abs() < 1e-12);
    }

    #[test]
    fn a_short_ranking_leaves_unranked_documents_unrecalled() {
        let ids = ["a", "answer_1", "answer_2"];
        let correct = set(&["answer_1", "answer_2"]);
        let outcome = longmemeval_recall(&[1], &correct, &ids, 10);
        assert!((outcome.any - 1.0).abs() < 1e-12);
        assert!(outcome.all.abs() < 1e-12);
    }

    #[test]
    fn turn_rankings_grow_the_cut_off_to_distinct_sessions() {
        // Sessions s1 (two turns) and answer_s2; the answer turn is third.
        let ids = ["s1_1", "s1_3", "answer_s2_1", "s3_1"];
        let correct = set(&["answer_s2_1"]);
        let ranking = [0, 1, 2, 3];
        // At k = 2 the first two turns cover one session, so the cut-off grows
        // to 3 and reaches the answer session.
        let outcome = longmemeval_turn_to_session(&ranking, &correct, &ids, 2);
        assert!((outcome.all - 1.0).abs() < 1e-12);
        // At k = 1 the cut-off stays 1.
        let first = longmemeval_turn_to_session(&ranking, &correct, &ids, 1);
        assert!(first.any.abs() < 1e-12);
    }

    #[test]
    fn turn_conversion_counts_every_labelled_turn_in_the_ideal_ranking() {
        // Two labelled turns of one session both map to the answer session, so
        // the ideal ranking holds two relevant entries.
        let ids = ["answer_s_1", "answer_s_2", "x_1"];
        let correct = set(&["answer_s_1", "answer_s_2"]);
        // The first two positions cover two sessions; one relevant entry over
        // an ideal of two gives 1 / (1 + 1/log2(2)).
        let split = longmemeval_turn_to_session(&[0, 2, 1], &correct, &ids, 2);
        assert!((split.ndcg - 0.5).abs() < 1e-12, "{}", split.ndcg);
        // Both labelled turns first cover one session, so the cut-off grows to
        // three and the ranking matches the ideal.
        let together = longmemeval_turn_to_session(&[0, 1, 2], &correct, &ids, 2);
        assert!((together.ndcg - 1.0).abs() < 1e-12, "{}", together.ndcg);
        assert!((together.all - 1.0).abs() < 1e-12);
    }

    #[test]
    fn trec_measures_use_graded_gains_and_capped_recall() {
        let labels: std::collections::BTreeMap<String, i64> = [
            ("d1".to_owned(), 2),
            ("d2".to_owned(), 1),
            ("d3".to_owned(), 0),
        ]
        .into_iter()
        .collect();
        let judgements = Judgements::new(&labels);
        assert_eq!(judgements.relevant(), 2);
        let ranked = ["d2", "x", "d1"];
        let dcg = 1.0 / 2.0_f64.log2() + 2.0 / 4.0_f64.log2();
        let ideal = 2.0 / 2.0_f64.log2() + 1.0 / 3.0_f64.log2();
        assert!((judgements.ndcg(&ranked, 3) - dcg / ideal).abs() < 1e-12);
        assert!((judgements.recall(&ranked, 1) - 0.5).abs() < 1e-12);
        assert!((judgements.capped_recall(&ranked, 1) - 1.0).abs() < 1e-12);
        assert!((judgements.capped_recall(&ranked, 3) - 1.0).abs() < 1e-12);
    }
}
