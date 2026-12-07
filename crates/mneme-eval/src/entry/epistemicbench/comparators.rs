//! The external comparator registry.
//!
//! Each comparator names an external memory system the suite would run the
//! same dimensions against. This build links no adapter for any of them and
//! runs no external runtime, so every entry is [`ComparatorStatus::Unavailable`]
//! with the reason. A comparator may only be reported
//! [`ComparatorStatus::Executed`] with the adapter version that ran, the digest
//! of the dataset it ran on and the metrics it produced; the report verifier
//! rejects an `Executed` entry missing any of them.

/// One metric an executed comparator produced.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparatorMetric {
    pub name: String,
    /// The integer value, in the unit its name states.
    pub value: u64,
}

/// Whether a comparator ran.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ComparatorStatus {
    /// An adapter ran the comparator on a digest-bound dataset.
    Executed {
        adapter_version: String,
        dataset_digest: String,
        metrics: Vec<ComparatorMetric>,
    },
    /// The comparator did not run, and why.
    Unavailable { reason: String },
}

/// One external system and its execution status.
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

/// A pinned comparator descriptor: name, upstream and required runtime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Descriptor {
    pub name: &'static str,
    pub upstream: &'static str,
    pub runtime: &'static str,
}

/// The comparators the suite names, in report order.
pub const DESCRIPTORS: [Descriptor; 5] = [
    Descriptor {
        name: "Mem0",
        upstream: "https://github.com/mem0ai/mem0",
        runtime: "Python service with an LLM and an embedding provider",
    },
    Descriptor {
        name: "Zep/Graphiti",
        upstream: "https://github.com/getzep/graphiti",
        runtime: "Python service with a graph database and an LLM provider",
    },
    Descriptor {
        name: "Letta",
        upstream: "https://github.com/letta-ai/letta",
        runtime: "Python agent server with an LLM provider",
    },
    Descriptor {
        name: "HippoRAG",
        upstream: "https://github.com/OSU-NLP-Group/HippoRAG",
        runtime: "Python pipeline with an LLM and an embedding model",
    },
    Descriptor {
        name: "PageIndex",
        upstream: "https://github.com/VectifyAI/PageIndex",
        runtime: "Python pipeline with an LLM provider",
    },
];

/// Why no comparator runs in this build.
pub const UNAVAILABLE_REASON: &str = "no adapter for this system is linked into mneme-eval and \
     the benchmark starts no external runtime or network service; no score is reported";

/// The registry as this build reports it: every comparator unavailable.
pub fn registry() -> Vec<Comparator> {
    DESCRIPTORS
        .iter()
        .map(|descriptor| Comparator {
            name: descriptor.name.to_owned(),
            upstream: descriptor.upstream.to_owned(),
            runtime: descriptor.runtime.to_owned(),
            status: ComparatorStatus::Unavailable {
                reason: UNAVAILABLE_REASON.to_owned(),
            },
        })
        .collect()
}

/// Why a comparator entry cannot stand, if it cannot: an `Executed` entry
/// must name its adapter version and dataset digest and carry metrics, and an
/// `Unavailable` entry must say why.
pub fn defect(comparator: &Comparator) -> Option<String> {
    let status = &comparator.status;
    let is_unbound = if let ComparatorStatus::Executed {
        adapter_version,
        dataset_digest,
        metrics,
    } = status
    {
        adapter_version.is_empty() || dataset_digest.is_empty() || metrics.is_empty()
    } else if let ComparatorStatus::Unavailable { reason } = status {
        reason.is_empty()
    } else {
        false
    };
    is_unbound.then(|| format!("{}: {UNBOUND_STATUS}", comparator.name))
}

/// Why a comparator status cannot stand.
const UNBOUND_STATUS: &str = "an executed comparator needs an adapter version, a dataset digest \
     and metrics, and an unavailable one needs a reason";
