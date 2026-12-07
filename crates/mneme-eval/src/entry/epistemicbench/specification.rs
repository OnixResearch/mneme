//! The deterministic specification a report is produced under: the suite,
//! the roster version, the dimensions and tiers, the corpus and the harness.
//! Its canonical JSON is what `spec_digest` binds, so a change to the
//! benchmark's sources, its lockfile or its corpus changes the digest.

/// The harness that produced a report: this crate's version, the BLAKE3
/// digest of the benchmark's own source files and of the dependency lockfile.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessIdentity {
    pub crate_version: String,
    /// `blake3:` digest of the `epistemicbench` sources and the command.
    pub source_digest: String,
    /// `blake3:` digest of the workspace `Cargo.lock`.
    pub lock_digest: String,
}

/// The synthetic scaling corpus: its generator and the digest of every note
/// the specified tiers generate.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusIdentity {
    pub generator: String,
    pub manifest_digest: String,
}

/// The deterministic specification the report was produced under.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuiteSpec {
    /// What this suite is, and is not.
    pub suite: String,
    /// The version of the required-check roster the report is checked against.
    pub roster_version: String,
    /// The five epistemic dimensions, in run order.
    pub dimensions: Vec<String>,
    /// The scaling tiers, in notes per tier.
    pub tiers: Vec<u64>,
    /// The seed of the synthetic scaling corpus.
    pub seed: u64,
    /// Warm lexical recall probes requested per tier.
    pub recall_queries: u64,
    /// Support retractions requested per tier.
    pub retractions: u64,
    /// The engine revision the build pins.
    pub engine: String,
    pub harness: HarnessIdentity,
    pub corpus: CorpusIdentity,
    /// Benchmark axes this report did not execute.
    pub unexecuted_axes: Vec<String>,
}
