//! Explicit, synthetic-only consumer for Noble's bounded revision-3 I64 net.
//!
//! The adapter never selects candidates or changes evidence. A caller supplies
//! a versioned input image and a current-authority checker; every result is
//! bound to the exact checked graph, Noble executable, rule profile and rows.

mod benchmark;
mod check;
mod process;
#[cfg(test)]
mod tests;

pub use benchmark::{
    ArmSummary, ControlResult, FailureSample, MeasurementReport, MeasurementSample, WorkloadReport,
};

use serde::{Deserialize, Serialize};

/// Stable source revision used by the consumer fixture.
pub const NOBLE_SOURCE_REVISION: &str = "62bc01091fea653e2f9e6df7572e7989944c71c6";
/// Revision-3 graph-to-net contract selected by Noble.
pub const NET_CONTRACT_REVISION: &str = "ngraph-net-i64/3";
/// Noble's canonical graph-to-net lowering revision.
pub const LOWERING_REVISION: &str = "ngraph-net-i64-lowering/0";
/// Noble's revision-3 arithmetic/fanout/erasure rules.
pub const RULE_REVISION: &str = "noble-net-i64-rules/3";
/// Noble's bounded arena representation used by the selected runner.
pub const REPRESENTATION_REVISION: &str = "noble-net-arena/1";
/// Request document format.
pub const REQUEST_FORMAT: &str = "mneme.inet-request";
/// Request/result schema version.
pub const SCHEMA_VERSION: u32 = 1;
/// The frozen synthetic score source.
pub const SCORE_SOURCE: &str = "swap 7 * swap 3 * +\n";

/// Complete or terminal non-success state of one attempted invocation.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Every requested result was checked and released.
    Complete,
    /// The configured binary or required runtime is unavailable.
    Unavailable,
    /// The host rejected the request or a current-authority check failed.
    Refused,
    /// Noble rejected an operation outside the admitted profile.
    Unsupported,
    /// A Noble or host work limit was reached.
    Exhausted,
    /// The external process exceeded its deadline.
    Timeout,
    /// The caller cancelled the external process.
    Cancelled,
    /// Output, artifact identity, or complete readback was invalid.
    Invalid,
    /// Process termination could not be classified safely.
    Unknown,
}

/// Versioned request binding one ordered batch to its authority context.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    /// Request format discriminator.
    pub format: String,
    /// Request schema version.
    pub version: u32,
    /// Human-auditable request label; identity uses the complete serialized request.
    pub request_id: String,
    /// Fixed source and checked-graph identity.
    pub program: ProgramBinding,
    /// Snapshot, scope and current barrier generations.
    pub snapshot: SnapshotBinding,
    /// Candidate rows in exact Noble vector-file order.
    pub candidates: Vec<CandidateInput>,
    /// Backend executable, contract revisions and toolchain identity.
    pub backend: BackendBinding,
    /// Host scoring and tie-break policy.
    pub ranking: RankingPolicy,
    /// Host-reported candidate-retrieval coverage; passed through unchanged.
    pub retrieval_coverage: String,
    /// Declared admission, process and output caps.
    pub limits: Limits,
    /// Caller-selected top-k; ordering remains host-owned.
    pub top_k: usize,
    /// Whether a complete Rust rescore is allowed for execution failures.
    pub allow_rust_fallback: bool,
}

/// Program, source and graph bytes bound to one fixed numeric profile.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProgramBinding {
    /// Fixed profile identifier.
    pub profile: String,
    /// Program source file, relative to the request file.
    pub source_file: String,
    /// SHA-256 of the exact source bytes.
    pub source_sha256: String,
    /// Graph file, relative to the request file.
    pub graph_file: String,
    /// SHA-256 of the exact canonical graph bytes.
    pub graph_sha256: String,
    /// Noble's BLAKE3 graph identity from the checked extraction report.
    pub graph_id_blake3: String,
    /// Program identity is a host-owned stable profile name.
    pub program_revision: String,
}

/// Snapshot metadata supplied by the authorized host before computation.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotBinding {
    /// Host snapshot identity.
    pub snapshot_id: String,
    /// Immutable committed workspace revision.
    pub revision: String,
    /// Authorized scope for every row.
    pub scope: String,
    /// Principal whose access is rechecked before release.
    pub principal: String,
    /// Schema/projection identity used to derive these features.
    pub projection_revision: String,
    /// Host feature policy identity.
    pub feature_policy_revision: String,
    /// Host ranking policy identity.
    pub ranking_policy_revision: String,
    /// Current authorization generation.
    pub access_generation: u64,
    /// Current eligibility/retraction generation.
    pub eligibility_generation: u64,
    /// Current erasure/forget barrier generation.
    pub barrier_generation: u64,
}

/// One host-selected candidate and its source/evidence mapping.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidateInput {
    /// Stable host candidate identity.
    pub candidate_id: String,
    /// Exact source revision identities used by host feature extraction.
    pub source_revision_ids: Vec<String>,
    /// Existing support identities; computation never creates support.
    pub support_ids: Vec<String>,
    /// Snapshot revision this candidate was selected from.
    pub snapshot_revision: String,
    /// Scope this candidate was selected from.
    pub scope: String,
    /// Ordered input row index supplied to Noble.
    pub input_index: usize,
    /// Ordered output index mapped back to this candidate.
    pub output_index: usize,
    /// First precomputed integer feature.
    pub x: i64,
    /// Second precomputed integer feature.
    pub y: i64,
}

/// Noble executable and source/toolchain identities.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendBinding {
    /// Exact immutable Noble source revision.
    pub noble_source_revision: String,
    /// Expected SHA-256 of the built CLI executable.
    pub binary_sha256: String,
    /// Noble's exact net contract revision.
    pub net_contract_revision: String,
    /// Noble lowering revision.
    pub lowering_revision: String,
    /// Noble rewrite-rule revision.
    pub rule_revision: String,
    /// Noble arena representation revision.
    pub representation_revision: String,
    /// Exact Rust toolchain descriptor recorded at build time.
    pub toolchain: String,
    /// Exact canonical executable path reported by the pinned build.
    pub build_artifact_path: String,
}

/// Frozen safe-rank scoring semantics.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RankingPolicy {
    /// Stable policy identifier.
    pub revision: String,
    /// Inclusive feature lower bound.
    pub minimum_feature: i64,
    /// Inclusive feature upper bound.
    pub maximum_feature: i64,
    /// Stable tie-break name.
    pub tie_break: String,
}

/// Checked resource caps; process RSS is reported as unavailable.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    /// Maximum ordered candidate rows.
    pub maximum_rows: usize,
    /// Maximum source bytes admitted by the host.
    pub maximum_source_bytes: usize,
    /// Maximum checked graph bytes.
    pub maximum_graph_bytes: usize,
    /// Maximum vector-file bytes.
    pub maximum_input_bytes: usize,
    /// Maximum captured stdout or stderr bytes per process.
    pub maximum_output_bytes: usize,
    /// Maximum external process wall time in milliseconds.
    pub timeout_millis: u64,
    /// Noble's maximum interaction fuel per row.
    pub interaction_fuel: u64,
    /// Maximum executable bytes read for identity verification.
    pub maximum_binary_bytes: usize,
}

/// Host result for one candidate; support and evidence remain unchanged.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScoredCandidate {
    /// Stable host candidate identity.
    pub candidate_id: String,
    /// Source revisions and existing support ancestry.
    pub source_revision_ids: Vec<String>,
    /// Existing support identities; no support count is created.
    pub support_ids: Vec<String>,
    /// Input and output mapping.
    pub input_index: usize,
    /// Input and output mapping.
    pub output_index: usize,
    /// Exact score returned by the backend.
    pub score: i64,
    /// Host-assigned one-based rank.
    pub rank: usize,
    /// Request-bound deterministic lowering/input identity, not net bytes.
    pub net_invocation_identity: Option<String>,
}

/// Complete run report, without source bytes or input feature values.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Report {
    /// Result format discriminator.
    pub format: String,
    /// Result schema version.
    pub version: u32,
    /// SHA-256 binding the complete versioned request.
    pub request_sha256: String,
    /// Request label.
    pub request_id: String,
    /// Terminal outcome.
    pub outcome: Outcome,
    /// Failed or successful net attempt when a fallback is used.
    pub net_outcome: Option<Outcome>,
    /// Backend that produced the released values.
    pub actual_backend: Option<String>,
    /// Noble source/binary/toolchain identities observed for the attempt.
    pub noble_source_revision: String,
    /// SHA-256 of the binary actually checked by the adapter.
    pub noble_binary_sha256: String,
    /// Host-reported current authority check class.
    pub authority_check: String,
    /// Exact checked graph identities.
    pub graph_sha256: String,
    /// Noble graph identity.
    pub graph_id_blake3: String,
    /// Selected backend profile and rule revisions.
    pub net_contract_revision: String,
    /// Selected rewrite-rule revision.
    pub rule_revision: String,
    /// Retrieval coverage is passed through unchanged.
    pub retrieval_coverage: String,
    /// Complete results in host-selected ranking order.
    pub results: Vec<ScoredCandidate>,
    /// Per-row net accounting, when Noble returned complete rows.
    pub interactions: Vec<u64>,
    /// Measured total elapsed microseconds for the executed request.
    pub elapsed_micros: u64,
    /// SHA-256 over diagnostic bytes; raw diagnostics may contain protected data.
    pub failure_detail_sha256: Option<String>,
    /// Process exit code when observed.
    pub process_exit_code: Option<i32>,
    /// Explicitly unavailable host-level accounting.
    pub unavailable_metrics: Vec<String>,
}

/// Host callback that rereads authorization, revision and barrier generations.
pub trait SnapshotAuthority {
    /// Return the current binding or refuse when access/eligibility is unknown.
    fn current(&self, expected: &SnapshotBinding) -> Result<SnapshotBinding, String>;
}

/// Run the opt-in net request and release only a complete, current result.
pub fn execute(
    request: &Request,
    request_directory: &std::path::Path,
    noble_binary: &std::path::Path,
    authority: &dyn SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Report {
    benchmark::execute(
        request,
        request_directory,
        noble_binary,
        authority,
        cancelled,
    )
}

/// Compare first and repeated fresh-process costs on identical synthetic rows.
pub fn measure(
    request: &Request,
    request_directory: &std::path::Path,
    noble_binary: &std::path::Path,
    repetitions: usize,
) -> Result<MeasurementReport, String> {
    benchmark::measure(request, request_directory, noble_binary, repetitions)
}

/// Load a strictly versioned request document from a local fixture path.
pub fn load_request(path: &std::path::Path) -> Result<Request, String> {
    check::load_request(path)
}

/// Compute one safe ranking score with checked, non-wrapping intermediate math.
pub fn ranking_score(x: i64, y: i64, policy: &RankingPolicy) -> Result<i64, String> {
    check::ranking_score(x, y, policy)
}

/// Independent modulo-2^64 control oracle for arbitrary signed I64 operands.
pub fn wrapping_oracle(x: i64, y: i64) -> (i64, i64, i64) {
    (
        modulo_i64(i128::from(x) + i128::from(y)),
        modulo_i64(i128::from(x) - i128::from(y)),
        modulo_i64(i128::from(x) * i128::from(y)),
    )
}

fn modulo_i64(value: i128) -> i64 {
    let modulus = 1i128 << 64;
    let residue = value.rem_euclid(modulus);
    if residue > i128::from(i64::MAX) {
        (residue - modulus) as i64
    } else {
        residue as i64
    }
}
