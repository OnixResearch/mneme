//! Public retrieval benchmarks served by the production store and recall path.
//!
//! An adapter reads a caller-supplied local copy of a dataset, commits each
//! question's or scene's documents into a scratch workspace as source
//! revisions, ranks every query with production recall and with a
//! same-harness BM25 baseline, and scores the rankings with literal ports of
//! the reference metrics. The report pins every input by digest and keeps
//! every query with its status, ranking and metrics; a failure lowers a score
//! instead of disappearing from it.

pub mod beir;
pub(crate) mod bm25;
pub mod conformal;
pub mod lmeb;
pub mod longmemeval;
pub(crate) mod metrics;
pub mod obliq;
pub(crate) mod recall;

use serde::Serialize;

/// Benchmark report format identifier.
pub const REPORT_FORMAT: &str = "mneme.benchmark-report";
/// Benchmark report format version.
pub const REPORT_VERSION: u32 = 1;

/// A ranker under comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Retriever {
    /// BM25 over the LongMemEval paper's space-split tokens.
    Bm25SplitSpace,
    /// BM25 over the terms Mneme's lexical index uses.
    Bm25MnemeTerms,
    /// Production recall, lexical mode.
    MnemeLexical,
    /// Production recall, character-trigram vector mode.
    MnemeVector,
    /// Production recall, both modes fused.
    MnemeFused,
}

impl Retriever {
    /// Every retriever, in report order.
    pub const ALL: [Retriever; 5] = [
        Retriever::Bm25SplitSpace,
        Retriever::Bm25MnemeTerms,
        Retriever::MnemeLexical,
        Retriever::MnemeVector,
        Retriever::MnemeFused,
    ];

    /// The stable identifier used on the command line and in reports.
    pub const fn id(self) -> &'static str {
        match self {
            Retriever::Bm25SplitSpace => "bm25-split-space",
            Retriever::Bm25MnemeTerms => "bm25-mneme-terms",
            Retriever::MnemeLexical => "mneme-lexical",
            Retriever::MnemeVector => "mneme-vector",
            Retriever::MnemeFused => "mneme-fused",
        }
    }

    /// The retriever with this identifier.
    pub fn parse(text: &str) -> Option<Self> {
        Retriever::ALL
            .into_iter()
            .find(|retriever| retriever.id() == text)
    }

    /// What exactly ranks the documents, with the versions that pin it.
    pub fn configuration(self) -> String {
        let okapi = format!(
            "Okapi BM25 ported from rank_bm25 0.2.2 (k1 {}, b {}, epsilon {})",
            bm25::K1,
            bm25::B,
            bm25::EPSILON
        );
        match self {
            Retriever::Bm25SplitSpace => format!("{okapi} over str.split(\" \") tokens"),
            Retriever::Bm25MnemeTerms => format!(
                "{okapi} over Mneme's lexical terms (index {})",
                mneme_recall::LEXICAL_INDEX_VERSION
            ),
            Retriever::MnemeLexical => format!(
                "production recall, lexical mode, index {}",
                mneme_recall::LEXICAL_INDEX_VERSION
            ),
            Retriever::MnemeVector => format!(
                "production recall, vector mode, index {}",
                mneme_recall::VECTOR_INDEX_VERSION
            ),
            Retriever::MnemeFused => format!(
                "production recall, lexical and vector modes, fusion {}",
                mneme_recall::FUSION_POLICY_VERSION
            ),
        }
    }

    /// The BM25 tokeniser, for a BM25 retriever.
    pub(crate) const fn tokenizer(self) -> Option<bm25::Tokenizer> {
        match self {
            Retriever::Bm25SplitSpace => Some(bm25::Tokenizer::SplitSpace),
            Retriever::Bm25MnemeTerms => Some(bm25::Tokenizer::MnemeTerms),
            Retriever::MnemeLexical | Retriever::MnemeVector | Retriever::MnemeFused => None,
        }
    }

    /// The recall configuration, for a Mneme retriever.
    pub(crate) const fn recall(self) -> Option<recall::Configuration> {
        match self {
            Retriever::MnemeLexical => Some(recall::Configuration::Lexical),
            Retriever::MnemeVector => Some(recall::Configuration::Vector),
            Retriever::MnemeFused => Some(recall::Configuration::Fused),
            Retriever::Bm25SplitSpace | Retriever::Bm25MnemeTerms => None,
        }
    }
}

/// Options shared by every adapter.
#[derive(Clone, Debug)]
pub struct Options {
    /// The dataset revision the local copy was taken from.
    pub dataset_revision: String,
    /// Retrievers to run, in report order.
    pub retrievers: Vec<Retriever>,
    /// Rank only the first this-many queries; the run is then incomplete.
    pub limit: Option<usize>,
    /// How many ranked identifiers each result keeps; 0 keeps the whole ranking.
    pub ranked_depth: usize,
    /// RFC 3339 time the report is stamped with.
    pub generated_at: String,
}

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

/// Run a closure and return its result with the elapsed wall-clock time in
/// microseconds.
///
/// This is the benchmark harness's single measurement boundary: the clock is
/// read here and nowhere else, so every ranking and ingest sample is measured
/// the same way.
#[allow(unknown_lints, ambient_clock)] // the benchmark's single latency measurement boundary
pub(crate) fn measure<T>(run: impl FnOnce() -> T) -> (T, u64) {
    let started = std::time::Instant::now();
    let value = run();
    // A measurement past the counter is reported at the counter maximum, about
    // 584,000 years.
    let micros = started.elapsed().as_micros();
    #[allow(unknown_lints, unchecked_narrowing)] // guarded by the explicit `u64::MAX` comparison
    let elapsed = if micros >= u128::from(u64::MAX) {
        u64::MAX
    } else {
        micros as u64
    };
    (value, elapsed)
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

/// How the headline averages are formed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Averaging {
    /// Mean over queries, as LongMemEval reports.
    Queries,
    /// Mean of per-subset means, as MTEB reports a task with subsets.
    Subsets,
}

/// A benchmark run, with everything needed to reproduce and audit it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub format: String,
    pub version: u32,
    pub benchmark: String,
    pub adapter: crate::comparisons::ExternalBenchmarkAdapter,
    pub binary_version: String,
    pub source_revision: Option<String>,
    pub generated_at: String,
    pub inputs: Vec<InputFile>,
    pub granularity: Option<String>,
    pub task: Option<String>,
    /// Separate judgement condition, such as OBLIQ gold or pooled qrels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// Declared full or reduced corpus identity when the adapter supports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corpus_scope: Option<String>,
    /// Digest of the canonical preprocessing protocol description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preprocessing_sha256: Option<String>,
    /// Digest of the selected exclusion file or canonical empty exclusions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusions_sha256: Option<String>,
    /// Digest of retrieval inputs, deliberately independent of qrels/exclusions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_input_sha256: Option<String>,
    pub k_values: Vec<usize>,
    pub ranked_depth: usize,
    pub limit: Option<usize>,
    /// Queries in the dataset before any limit.
    pub dataset_queries: usize,
    /// True only when every dataset query was ranked completely by every
    /// retriever.
    pub complete: bool,
    pub incomplete_reasons: Vec<String>,
    pub exclusions: std::collections::BTreeMap<String, usize>,
    /// Time to commit each scratch workspace and build its recall index, for
    /// Mneme retrievers.
    pub ingest: Option<Timing>,
    pub headline: Vec<String>,
    pub averaging: Averaging,
    pub retrievers: Vec<RetrieverSummary>,
    pub queries: Vec<QueryRow>,
}

impl Report {
    /// Write the report as compact JSON through a temporary file.
    pub fn write_atomic(&self, path: &std::path::Path) -> Result<(), std::io::Error> {
        let mut rendered = serde_json::to_vec(self).map_err(std::io::Error::other)?;
        rendered.push(b'\n');
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension(format!("tmp-report-{}", std::process::id()));
        std::fs::write(&temporary, &rendered)?;
        std::fs::rename(&temporary, path)
    }

    /// A plain-text summary: one row per retriever over the headline metrics.
    pub fn render_human(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.title_line());
        out.push_str(&format!(
            "{:<20}{}{:>10}{:>10}{:>10}\n",
            "retriever",
            self.headline
                .iter()
                .map(|name| format!("{name:>22}"))
                .collect::<String>(),
            "returned",
            "p50 ms",
            "p95 ms"
        ));
        for summary in &self.retrievers {
            out.push_str(&self.summary_line(summary));
        }
        if let Some(ingest) = &self.ingest {
            out.push_str(&format!(
                "scratch workspace commit and index build: {} scenes, p50 {} ms, p95 {} ms\n",
                ingest.samples,
                milliseconds(ingest.p50_us),
                milliseconds(ingest.p95_us)
            ));
        }
        if self.complete {
            out.push_str("result: complete\n");
        } else {
            out.push_str(&format!(
                "result: incomplete — {}\n",
                self.incomplete_reasons.join("; ")
            ));
        }
        out
    }

    fn title_line(&self) -> String {
        let averaged = self
            .retrievers
            .first()
            .map_or(0, |summary| summary.averaged);
        let excluded: Vec<String> = self
            .exclusions
            .iter()
            .map(|(reason, count)| format!("{reason} {count}"))
            .collect();
        let identity = self
            .condition
            .as_deref()
            .map(|condition| {
                format!(
                    " [{condition} judgments, {} corpus]",
                    self.corpus_scope.as_deref().unwrap_or("unspecified")
                )
            })
            .unwrap_or_default();
        format!(
            "{} {}{}: {} of {} queries averaged ({} mean); excluded: {}\n",
            self.benchmark,
            self.granularity
                .as_deref()
                .or(self.task.as_deref())
                .unwrap_or_default(),
            identity,
            averaged,
            self.dataset_queries,
            match self.averaging {
                Averaging::Queries => "query",
                Averaging::Subsets => "subset",
            },
            if excluded.is_empty() {
                "none".to_owned()
            } else {
                excluded.join(", ")
            }
        )
    }

    fn summary_line(&self, summary: &RetrieverSummary) -> String {
        let source = match self.averaging {
            Averaging::Queries => &summary.metrics,
            Averaging::Subsets => &summary.subset_mean,
        };
        let values: String = self
            .headline
            .iter()
            .map(|name| match source.get(name) {
                Some(value) => format!("{value:>22.4}"),
                None => format!("{:>22}", "-"),
            })
            .collect();
        format!(
            "{:<20}{}{:>10.1}{:>10}{:>10}\n",
            summary.id,
            values,
            summary.mean_returned,
            milliseconds(summary.timing.p50_us),
            milliseconds(summary.timing.p95_us)
        )
    }
}

fn milliseconds(micros: Option<u64>) -> String {
    micros.map_or_else(
        || "-".to_owned(),
        |value| format!("{:.2}", value as f64 / 1000.0),
    )
}

/// A query result from a ranking of corpus positions.
pub(crate) fn result(
    ranking: Ranking<'_>,
    ids: &[&str],
    depth: usize,
    metrics: std::collections::BTreeMap<String, f64>,
) -> QueryResult {
    let keep = if depth == 0 {
        ranking.order.len()
    } else {
        depth.min(ranking.order.len())
    };
    QueryResult {
        status: ranking.status.to_owned(),
        reason: ranking.reason,
        returned: ranking.order.len(),
        ranked: ranking
            .order
            .iter()
            .take(keep)
            .filter_map(|position| ids.get(*position).map(|id| (*id).to_owned()))
            .collect(),
        metrics,
        micros: ranking.micros,
    }
}

/// A retriever's ranking of one query, by corpus position.
pub(crate) struct Ranking<'a> {
    pub order: &'a [usize],
    pub status: &'static str,
    pub reason: Option<String>,
    pub micros: u64,
}

/// Per-retriever averages over the rows that are not excluded.
pub(crate) fn summarize(rows: &[QueryRow], retrievers: &[Retriever]) -> Vec<RetrieverSummary> {
    retrievers
        .iter()
        .map(|retriever| summarize_one(rows, *retriever))
        .collect()
}

fn summarize_one(rows: &[QueryRow], retriever: Retriever) -> RetrieverSummary {
    let id = retriever.id();
    let mut statuses = std::collections::BTreeMap::new();
    let mut micros = Vec::with_capacity(rows.len());
    let mut counted: Vec<(&str, &QueryResult)> = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(result) = row.results.get(id) else {
            continue;
        };
        *statuses.entry(result.status.clone()).or_insert(0_usize) += 1;
        micros.push(result.micros);
        if row.excluded.is_none() {
            counted.push((row.subset.as_str(), result));
        }
    }
    let metrics = means(counted.iter().map(|(_, result)| *result));
    let names: std::collections::BTreeSet<&str> = counted.iter().map(|(name, _)| *name).collect();
    let subsets: std::collections::BTreeMap<String, SubsetSummary> = names
        .into_iter()
        .map(|name| {
            let members: Vec<&QueryResult> = counted
                .iter()
                .filter(|(subset, _)| *subset == name)
                .map(|(_, result)| *result)
                .collect();
            let summary = SubsetSummary {
                queries: members.len(),
                metrics: means(members.into_iter()),
            };
            (name.to_owned(), summary)
        })
        .collect();
    let returned: usize = counted.iter().map(|(_, result)| result.returned).sum();
    RetrieverSummary {
        id: id.to_owned(),
        configuration: retriever.configuration(),
        averaged: counted.len(),
        statuses,
        mean_returned: mean(metrics::count(returned), counted.len()),
        subset_mean: subset_means(&subsets),
        metrics,
        subsets,
        timing: Timing::from_samples(&micros),
    }
}

fn means<'a>(
    results: impl Iterator<Item = &'a QueryResult>,
) -> std::collections::BTreeMap<String, f64> {
    let mut sums: std::collections::BTreeMap<String, (f64, usize)> =
        std::collections::BTreeMap::new();
    for result in results {
        for (name, value) in &result.metrics {
            let entry = sums.entry(name.clone()).or_insert((0.0, 0));
            entry.0 += value;
            entry.1 = entry.1.saturating_add(1);
        }
    }
    sums.into_iter()
        .map(|(name, (sum, count))| (name, mean(sum, count)))
        .collect()
}

fn subset_means(
    subsets: &std::collections::BTreeMap<String, SubsetSummary>,
) -> std::collections::BTreeMap<String, f64> {
    let mut sums: std::collections::BTreeMap<String, (f64, usize)> =
        std::collections::BTreeMap::new();
    for summary in subsets.values() {
        for (name, value) in &summary.metrics {
            let entry = sums.entry(name.clone()).or_insert((0.0, 0));
            entry.0 += value;
            entry.1 = entry.1.saturating_add(1);
        }
    }
    sums.into_iter()
        .map(|(name, (sum, count))| (name, mean(sum, count)))
        .collect()
}

fn mean(sum: f64, count: usize) -> f64 {
    if count == 0 {
        0.0
    } else {
        sum / metrics::count(count)
    }
}

/// Why a run cannot stand as a complete benchmark result.
pub(crate) fn incomplete_reasons(
    rows: &[QueryRow],
    dataset_queries: usize,
    retrievers: &[Retriever],
) -> Vec<String> {
    let mut reasons = Vec::with_capacity(retrievers.len().saturating_add(1));
    if rows.len() < dataset_queries {
        reasons.push(format!(
            "ranked {} of {} dataset queries",
            rows.len(),
            dataset_queries
        ));
    }
    for retriever in retrievers {
        let short = rows
            .iter()
            .filter_map(|row| row.results.get(retriever.id()))
            .filter(|result| result.status != "complete")
            .count();
        if short > 0 {
            reasons.push(format!(
                "{}: {short} queries not ranked completely",
                retriever.id()
            ));
        }
    }
    reasons
}

/// Counts of excluded rows by reason.
pub(crate) fn exclusions(rows: &[QueryRow]) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    for reason in rows.iter().filter_map(|row| row.excluded.as_ref()) {
        *counts.entry(reason.clone()).or_insert(0_usize) += 1;
    }
    counts
}

/// The binary that produced a report.
pub(crate) fn binary_version() -> String {
    concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_PKG_VERSION")).to_owned()
}

/// The source revision the binary was built from, when the build recorded it.
pub(crate) fn source_revision() -> Option<String> {
    option_env!("MNEME_SOURCE_REVISION").map(str::to_owned)
}

/// A retrieval-protocol adapter declaration.
pub(crate) fn declaration(
    benchmark: crate::comparisons::ExternalBenchmark,
    dataset_revision: &str,
    harness_revision: &str,
    preprocessing: &str,
    constraints: &[&str],
) -> Result<crate::comparisons::ExternalBenchmarkAdapter, String> {
    let adapter = crate::comparisons::ExternalBenchmarkAdapter {
        format: crate::comparisons::EXTERNAL_ADAPTER_FORMAT.to_owned(),
        version: crate::runmanifest::RUN_SCHEMA_VERSION,
        benchmark,
        protocol: crate::comparisons::BenchmarkProtocol::Retrieval,
        dataset_revision: dataset_revision.to_owned(),
        harness_revision: harness_revision.to_owned(),
        preprocessing: preprocessing.to_owned(),
        reader: None,
        data_use_constraints: constraints.iter().map(|text| (*text).to_owned()).collect(),
        availability: crate::runmanifest::BackendAvailability::Available,
    };
    adapter.validate()?;
    Ok(adapter)
}
