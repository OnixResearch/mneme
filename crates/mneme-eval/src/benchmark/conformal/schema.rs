//! Serializable calibration records shared by Conformal Risk Control runs.
//!
//! The records are owned here so the calibration algorithm and the profile
//! wire format stay separately auditable; `conformal` re-exports every name
//! under its existing path.

use serde::{Deserialize, Serialize};

/// One scored candidate from a pre-RRF ranked mode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoredCandidate {
    pub id: String,
    /// Pre-RRF normalized score in `[0.0, 1.0]`.
    pub pre_rrf_score: f64,
    /// Context bytes this candidate would consume if packed.
    pub bytes: u64,
}

/// One labeled calibration or evaluation query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationSample {
    pub query_id: String,
    /// True for unanswerable abstention queries (e.g., LongMemEval_S `_abs`).
    pub is_abstention: bool,
    /// Gold relevant candidate identifiers (empty for abstention queries).
    pub gold_ids: std::collections::BTreeSet<String>,
    /// Ranked candidates with pre-RRF normalized scores.
    pub candidates: Vec<ScoredCandidate>,
}

/// Calibrated recall-coverage CRC summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecallCoverageCalibration {
    pub alpha: f64,
    pub lambda_hat: f64,
    pub score_threshold: f64,
    /// Number of answerable calibration samples the risk bound covers.
    #[serde(rename = "calibrationSize")]
    pub calibration_samples: u64,
    pub empirical_risk: f64,
    pub upper_risk_bound: f64,
}

/// Calibrated unanswerable-abstention CRC summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbstentionCalibration {
    pub alpha: f64,
    pub lambda_hat: f64,
    pub score_threshold: f64,
    /// Number of abstention calibration samples the risk bound covers.
    #[serde(rename = "calibrationSize")]
    pub calibration_samples: u64,
    pub empirical_risk: f64,
    pub upper_risk_bound: f64,
}

/// Metadata supplied when building a content-addressed `CalibrationProfile`.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileInputs {
    pub score_mode: String,
    pub index_version: String,
    pub dataset_digest: String,
    pub recall_alpha: f64,
    pub abstention_alpha: Option<f64>,
}

/// Content-addressed offline Conformal Risk Control profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CalibrationProfile {
    pub schema: String,
    pub profile_digest: String,
    pub score_mode: String,
    pub index_version: String,
    pub dataset_digest: String,
    pub recall_coverage: RecallCoverageCalibration,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abstention: Option<AbstentionCalibration>,
}
