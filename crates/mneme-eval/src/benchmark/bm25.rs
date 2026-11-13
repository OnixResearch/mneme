//! Okapi BM25, a literal port of `rank_bm25` 0.2.2 `BM25Okapi`.
//!
//! The corpus statistics and the per-document score follow the reference in
//! operation order, so equal inputs give bit-identical scores. Ranking breaks
//! ties by corpus position; NumPy's `argsort` breaks them differently, which is
//! the only place a ranking can differ from the reference.

/// Term-frequency saturation.
pub const K1: f64 = 1.5;
/// Length normalisation.
pub const B: f64 = 0.75;
/// Floor for negative inverse document frequencies, as a share of the mean.
pub const EPSILON: f64 = 0.25;

/// How text becomes BM25 terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tokenizer {
    /// Python's `str.split(" ")`: the LongMemEval paper's tokenisation.
    SplitSpace,
    /// Lowercase runs of alphanumeric characters: the terms Mneme's lexical
    /// index matches.
    Alphanumeric,
}

impl Tokenizer {
    /// The terms of one text, in order, with repeats.
    pub fn tokens(self, text: &str) -> Vec<String> {
        match self {
            Tokenizer::SplitSpace => text.split(' ').map(str::to_owned).collect(),
            Tokenizer::Alphanumeric => text
                .to_lowercase()
                .split(|character: char| !character.is_alphanumeric())
                .filter(|term| !term.is_empty())
                .map(str::to_owned)
                .collect(),
        }
    }
}

/// Corpus-wide statistics: document count, mean length and inverse document
/// frequencies.
pub struct Statistics {
    documents: usize,
    average_length: f64,
    idf: std::collections::HashMap<String, f64>,
}

impl Statistics {
    /// Statistics over a corpus given as token lists, in corpus order.
    pub fn new<I>(documents: I) -> Self
    where
        I: IntoIterator<Item = Vec<String>>,
    {
        let mut frequency: std::collections::HashMap<String, usize> =
            std::collections::HashMap::new();
        let mut order: Vec<String> = Vec::new();
        let mut count = 0_usize;
        let mut total_length = 0_usize;
        for tokens in documents {
            count = count.saturating_add(1);
            total_length = total_length.saturating_add(tokens.len());
            // A document adds at most one vocabulary entry per token.
            frequency.reserve(tokens.len());
            order.reserve(tokens.len());
            let mut seen: std::collections::HashSet<&str> =
                std::collections::HashSet::with_capacity(tokens.len());
            for token in &tokens {
                if seen.insert(token.as_str()) {
                    match frequency.get_mut(token.as_str()) {
                        Some(documents) => *documents = documents.saturating_add(1),
                        None => {
                            frequency.insert(token.clone(), 1);
                            order.push(token.clone());
                        }
                    }
                }
            }
        }
        let average_length = if count == 0 {
            0.0
        } else {
            super::metrics::count(total_length) / super::metrics::count(count)
        };
        Statistics {
            documents: count,
            average_length,
            idf: inverse_frequencies(count, &order, &frequency),
        }
    }

    fn idf(&self, term: &str) -> f64 {
        self.idf.get(term).copied().unwrap_or(0.0)
    }
}

/// `BM25Okapi._calc_idf`: summed in first-appearance order, negative values
/// replaced by `EPSILON` times the mean.
fn inverse_frequencies(
    documents: usize,
    order: &[String],
    frequency: &std::collections::HashMap<String, usize>,
) -> std::collections::HashMap<String, f64> {
    let corpus = super::metrics::count(documents);
    let mut idf = std::collections::HashMap::with_capacity(order.len());
    let mut sum = 0.0;
    let mut negative = Vec::with_capacity(order.len());
    for term in order {
        let containing = super::metrics::count(frequency.get(term).copied().unwrap_or(0));
        let value = (corpus - containing + 0.5).ln() - (containing + 0.5).ln();
        sum += value;
        if value < 0.0 {
            negative.push(term.as_str());
        }
        idf.insert(term.clone(), value);
    }
    if !order.is_empty() {
        let floor = EPSILON * (sum / super::metrics::count(order.len()));
        for term in negative {
            idf.insert(term.to_owned(), floor);
        }
    }
    idf
}

/// Term frequencies of the documents a query is ranked over.
pub struct Scorer<'s> {
    statistics: &'s Statistics,
    lengths: Vec<f64>,
    frequencies: Vec<std::collections::HashMap<String, f64>>,
}

impl<'s> Scorer<'s> {
    /// A scorer over the given documents under corpus-wide statistics.
    pub fn new(statistics: &'s Statistics, documents: &[Vec<String>]) -> Self {
        let mut lengths = Vec::with_capacity(documents.len());
        let mut frequencies = Vec::with_capacity(documents.len());
        for tokens in documents {
            lengths.push(super::metrics::count(tokens.len()));
            let mut counts: std::collections::HashMap<String, f64> =
                std::collections::HashMap::new();
            for token in tokens {
                *counts.entry(token.clone()).or_insert(0.0) += 1.0;
            }
            frequencies.push(counts);
        }
        Scorer {
            statistics,
            lengths,
            frequencies,
        }
    }

    /// `BM25Okapi.get_scores`, accumulated token by token in query order.
    pub fn scores(&self, query: &[String]) -> Vec<f64> {
        let mut scores = vec![0.0; self.lengths.len()];
        if self.statistics.documents == 0 || self.statistics.average_length <= 0.0 {
            return scores;
        }
        for token in query {
            let idf = self.statistics.idf(token);
            for ((score, length), counts) in
                scores.iter_mut().zip(&self.lengths).zip(&self.frequencies)
            {
                let frequency = counts.get(token).copied().unwrap_or(0.0);
                let norm = K1 * ((1.0 - B) + (B * length) / self.statistics.average_length);
                *score += idf * ((frequency * (K1 + 1.0)) / (frequency + norm));
            }
        }
        scores
    }

    /// Every document, best score first; equal scores keep corpus order.
    pub fn ranking(&self, query: &[String]) -> Vec<usize> {
        let scores = self.scores(query);
        let mut order: Vec<usize> = (0..scores.len()).collect();
        order.sort_by(|left, right| {
            let left_score = scores.get(*left).copied().unwrap_or(0.0);
            let right_score = scores.get(*right).copied().unwrap_or(0.0);
            right_score.total_cmp(&left_score).then(left.cmp(right))
        });
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(texts: &[&str]) -> Vec<Vec<String>> {
        texts
            .iter()
            .map(|text| Tokenizer::SplitSpace.tokens(text))
            .collect()
    }

    #[test]
    fn split_space_keeps_empty_tokens_like_python() {
        assert_eq!(
            Tokenizer::SplitSpace.tokens(" a  b"),
            vec!["", "a", "", "b"]
        );
        assert_eq!(
            Tokenizer::Alphanumeric.tokens("Hey, Mel! Grüße 2023-05"),
            vec!["hey", "mel", "grüße", "2023", "05"]
        );
    }

    #[test]
    fn scores_match_the_okapi_formula() {
        let corpus = tokens(&["cat dog", "cat", "bird fish fish"]);
        let statistics = Statistics::new(corpus.clone());
        let scorer = Scorer::new(&statistics, &corpus);
        let scores = scorer.scores(&Tokenizer::SplitSpace.tokens("fish"));
        // fish: n = 1 of N = 3; idf = ln(2.5) - ln(1.5); doc 2 has tf 2, length 3.
        let idf = 2.5_f64.ln() - 1.5_f64.ln();
        let average = 6.0 / 3.0;
        let norm = K1 * ((1.0 - B) + (B * 3.0) / average);
        let expected = idf * ((2.0 * (K1 + 1.0)) / (2.0 + norm));
        assert!((scores[2] - expected).abs() < 1e-12);
        assert!(scores[0].abs() < 1e-12);
        assert_eq!(
            scorer.ranking(&Tokenizer::SplitSpace.tokens("fish")),
            vec![2, 0, 1]
        );
    }

    #[test]
    fn common_terms_take_the_epsilon_floor() {
        // "cat" is in 3 of 4 documents: idf = ln(1.5) - ln(3.5) < 0.
        let corpus = tokens(&["cat a", "cat b", "cat c", "d"]);
        let statistics = Statistics::new(corpus.clone());
        let values: Vec<f64> = ["cat", "a", "b", "c", "d"]
            .iter()
            .map(|term| {
                if *term == "cat" {
                    1.5_f64.ln() - 3.5_f64.ln()
                } else {
                    3.5_f64.ln() - 1.5_f64.ln()
                }
            })
            .collect();
        let mean = values.iter().sum::<f64>() / 5.0;
        assert!((statistics.idf("cat") - EPSILON * mean).abs() < 1e-12);
        assert!(statistics.idf("unknown").abs() < 1e-12);
    }

    #[test]
    fn statistics_cover_the_corpus_while_scores_cover_candidates() {
        let corpus = tokens(&["x y", "x", "z"]);
        let statistics = Statistics::new(corpus.clone());
        let candidates = vec![corpus[2].clone(), corpus[0].clone()];
        let scorer = Scorer::new(&statistics, &candidates);
        assert_eq!(
            scorer.ranking(&Tokenizer::SplitSpace.tokens("y")),
            vec![1, 0]
        );
    }
}
