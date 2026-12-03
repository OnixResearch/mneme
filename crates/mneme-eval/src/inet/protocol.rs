//! The versioned measurement request, its binding types, and the frozen
//! score's feature pair.
//!
//! [`Request`] and [`Outcome`] are re-exported from the parent module; the
//! remaining binding types stay beside the request they compose.

/// Request document format.
pub const REQUEST_FORMAT: &str = "mneme.inet-request";
/// Request schema version.
pub const SCHEMA_VERSION: u32 = 1;
/// The frozen synthetic score source: `7*x + 3*y` on Noble's operand stack.
pub(super) const SCORE_SOURCE: &str = "swap 7 * swap 3 * +\n";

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

/// The frozen score's two features, named so a caller cannot transpose them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScoreFeatures {
    /// The feature weighted by the score's first weight.
    pub x: i64,
    /// The feature weighted by the score's second weight.
    pub y: i64,
}

/// Load a strictly versioned request document from a local fixture path.
pub fn load_request(path: &std::path::Path) -> Result<Request, String> {
    super::check::load_request(path)
}
