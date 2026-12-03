//! Benchmark inputs, per-query answers and retriever summaries.
//!
//! The parent module owns the [`Report`](super::Report) that composes these
//! values and re-exposes them through its private namespace; each type lives
//! here so the report surface has one focused home.

use serde::Serialize;

/// One input file the run read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

impl InputFile {
    /// Read a file and record its size and digest.
    pub fn read(path: &std::path::Path) -> Result<(InputFile, Vec<u8>), String> {
        let bytes = std::fs::read(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let file = InputFile {
            path: path.display().to_string(),
            bytes: u64::try_from(bytes.len())
                .map_err(|_| format!("{} is larger than 2^64 bytes", path.display()))?,
            sha256: mneme_core::ContentDigest::of_source_bytes_with(
                &bytes,
                mneme_core::HashAlgorithm::Sha256,
            )
            .to_hex(),
        };
        Ok((file, bytes))
    }
}

/// Microsecond timing samples. Percentiles are withheld below two samples.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Timing {
    pub samples: usize,
    pub total_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p50_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub p95_us: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_us: Option<u64>,
}

impl Timing {
    /// Summarize raw microsecond samples.
    pub fn from_samples(samples: &[u64]) -> Self {
        let mut values = samples.to_vec();
        values.sort_unstable();
        let percentiles = (values.len() >= 2).then(|| {
            (
                crate::summary::nearest_rank(&values, 50),
                crate::summary::nearest_rank(&values, 95),
            )
        });
        Timing {
            samples: values.len(),
            total_us: values
                .iter()
                .fold(0_u64, |sum, value| sum.saturating_add(*value)),
            p50_us: percentiles.map(|(p50, _)| p50),
            p95_us: percentiles.map(|(_, p95)| p95),
            max_us: values.last().copied(),
        }
    }
}

/// One retriever's answer to one query.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    /// `complete`, `incomplete` or `failed`.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Documents the retriever ranked.
    pub returned: usize,
    /// Ranked corpus identifiers, to the run's ranked depth.
    pub ranked: Vec<String>,
    pub metrics: std::collections::BTreeMap<String, f64>,
    pub micros: u64,
}

/// One query and every retriever's answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryRow {
    pub id: String,
    /// Question type (LongMemEval) or subset (LMEB).
    pub subset: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<String>,
    /// Why the query is left out of the averages, if it is.
    pub excluded: Option<String>,
    pub results: std::collections::BTreeMap<String, QueryResult>,
}

/// Averages over one subset's queries.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubsetSummary {
    pub queries: usize,
    pub metrics: std::collections::BTreeMap<String, f64>,
}

/// One retriever's averages over the queries that count.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrieverSummary {
    pub id: String,
    pub configuration: String,
    /// Queries in the averages.
    pub averaged: usize,
    /// Result statuses over every query, excluded ones included.
    pub statuses: std::collections::BTreeMap<String, usize>,
    /// Mean number of documents ranked per averaged query.
    pub mean_returned: f64,
    /// Means over the averaged queries.
    pub metrics: std::collections::BTreeMap<String, f64>,
    /// Means of the per-subset means.
    pub subset_mean: std::collections::BTreeMap<String, f64>,
    pub subsets: std::collections::BTreeMap<String, SubsetSummary>,
    pub timing: Timing,
}
