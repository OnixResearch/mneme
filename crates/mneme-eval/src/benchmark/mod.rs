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
pub mod report;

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
    pub inputs: Vec<report::InputFile>,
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
    pub ingest: Option<report::Timing>,
    pub headline: Vec<String>,
    pub averaging: Averaging,
    pub retrievers: Vec<report::RetrieverSummary>,
    pub queries: Vec<report::QueryRow>,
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

    fn summary_line(&self, summary: &report::RetrieverSummary) -> String {
        format!(
            "{:<20}{}{:>10.1}{:>10}{:>10}\n",
            summary.id,
            self.summary_values(summary),
            summary.mean_returned,
            milliseconds(summary.timing.p50_us),
            milliseconds(summary.timing.p95_us)
        )
    }

    fn summary_values(&self, summary: &report::RetrieverSummary) -> String {
        let source = match self.averaging {
            Averaging::Queries => &summary.metrics,
            Averaging::Subsets => &summary.subset_mean,
        };
        self.headline
            .iter()
            .map(|name| match source.get(name) {
                Some(value) => format!("{value:>22.4}"),
                None => format!("{:>22}", "-"),
            })
            .collect()
    }
}

fn milliseconds(micros: Option<u64>) -> String {
    micros.map_or_else(
        || "-".to_owned(),
        |value| format!("{:.2}", value as f64 / 1000.0),
    )
}

/// Summarize raw ingest samples for a report.
pub(crate) fn timing(samples: &[u64]) -> report::Timing {
    report::Timing::from_samples(samples)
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

/// A query result from a ranking of corpus positions.
pub(crate) fn result(
    ranking: Ranking<'_>,
    ids: &[&str],
    depth: usize,
    metrics: std::collections::BTreeMap<String, f64>,
) -> report::QueryResult {
    let keep = if depth == 0 {
        ranking.order.len()
    } else {
        depth.min(ranking.order.len())
    };
    report::QueryResult {
        status: ranking.status.to_owned(),
        reason: ranking.reason,
        returned: ranking.order.len(),
        ranked: ranked_ids(ranking.order, ids, keep),
        metrics,
        micros: ranking.micros,
    }
}

fn ranked_ids(order: &[usize], ids: &[&str], keep: usize) -> Vec<String> {
    order
        .iter()
        .take(keep)
        .filter_map(|position| ids.get(*position).map(|id| (*id).to_owned()))
        .collect()
}

/// A retriever's ranking of one query, by corpus position.
pub(crate) struct Ranking<'a> {
    pub order: &'a [usize],
    pub status: &'static str,
    pub reason: Option<String>,
    pub micros: u64,
}

/// Per-retriever averages over the rows that are not excluded.
pub(crate) fn summarize(
    rows: &[report::QueryRow],
    retrievers: &[Retriever],
) -> Vec<report::RetrieverSummary> {
    retrievers
        .iter()
        .map(|retriever| summarize_one(rows, *retriever))
        .collect()
}

fn summarize_one(rows: &[report::QueryRow], retriever: Retriever) -> report::RetrieverSummary {
    let id = retriever.id();
    summarize_samples(id, retriever, collect_results(rows, id))
}

fn summarize_samples(
    id: &str,
    retriever: Retriever,
    samples: Samples<'_>,
) -> report::RetrieverSummary {
    let metrics = means(samples.counted.iter().map(|(_, result)| *result));
    let subsets = subset_summaries(&samples.counted);
    let mean_returned = samples.mean_returned();
    report::RetrieverSummary {
        id: id.to_owned(),
        configuration: retriever.configuration(),
        averaged: samples.counted.len(),
        statuses: samples.statuses,
        mean_returned,
        subset_mean: subset_means(&subsets),
        metrics,
        subsets,
        timing: report::Timing::from_samples(&samples.micros),
    }
}

struct Samples<'a> {
    statuses: std::collections::BTreeMap<String, usize>,
    micros: Vec<u64>,
    counted: Vec<(&'a str, &'a report::QueryResult)>,
}

impl Samples<'_> {
    fn mean_returned(&self) -> f64 {
        let total: usize = self.counted.iter().map(|(_, result)| result.returned).sum();
        mean(metrics::count(total), self.counted.len())
    }
}

fn collect_results<'a>(rows: &'a [report::QueryRow], id: &str) -> Samples<'a> {
    let mut statuses = std::collections::BTreeMap::new();
    let mut micros = Vec::with_capacity(rows.len());
    let mut counted = Vec::with_capacity(rows.len());
    record_results(rows, id, &mut statuses, &mut micros, &mut counted);
    Samples {
        statuses,
        micros,
        counted,
    }
}

fn record_results<'a>(
    rows: &'a [report::QueryRow],
    id: &str,
    statuses: &mut std::collections::BTreeMap<String, usize>,
    micros: &mut Vec<u64>,
    counted: &mut Vec<(&'a str, &'a report::QueryResult)>,
) {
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
}

fn subset_summaries(
    counted: &[(&str, &report::QueryResult)],
) -> std::collections::BTreeMap<String, report::SubsetSummary> {
    let names: std::collections::BTreeSet<&str> = counted.iter().map(|(name, _)| *name).collect();
    names
        .into_iter()
        .map(|name| {
            let members: Vec<&report::QueryResult> = counted
                .iter()
                .filter(|(subset, _)| *subset == name)
                .map(|(_, result)| *result)
                .collect();
            let summary = report::SubsetSummary {
                queries: members.len(),
                metrics: means(members.into_iter()),
            };
            (name.to_owned(), summary)
        })
        .collect()
}

fn means<'a>(
    results: impl Iterator<Item = &'a report::QueryResult>,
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
    subsets: &std::collections::BTreeMap<String, report::SubsetSummary>,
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
    rows: &[report::QueryRow],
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
pub(crate) fn exclusions(rows: &[report::QueryRow]) -> std::collections::BTreeMap<String, usize> {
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
