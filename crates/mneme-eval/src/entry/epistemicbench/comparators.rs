//! The external comparator and baseline registry.
//!
//! Each entry names an external memory system, or a retrieval baseline, the
//! suite would run the same dimensions against. This build links no adapter
//! for any of them and starts no external runtime, so every entry is
//! [`ComparatorStatus::Unavailable`] with the reason. An entry may only be
//! reported [`ComparatorStatus::Executed`] with an immutable adapter pin and
//! runtime pin, a `blake3:` or `sha256:` digest of the dataset it ran on,
//! named metrics with units, and the digest of the execution receipt that
//! produced them; the report verifier refuses an `Executed` entry missing
//! any of them or carrying a placeholder.

/// One metric an executed comparator produced.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparatorMetric {
    /// The metric contract's name, for example `recall_at_10`.
    pub name: String,
    /// The unit of `value`, for example `per_mille`.
    pub unit: String,
    pub value: u64,
}

/// Whether a comparator ran.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ComparatorStatus {
    /// An adapter ran the comparator on a digest-bound dataset.
    Executed {
        /// The adapter that ran, pinned as `name@version`.
        adapter_version: String,
        /// The comparator runtime that ran, pinned as `name@version`.
        runtime_version: String,
        dataset_digest: String,
        metrics: Vec<ComparatorMetric>,
        /// The digest of the execution receipt binding the run.
        receipt_digest: String,
    },
    /// The comparator did not run, and why.
    Unavailable { reason: String },
}

/// One external system or baseline and its execution status.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparator {
    /// The system's name.
    pub name: String,
    /// Where its source is published.
    pub upstream: String,
    /// The runtime an adapter would have to start.
    pub runtime: String,
    pub status: ComparatorStatus,
}

/// A registered comparator: name, upstream, required runtime and why this
/// build does not run it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub name: &'static str,
    pub upstream: &'static str,
    pub runtime: &'static str,
    pub reason: &'static str,
}

/// Why no external system runs in this build.
const NO_ADAPTER: &str = "no adapter for this system is linked into mneme-eval and the benchmark \
     starts no external runtime or network service; no score is reported";

/// Why the BM25+vector baseline does not run in this build.
const NO_VECTOR_RUNNER: &str = "no dense-embedding vector runner is configured for this offline \
     benchmark; mneme-recall's in-crate vector mode is a character-trigram projection, not the \
     BM25+dense-vector baseline, so no score is reported";

/// The comparators the suite names, in report order.
pub const DESCRIPTORS: [Descriptor; 6] = [
    Descriptor {
        name: "Mem0",
        upstream: "https://github.com/mem0ai/mem0",
        runtime: "Python service with an LLM and an embedding provider",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "Zep/Graphiti",
        upstream: "https://github.com/getzep/graphiti",
        runtime: "Python service with a graph database and an LLM provider",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "Letta",
        upstream: "https://github.com/letta-ai/letta",
        runtime: "Python agent server with an LLM provider",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "HippoRAG",
        upstream: "https://github.com/OSU-NLP-Group/HippoRAG",
        runtime: "Python pipeline with an LLM and an embedding model",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "PageIndex",
        upstream: "https://github.com/VectifyAI/PageIndex",
        runtime: "Python pipeline with an LLM provider",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "BM25+vector baseline",
        upstream: "local baseline: BM25 lexical ranking fused with a dense embedding index",
        runtime: "a dense embedding model and a vector index runner",
        reason: NO_VECTOR_RUNNER,
    },
];

/// The registry as this build reports it: every comparator unavailable.
pub fn registry() -> Vec<Comparator> {
    DESCRIPTORS
        .iter()
        .map(|descriptor| Comparator {
            name: descriptor.name.to_owned(),
            upstream: descriptor.upstream.to_owned(),
            runtime: descriptor.runtime.to_owned(),
            status: ComparatorStatus::Unavailable {
                reason: descriptor.reason.to_owned(),
            },
        })
        .collect()
}

/// Version text that names no immutable release.
const PLACEHOLDERS: [&str; 8] = ["", "?", "*", "unknown", "latest", "main", "master", "head"];

fn is_placeholder(text: &str) -> bool {
    PLACEHOLDERS
        .iter()
        .any(|placeholder| text.eq_ignore_ascii_case(placeholder))
}

/// Whether `text` is an immutable pin `name@version` with no whitespace and
/// no placeholder on either side.
fn is_pinned(text: &str) -> bool {
    let has_whitespace = text.chars().any(char::is_whitespace);
    let parts = text.split_once('@');
    !has_whitespace
        && parts.is_some_and(|(name, version)| !is_placeholder(name) && !is_placeholder(version))
}

/// Whether `text` is `blake3:` or `sha256:` followed by 64 lower-case hex digits.
pub fn is_digest(text: &str) -> bool {
    let hex = text
        .strip_prefix("blake3:")
        .or_else(|| text.strip_prefix("sha256:"));
    hex.is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// Why the metrics of an executed comparator cannot stand, if they cannot.
fn metric_defect(metrics: &[ComparatorMetric]) -> Option<&'static str> {
    let names: std::collections::BTreeSet<&str> =
        metrics.iter().map(|metric| metric.name.as_str()).collect();
    let is_unnamed = metrics
        .iter()
        .any(|metric| is_placeholder(&metric.name) || is_placeholder(&metric.unit));
    if metrics.is_empty() {
        Some("an executed comparator must report metrics")
    } else if is_unnamed {
        Some("every metric needs a contract name and a unit")
    } else if names.len() != metrics.len() {
        Some("metric names must be unique")
    } else {
        None
    }
}

/// Why a comparator entry cannot stand, if it cannot. An entry must match
/// its registered descriptor; an `Executed` entry must carry immutable
/// adapter and runtime pins, a valid dataset digest, named metrics and a
/// valid receipt digest; an `Unavailable` entry must say why.
pub fn defect(comparator: &Comparator, descriptor: &Descriptor) -> Option<String> {
    let name = &comparator.name;
    if comparator.upstream != descriptor.upstream || comparator.runtime != descriptor.runtime {
        return Some(format!("{name}: does not match its registered descriptor"));
    }
    let problem = if let ComparatorStatus::Unavailable { reason } = &comparator.status {
        reason
            .trim()
            .is_empty()
            .then_some("an unavailable comparator needs a reason")
    } else {
        executed_defect(&comparator.status)
    };
    problem.map(|problem| format!("{name}: {problem}"))
}

/// Why an `Executed` status cannot stand, if it cannot.
fn executed_defect(status: &ComparatorStatus) -> Option<&'static str> {
    let ComparatorStatus::Executed {
        adapter_version,
        runtime_version,
        dataset_digest,
        metrics,
        receipt_digest,
    } = status
    else {
        return None;
    };
    let is_pinned_run = is_pinned(adapter_version) && is_pinned(runtime_version);
    let is_bound = is_digest(dataset_digest) && is_digest(receipt_digest);
    let unpinned = (!is_pinned_run).then_some(UNPINNED);
    unpinned
        .or_else(|| (!is_bound).then_some(UNBOUND))
        .or_else(|| metric_defect(metrics))
}

/// Why an executed comparator without immutable pins cannot stand.
const UNPINNED: &str =
    "an executed comparator needs immutable name@version adapter and runtime pins";

/// Why an executed comparator without digests cannot stand.
const UNBOUND: &str = "an executed comparator needs blake3: or sha256: dataset and receipt digests";
