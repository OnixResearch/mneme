//! The external comparator and baseline registry.
//!
//! Each entry names an external memory system, or a retrieval baseline, the
//! suite would run the same dimensions against. This build links no adapter
//! for any of them and starts no external runtime, so every entry is
//! [`ComparatorStatus::Unavailable`] with the reason. An entry may only be
//! reported [`ComparatorStatus::Executed`] with immutable adapter and
//! runtime pins (`name@MAJOR.MINOR.PATCH` or `name@<full commit>`, never a
//! range or a moving label), a `blake3:` or `sha256:` digest of the dataset
//! it ran on, uniquely named metrics in [`METRIC_UNITS`], and the receipt
//! digest [`receipt_digest`] computes over the comparator, both pins, the
//! dataset digest and the metrics. The report verifier refuses an
//! `Executed` entry that lacks any of them, a receipt that is the report's
//! own digest, and an executed comparator the report still lists among its
//! unexecuted axes.

mod memo;
mod memphis;
mod memt;

pub use memo::{
    INTERROGATION_STAGE_COUNT, InterrogationStage, MEMO_ADAPTER_ID, MEMO_DESCRIPTOR_INDEX,
    MEMO_RUNTIME_ID, MeMoConfig, MeMoInterrogationProbe, MeMoMemoryRecord, MeMoProtocolTrace,
    MeMoReflectionAdapter, MeMoReflectionNote, REFLECTION_STEP_COUNT, ReflectionStep,
};
pub use memphis::{
    MEMPHIS_ADAPTER_ID, MEMPHIS_DESCRIPTOR_INDEX, MEMPHIS_RUNTIME_ID, MemphisConfig,
    MemphisMemoryItem, MemphisSeedPack, MemphisSeedingAdapter, MemphisTaskProbe,
};
pub use memt::{
    MEMT_ADAPTER_ID, MEMT_DESCRIPTOR_INDEX, MEMT_RUNTIME_ID, MemTAssertionRevision,
    MemTComparatorAdapter, MemTConfig, MemTEvolutionProbe, MemTOperation,
};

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
pub const DESCRIPTORS: [Descriptor; 9] = [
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
    Descriptor {
        name: "MemT-1.0",
        upstream: "local comparator: MemT-1.0 memory-native evolution over retained assertions and revisions",
        runtime: "external memory-native evolution harness or in-crate MemT-1.0 comparator adapter",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "Memphis",
        upstream: "local comparator: Memphis compact provenance-bounded task-seeding handoff",
        runtime: "external task-seeding harness or in-crate Memphis comparator adapter",
        reason: NO_ADAPTER,
    },
    Descriptor {
        name: "MIT MeMo",
        upstream: "local comparator: MIT MeMo 5-step reflection synthesis and 3-stage multi-turn interrogation",
        runtime: "external reflection-interrogation harness or in-crate MIT MeMo comparator adapter",
        reason: NO_ADAPTER,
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

/// The units a comparator metric may be reported in.
pub const METRIC_UNITS: [&str; 6] = [
    "per_mille",
    "count",
    "nanoseconds",
    "bytes",
    "tokens",
    "operations_per_second",
];

/// Whether `text` is an immutable pin `name@version`: a package name of
/// ASCII letters, digits, `-`, `_`, `.` and `/`, and either one exact release
/// (`name@1.2.3`) or a full commit identity (`name@<40 or 64 hex digits>`).
/// Ranges (`^`, `>=`, `~`), wildcards and moving labels (`latest`, `main`)
/// are refused.
fn is_pinned(text: &str) -> bool {
    let Some((name, version)) = text.split_once('@') else {
        return false;
    };
    let is_name = !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/'));
    let is_version =
        super::specification::is_release(version) || super::specification::is_commit(version);
    is_name && is_version
}

/// Whether `text` is `blake3:` or `sha256:` followed by 64 lower-case hex digits.
pub fn is_digest(text: &str) -> bool {
    let is_sha256 = text
        .strip_prefix("sha256:")
        .is_some_and(super::specification::is_hex_digest);
    super::specification::is_blake3_digest(text) || is_sha256
}

/// Whether `name` is a metric contract name: lower-case ASCII letters,
/// digits and `_`, starting with a letter, with no surrounding whitespace.
fn is_metric_name(name: &str) -> bool {
    let is_letter_first = name
        .bytes()
        .next()
        .is_some_and(|byte| byte.is_ascii_lowercase());
    is_letter_first
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// Why the metrics of an executed comparator cannot stand, if they cannot.
fn metric_defect(metrics: &[ComparatorMetric]) -> Option<&'static str> {
    let names: std::collections::BTreeSet<&str> =
        metrics.iter().map(|metric| metric.name.as_str()).collect();
    let is_unnamed = metrics.iter().any(|metric| !is_metric_name(&metric.name));
    let is_unregistered = metrics
        .iter()
        .any(|metric| !METRIC_UNITS.contains(&metric.unit.as_str()));
    if metrics.is_empty() {
        Some("an executed comparator must report metrics")
    } else if is_unnamed {
        Some("every metric needs a contract name of lower-case letters, digits and _")
    } else if is_unregistered {
        Some("every metric needs a registered unit")
    } else if names.len() != metrics.len() {
        Some("metric names must be unique")
    } else {
        None
    }
}

/// What an execution receipt binds: the comparator, the adapter and the
/// runtime that ran, the dataset it ran on and every metric it produced.
#[derive(serde::Serialize)]
struct ReceiptBinding<'a> {
    comparator: &'a str,
    adapter_version: &'a str,
    runtime_version: &'a str,
    dataset_digest: &'a str,
    metrics: &'a [ComparatorMetric],
}

/// The `blake3:` digest of the canonical JSON of what `comparator`'s
/// execution binds; an `Executed` status must carry exactly this receipt
/// digest. `None` for a status that did not execute and for an empty
/// comparator name, which no receipt can bind.
pub fn receipt_digest(comparator: &str, status: &ComparatorStatus) -> Option<String> {
    let ComparatorStatus::Executed {
        adapter_version,
        runtime_version,
        dataset_digest,
        metrics,
        receipt_digest: _,
    } = status
    else {
        return None;
    };
    if comparator.is_empty() {
        return None;
    }
    let binding = ReceiptBinding {
        comparator,
        adapter_version,
        runtime_version,
        dataset_digest,
        metrics,
    };
    let bytes = serde_json::to_vec(&binding).ok()?;
    debug_assert!(bytes.starts_with(b"{"), "the binding is one JSON object");
    debug_assert!(
        bytes.ends_with(b"}"),
        "the binding is one closed JSON object"
    );
    Some(format!("blake3:{}", blake3::hash(&bytes).to_hex()))
}

/// Report why a comparator entry cannot stand, if it cannot, into
/// `diagnostics`, rendered within its budget; whether a defect was reported.
/// An entry must match its registered descriptor, its name first: an entry
/// under another name is refused by name alone, before any of its untrusted
/// fields is bound into a receipt. An `Executed` entry must carry immutable
/// adapter and runtime pins, a valid dataset digest, registered metrics and
/// the receipt digest that binds them; an `Unavailable` entry must say why.
pub fn defect(
    comparator: &Comparator,
    descriptor: &Descriptor,
    diagnostics: &mut super::shape::Diagnostics,
) -> bool {
    let name = &comparator.name;
    if *name != descriptor.name {
        diagnostics.push(format_args!(
            "{}: expected comparator {}",
            name.escape_debug(),
            descriptor.name
        ));
        return true;
    }
    debug_assert_eq!(*name, descriptor.name, "the entry is the registered one");
    debug_assert!(
        !descriptor.name.is_empty(),
        "a registered comparator is named"
    );
    if comparator.upstream != descriptor.upstream || comparator.runtime != descriptor.runtime {
        diagnostics.push(format_args!(
            "{name}: does not match its registered descriptor"
        ));
        return true;
    }
    let problem = if let ComparatorStatus::Unavailable { reason } = &comparator.status {
        reason
            .trim()
            .is_empty()
            .then_some("an unavailable comparator needs a reason")
    } else {
        executed_defect(comparator)
    };
    if let Some(problem) = problem {
        diagnostics.push(format_args!("{name}: {problem}"));
    }
    problem.is_some()
}

/// Why an `Executed` status cannot stand, if it cannot.
fn executed_defect(comparator: &Comparator) -> Option<&'static str> {
    let ComparatorStatus::Executed {
        adapter_version,
        runtime_version,
        dataset_digest,
        metrics,
        receipt_digest: receipt,
    } = &comparator.status
    else {
        return None;
    };
    let is_pinned_run = is_pinned(adapter_version) && is_pinned(runtime_version);
    let is_bound = is_digest(dataset_digest) && is_digest(receipt);
    let expected = receipt_digest(&comparator.name, &comparator.status);
    debug_assert!(
        matches!(comparator.status, ComparatorStatus::Executed { .. }),
        "only an executed status is checked here"
    );
    debug_assert!(!METRIC_UNITS.is_empty(), "metric units are registered");
    let unpinned = (!is_pinned_run).then_some(UNPINNED);
    unpinned
        .or_else(|| (!is_bound).then_some(UNBOUND))
        .or_else(|| metric_defect(metrics))
        .or_else(|| (expected.as_ref() != Some(receipt)).then_some(UNRECEIPTED))
}

/// Why an executed comparator without immutable pins cannot stand.
const UNPINNED: &str = "an executed comparator needs immutable adapter and runtime pins: \
     name@MAJOR.MINOR.PATCH or name@<full commit>, never a range or a moving label";

/// Why an executed comparator without digests cannot stand.
const UNBOUND: &str = "an executed comparator needs blake3: or sha256: dataset and receipt digests";

/// Why an executed comparator whose receipt does not bind its run cannot stand.
const UNRECEIPTED: &str = "the receipt digest does not bind this comparator, its adapter and \
     runtime pins, its dataset digest and its metrics";

/// Index of the registered `"PageIndex"` entry in [`DESCRIPTORS`].
pub const PAGEINDEX_DESCRIPTOR_INDEX: usize = 4;
/// Immutable adapter name for the in-crate PageIndex tree-navigation comparator (`#68`).
pub const PAGEINDEX_TREENAV_ADAPTER_ID: &str = "mneme-pageindex-treenav";
/// Immutable runtime name for the in-crate `mneme-recall::treenav` engine (`#68`).
pub const PAGEINDEX_TREENAV_RUNTIME_ID: &str = "mneme-recall-treenav";

/// One Markdown or AsciiDoc document evaluated by [`PageIndexTreeNavAdapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNavDocument {
    pub title: String,
    pub source: String,
    pub format: mneme_recall::treenav::OutlineFormat,
}

/// One recall probe evaluated by [`PageIndexTreeNavAdapter`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeNavProbe {
    pub query: String,
    pub expected_section_title: String,
}

/// Registered deterministic PageIndex tree-navigation comparator adapter (`#68`),
/// backed by [`mneme_recall::treenav`] with immutable adapter/runtime pins and
/// BLAKE3 dataset/receipt digests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageIndexTreeNavAdapter {
    config: mneme_recall::treenav::TreeNavConfig,
}

impl PageIndexTreeNavAdapter {
    /// Construct a validated PageIndex tree-navigation adapter from `config`.
    pub fn new(
        config: mneme_recall::treenav::TreeNavConfig,
    ) -> Result<Self, mneme_recall::treenav::TreeNavError> {
        config.validate()?;
        Ok(Self { config })
    }

    /// Construct a PageIndex tree-navigation adapter with default finite bounds.
    pub fn with_defaults() -> Self {
        Self {
            config: mneme_recall::treenav::TreeNavConfig::default(),
        }
    }

    /// The registered `"PageIndex"` descriptor this adapter fulfills.
    pub const fn descriptor() -> Descriptor {
        DESCRIPTORS[PAGEINDEX_DESCRIPTOR_INDEX]
    }

    /// Immutable SemVer pin for this adapter (`mneme-pageindex-treenav@MAJOR.MINOR.PATCH`).
    pub fn adapter_version() -> String {
        format!(
            "{PAGEINDEX_TREENAV_ADAPTER_ID}@{}",
            env!("CARGO_PKG_VERSION")
        )
    }

    /// Immutable engine-revision pin for `mneme-recall::treenav`.
    pub fn runtime_version() -> String {
        format!(
            "{PAGEINDEX_TREENAV_RUNTIME_ID}@{}",
            mneme_build_info::engine_rev()
        )
    }

    /// Execute bounded hierarchical tree-navigation recall across `documents`
    /// for every probe in `probes` and return a receipt-bound [`Comparator`]
    /// entry matching [`Self::descriptor`].
    pub fn evaluate(
        &self,
        documents: &[TreeNavDocument],
        probes: &[TreeNavProbe],
    ) -> Result<Comparator, mneme_recall::treenav::TreeNavError> {
        self.config.validate()?;
        let start = super::now();
        let trees = parse_treenav_documents(documents)?;
        let tally = run_treenav_probes(&trees, probes, self.config)?;
        let elapsed_ns = super::nanos_since(start);
        let descriptor = Self::descriptor();
        let dataset_digest = treenav_dataset_digest(documents, probes)?;
        let metrics = treenav_metrics(tally, elapsed_ns);
        let mut status = ComparatorStatus::Executed {
            adapter_version: Self::adapter_version(),
            runtime_version: Self::runtime_version(),
            dataset_digest,
            metrics,
            receipt_digest: String::new(),
        };
        let bound = receipt_digest(descriptor.name, &status).unwrap_or_default();
        if let ComparatorStatus::Executed { receipt_digest, .. } = &mut status {
            *receipt_digest = bound;
        }
        Ok(Comparator {
            name: descriptor.name.to_owned(),
            upstream: descriptor.upstream.to_owned(),
            runtime: descriptor.runtime.to_owned(),
            status,
        })
    }
}

struct TreeNavTally {
    probes: u64,
    hits: u64,
    nodes_visited: u64,
}

fn parse_treenav_documents(
    documents: &[TreeNavDocument],
) -> Result<Vec<mneme_recall::treenav::OutlineTree>, mneme_recall::treenav::TreeNavError> {
    let mut trees = Vec::with_capacity(documents.len());
    for doc in documents {
        trees.push(mneme_recall::treenav::OutlineTree::parse(
            doc.title.clone(),
            &doc.source,
            doc.format,
        )?);
    }
    Ok(trees)
}

fn run_treenav_probes(
    trees: &[mneme_recall::treenav::OutlineTree],
    probes: &[TreeNavProbe],
    config: mneme_recall::treenav::TreeNavConfig,
) -> Result<TreeNavTally, mneme_recall::treenav::TreeNavError> {
    let mut hits = 0_u64;
    let mut nodes_visited = 0_u64;
    for probe in probes {
        let mut matched = false;
        for tree in trees {
            let result = mneme_recall::treenav::navigate_outline_tree(tree, &probe.query, config)?;
            nodes_visited = nodes_visited.saturating_add(result.nodes_visited);
            if result.hits.iter().any(|hit| {
                hit.title
                    .eq_ignore_ascii_case(probe.expected_section_title.trim())
            }) {
                matched = true;
            }
        }
        if matched {
            hits = hits.saturating_add(1);
        }
    }
    let probe_count = u64::try_from(probes.len()).map_err(|_| {
        mneme_recall::treenav::TreeNavError::InvalidConfig(
            "probe count exceeds u64 range".to_owned(),
        )
    })?;
    Ok(TreeNavTally {
        probes: probe_count,
        hits,
        nodes_visited,
    })
}

fn treenav_metrics(tally: TreeNavTally, elapsed_ns: u64) -> Vec<ComparatorMetric> {
    let recall_per_mille = tally
        .hits
        .saturating_mul(1_000)
        .checked_div(tally.probes)
        .unwrap_or(0);
    vec![
        ComparatorMetric {
            name: "recall_at_k".to_owned(),
            unit: "per_mille".to_owned(),
            value: recall_per_mille,
        },
        ComparatorMetric {
            name: "probes_evaluated".to_owned(),
            unit: "count".to_owned(),
            value: tally.probes,
        },
        ComparatorMetric {
            name: "hits_found".to_owned(),
            unit: "count".to_owned(),
            value: tally.hits,
        },
        ComparatorMetric {
            name: "nodes_visited".to_owned(),
            unit: "count".to_owned(),
            value: tally.nodes_visited,
        },
        ComparatorMetric {
            name: "elapsed_ns".to_owned(),
            unit: "nanoseconds".to_owned(),
            value: elapsed_ns,
        },
    ]
}

fn treenav_dataset_digest(
    documents: &[TreeNavDocument],
    probes: &[TreeNavProbe],
) -> Result<String, mneme_recall::treenav::TreeNavError> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mneme-eval.pageindex-treenav-dataset.v1\0");
    let doc_count = usize_to_u64(documents.len())?;
    hasher.update(&doc_count.to_le_bytes());
    for doc in documents {
        hash_field(&mut hasher, &doc.title)?;
        hash_field(&mut hasher, outline_format_name(doc.format))?;
        hash_field(&mut hasher, &doc.source)?;
    }
    let probe_count = usize_to_u64(probes.len())?;
    hasher.update(&probe_count.to_le_bytes());
    for probe in probes {
        hash_field(&mut hasher, &probe.query)?;
        hash_field(&mut hasher, &probe.expected_section_title)?;
    }
    Ok(format!("blake3:{}", hasher.finalize().to_hex()))
}

fn hash_field(
    hasher: &mut blake3::Hasher,
    text: &str,
) -> Result<(), mneme_recall::treenav::TreeNavError> {
    let len = usize_to_u64(text.len())?;
    hasher.update(&len.to_le_bytes());
    hasher.update(text.as_bytes());
    Ok(())
}

fn usize_to_u64(value: usize) -> Result<u64, mneme_recall::treenav::TreeNavError> {
    u64::try_from(value).map_err(|_| {
        mneme_recall::treenav::TreeNavError::InvalidConfig(
            "dataset length exceeds u64 range".to_owned(),
        )
    })
}

/// Failure returned when a deterministic comparator adapter refuses invalid
/// configuration, over-budget input, or cross-scope leakage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComparatorAdapterError {
    InvalidConfig(String),
    BudgetExceeded(String),
    ScopeViolation(String),
}

impl std::fmt::Display for ComparatorAdapterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidConfig(message) => {
                write!(formatter, "invalid comparator config: {message}")
            }
            Self::BudgetExceeded(message) => {
                write!(formatter, "comparator budget exceeded: {message}")
            }
            Self::ScopeViolation(message) => {
                write!(formatter, "comparator scope violation: {message}")
            }
        }
    }
}

impl std::error::Error for ComparatorAdapterError {}

pub(super) struct ExecutedBinding {
    pub descriptor: Descriptor,
    pub adapter_version: String,
    pub runtime_version: String,
    pub dataset_digest: String,
    pub metrics: Vec<ComparatorMetric>,
}

pub(super) struct Ratio {
    pub numerator: u64,
    pub denominator: u64,
}

pub(super) fn per_mille(ratio: Ratio) -> u64 {
    ratio
        .numerator
        .saturating_mul(1_000)
        .checked_div(ratio.denominator)
        .unwrap_or(0)
}

pub(super) fn validate_scope_label(scope: &str) -> Result<(), ComparatorAdapterError> {
    if scope.trim().is_empty() {
        return Err(ComparatorAdapterError::ScopeViolation(
            "allowed scope must not be empty".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn usize_to_adapter_u64(value: usize) -> Result<u64, ComparatorAdapterError> {
    u64::try_from(value).map_err(|_| {
        ComparatorAdapterError::InvalidConfig("dataset length exceeds u64 range".to_owned())
    })
}

pub(super) fn hash_adapter_field(
    hasher: &mut blake3::Hasher,
    text: &str,
) -> Result<(), ComparatorAdapterError> {
    let len = usize_to_adapter_u64(text.len())?;
    hasher.update(&len.to_le_bytes());
    hasher.update(text.as_bytes());
    Ok(())
}

pub(super) fn tokenize_terms(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|tok| tok.len() >= 2 || tok.bytes().all(|b| b.is_ascii_digit()))
        .filter(|tok| !tok.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

pub(super) fn overlap_with_text(
    query_terms: &std::collections::BTreeSet<String>,
    candidate_text: &str,
) -> u64 {
    let doc_terms = tokenize_terms(candidate_text);
    query_terms
        .iter()
        .filter(|term| doc_terms.contains(*term))
        .fold(0_u64, |acc, _| acc.saturating_add(1))
}

pub(super) fn build_executed_comparator(
    binding: ExecutedBinding,
) -> Result<Comparator, ComparatorAdapterError> {
    let mut status = ComparatorStatus::Executed {
        adapter_version: binding.adapter_version,
        runtime_version: binding.runtime_version,
        dataset_digest: binding.dataset_digest,
        metrics: binding.metrics,
        receipt_digest: String::new(),
    };
    let Some(bound) = receipt_digest(binding.descriptor.name, &status) else {
        return Err(ComparatorAdapterError::InvalidConfig(
            "failed to compute comparator execution receipt".to_owned(),
        ));
    };
    if let ComparatorStatus::Executed { receipt_digest, .. } = &mut status {
        *receipt_digest = bound;
    }
    debug_assert!(!binding.descriptor.name.is_empty());
    debug_assert!(matches!(status, ComparatorStatus::Executed { .. }));
    Ok(Comparator {
        name: binding.descriptor.name.to_owned(),
        upstream: binding.descriptor.upstream.to_owned(),
        runtime: binding.descriptor.runtime.to_owned(),
        status,
    })
}

const fn outline_format_name(format: mneme_recall::treenav::OutlineFormat) -> &'static str {
    match format {
        mneme_recall::treenav::OutlineFormat::Auto => "auto",
        mneme_recall::treenav::OutlineFormat::Markdown => "markdown",
        mneme_recall::treenav::OutlineFormat::AsciiDoc => "asciidoc",
    }
}

#[cfg(test)]
mod tests {
    /// The defects [`super::defect`] reports for `comparator`.
    fn defects(comparator: &super::Comparator, descriptor: &super::Descriptor) -> Vec<String> {
        let mut diagnostics = super::super::shape::Diagnostics::new();
        let is_refused = super::defect(comparator, descriptor, &mut diagnostics);
        let defects = diagnostics.into_defects();
        assert_eq!(is_refused, !defects.is_empty(), "the verdict is the report");
        defects
    }

    #[test]
    fn a_comparator_under_another_name_is_refused_by_the_shared_checker() {
        for (comparator, descriptor) in super::registry().into_iter().zip(super::DESCRIPTORS) {
            assert_eq!(
                defects(&comparator, &descriptor),
                Vec::<String>::new(),
                "{}",
                descriptor.name
            );
            let mut renamed = comparator;
            renamed.name = "Impostor".to_owned();
            let found = defects(&renamed, &descriptor);
            assert!(
                found
                    .iter()
                    .all(|defect| defect.contains("expected comparator")),
                "{} under another name",
                descriptor.name
            );
            assert_eq!(found.len(), 1, "{}: one defect", descriptor.name);
        }
    }

    #[test]
    fn exact_pins_are_immutable() {
        for pin in [
            "mem0-adapter@1.2.3",
            "mem0@0.1.29",
            "graphiti/core@2.0.0-rc.1",
            &format!("letta@{}", "c".repeat(40)),
        ] {
            assert!(super::is_pinned(pin), "{pin}");
        }
    }

    #[test]
    fn ranges_and_moving_labels_are_not_pins() {
        for pin in [
            "mem0@^0.1.29",
            "mem0@>=0.1",
            "mem0@~0.1.29",
            "mem0@latest",
            "mem0@main",
            "mem0@0.1",
            "@1.2.3",
            "mem0",
            "mem0 @1.2.3",
        ] {
            assert!(!super::is_pinned(pin), "{pin}");
        }
    }

    #[test]
    fn metric_names_and_units_must_be_registered() {
        let metric = |name: &str, unit: &str| super::ComparatorMetric {
            name: name.to_owned(),
            unit: unit.to_owned(),
            value: 1,
        };
        assert_eq!(
            super::metric_defect(&[metric("recall_at_10", "per_mille")]),
            None
        );
        for (name, unit) in [
            (" ", "per_mille"),
            ("recall_at_10", " "),
            ("recall at 10", "count"),
            ("recall_at_10", "furlongs"),
        ] {
            assert!(
                super::metric_defect(&[metric(name, unit)]).is_some(),
                "{name:?} {unit:?}"
            );
        }
    }
}
