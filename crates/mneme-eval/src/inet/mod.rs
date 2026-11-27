//! Opt-in measurement of Noble's bounded revision-3 I64 interaction net.
//!
//! Issue #5 asks whether Mneme should adopt an interaction-net backend for a
//! small pure scoring function. This module answers it with measurements only:
//! it runs one frozen synthetic score, `7*x + 3*y`, through direct Rust, Noble's
//! packed graph evaluator and Noble's net reducer on identical rows, checks
//! every result against an independent modulo-2^64 oracle, and reports the
//! costs and failures. Noble runs as a separate pinned process. No recall,
//! ranking or memory operation calls this module; the adoption decision is
//! recorded in `docs/benchmarks.md`. [`consumer`] is the consumer side of
//! Lattice's opt-in pure-net worker profile: it binds a request to Mneme's
//! snapshot, schema, authorization and erasure state and refuses a returned
//! result once any of them is superseded.

mod check;
mod clock;
pub mod consumer;
pub mod counterfactual;
mod measure;
mod noble;
mod process;
#[cfg(test)]
mod tests;

pub use measure::{
    ArmSummary, ControlResult, FailureSample, GraphExtraction, MeasurementReport,
    MeasurementSample, WorkloadReport,
};

/// Noble source revision the measured executable is built from.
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
/// Request schema version.
pub const SCHEMA_VERSION: u32 = 1;
/// The frozen synthetic score source: `7*x + 3*y` on Noble's operand stack.
const SCORE_SOURCE: &str = "swap 7 * swap 3 * +\n";
/// The score's weight on its first feature.
const X_WEIGHT: i128 = 7;
/// The score's weight on its second feature.
const Y_WEIGHT: i128 = 3;

/// Complete or terminal non-success state of one attempt.
#[derive(Clone, Copy, Debug, serde::Deserialize, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    /// Every requested result was read back and checked.
    Complete,
    /// The executable or a required host resource is unavailable.
    Unavailable,
    /// The host or Noble refused the input before computing.
    Refused,
    /// The operation is outside the admitted profile.
    Unsupported,
    /// A Noble or host work limit was reached.
    Exhausted,
    /// The process exceeded its deadline.
    Timeout,
    /// The caller cancelled the process.
    Cancelled,
    /// Output, artifact identity or a net invariant was invalid.
    Invalid,
    /// Process termination could not be classified.
    Unknown,
}

/// The versioned measurement request: the frozen program, the pinned Noble
/// executable, the score's feature domain and the declared limits.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    /// Request format discriminator.
    pub format: String,
    /// Request schema version.
    pub version: u32,
    /// Human-auditable label; identity uses the complete serialized request.
    pub request_id: String,
    /// Fixed source and checked-graph identity.
    pub program: ProgramBinding,
    /// Executable, contract revisions and toolchain identity.
    pub backend: BackendBinding,
    /// Inclusive feature domain of the synthetic score.
    pub score_domain: ScoreDomain,
    /// Declared admission, process and output caps.
    pub limits: Limits,
}

/// Program, source and graph bytes bound to one fixed numeric profile.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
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
    /// Host-owned stable program name.
    pub program_revision: String,
}

/// Noble executable and source/toolchain identities.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BackendBinding {
    /// Exact Noble source revision.
    pub noble_source_revision: String,
    /// SHA-256 of the built executable.
    pub binary_sha256: String,
    /// Noble's net contract revision.
    pub net_contract_revision: String,
    /// Noble lowering revision.
    pub lowering_revision: String,
    /// Noble rewrite-rule revision.
    pub rule_revision: String,
    /// Noble arena representation revision.
    pub representation_revision: String,
    /// Toolchain the executable was built with.
    pub toolchain: String,
    /// Canonical path of the executable, run in place.
    pub build_artifact_path: String,
}

/// The frozen score's safe feature domain: features outside it are refused,
/// never clamped, so the score cannot wrap.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScoreDomain {
    /// Stable policy identifier.
    pub revision: String,
    /// Inclusive feature lower bound.
    pub minimum_feature: i64,
    /// Inclusive feature upper bound.
    pub maximum_feature: i64,
}

/// Checked resource caps; process RSS is reported as unavailable.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Limits {
    /// Maximum rows in one workload.
    pub maximum_rows: usize,
    /// Maximum source bytes admitted by the host.
    pub maximum_source_bytes: usize,
    /// Maximum checked graph bytes.
    pub maximum_graph_bytes: usize,
    /// Maximum vector-file bytes.
    pub maximum_input_bytes: usize,
    /// Maximum captured stdout or stderr bytes per process.
    pub maximum_output_bytes: usize,
    /// Maximum process wall time in milliseconds.
    pub timeout_millis: u64,
    /// Noble's maximum interaction fuel per row.
    pub interaction_fuel: u64,
    /// Maximum executable bytes read for identity verification.
    pub maximum_binary_bytes: usize,
}

/// Measure first and repeated costs of every arm on identical synthetic rows,
/// with full-width controls and failure probes.
pub fn measure(
    request: &Request,
    request_directory: &std::path::Path,
    noble_binary: &std::path::Path,
    repetitions: u32,
) -> Result<MeasurementReport, String> {
    measure::run(request, request_directory, noble_binary, repetitions)
}

/// Load a strictly versioned request document from a local fixture path.
pub fn load_request(path: &std::path::Path) -> Result<Request, String> {
    check::load_request(path)
}

/// Independent oracle for the frozen score: exact `7*x + 3*y` within the
/// safe domain, computed in `i128`, refusing features outside it.
pub fn score_oracle(x: i64, y: i64, domain: &ScoreDomain) -> Result<i64, String> {
    let is_inside =
        |feature: i64| (domain.minimum_feature..=domain.maximum_feature).contains(&feature);
    if !(is_inside(x) && is_inside(y)) {
        return Err(
            "feature is outside the score's safe domain; values are never clamped".to_owned(),
        );
    }
    i64::try_from(i128::from(x) * X_WEIGHT + i128::from(y) * Y_WEIGHT)
        .map_err(|_| "the score is outside I64".to_owned())
}

/// Independent modulo-2^64 oracle for arbitrary signed I64 operands: the sum,
/// difference and product computed exactly in `i128`, then reduced.
pub fn wrapping_oracle(x: i64, y: i64) -> (i64, i64, i64) {
    (
        low_bits(i128::from(x) + i128::from(y)),
        low_bits(i128::from(x) - i128::from(y)),
        low_bits(i128::from(x) * i128::from(y)),
    )
}

/// The low 64 bits of `value` read as a two's-complement I64, which is
/// `value` modulo 2^64.
fn low_bits(value: i128) -> i64 {
    let bytes = value.to_le_bytes();
    let mut low = [0_u8; std::mem::size_of::<i64>()];
    low.copy_from_slice(&bytes[..std::mem::size_of::<i64>()]);
    i64::from_le_bytes(low)
}
