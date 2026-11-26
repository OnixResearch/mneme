//! Offline Conformal Risk Control (CRC) calibrator over pre-RRF normalized scores.
//!
//! Implements finite-sample distribution-free risk control (Angelopoulos et al.,
//! ICLR 2024):
//!
//! $$\hat{\lambda} = \inf\left\{\lambda \in [0, 1] : \frac{n}{n+1}\hat{R}_n(\lambda) + \frac{B}{n+1} \le \alpha\right\}$$
//!
//! over **pre-RRF normalized scores** (never post-RRF rank reciprocals) for both:
//! 1. recall-coverage risk control (bounding expected gold miss rate $\le \alpha$), and
//! 2. unanswerable abstention risk control (bounding false-answering rate on
//!    unanswerable queries such as LongMemEval_S `_abs` $\le \alpha_{\text{abs}}$).
//!
//! Emits a content-addressed [`CalibrationProfile`] that can be passed directly
//! into `mneme_recall::Request::with_calibration` and Global-Workspace queries.
//! Statistical abstention never establishes factual absence.

use serde::{Deserialize, Serialize};

/// Schema identifier for serialized conformal calibration profiles.
pub const CALIBRATION_PROFILE_SCHEMA: &str = "mneme.conformal-calibration-profile.v1";
/// Maximum bounded per-query loss `B = 1.0`.
pub const BOUNDED_LOSS_MAX: f64 = 1.0;
/// Minimum finite epsilon nudging an abstention threshold strictly above a
/// calibration order statistic.
const THRESHOLD_STEP_EPS: f64 = 1e-12;
const SPLITMIX_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX_MUL_1: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX_MUL_2: u64 = 0x94D0_49BB_1331_11EB;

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
    pub calibration_size: u64,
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
    pub calibration_size: u64,
    pub empirical_risk: f64,
    pub upper_risk_bound: f64,
}

/// Metadata supplied when building a content-addressed [`CalibrationProfile`].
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
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub abstention: Option<AbstentionCalibration>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProfileDigestBody<'a> {
    schema: &'a str,
    score_mode: &'a str,
    index_version: &'a str,
    dataset_digest: &'a str,
    recall_coverage: &'a RecallCoverageCalibration,
    abstention: &'a Option<AbstentionCalibration>,
}

impl CalibrationProfile {
    /// Convert the recall-coverage calibration into a `mneme_recall::CalibrationConfig`.
    pub fn to_recall_config(
        &self,
        score_mode: Option<mneme_recall::Mode>,
    ) -> mneme_recall::CalibrationConfig {
        mneme_recall::CalibrationConfig {
            profile_digest: self.profile_digest.clone(),
            lambda_hat: self.recall_coverage.lambda_hat,
            alpha: self.recall_coverage.alpha,
            score_mode,
        }
    }

    /// Convert the abstention calibration (when present) into a
    /// `mneme_recall::CalibrationConfig`.
    pub fn to_abstention_recall_config(
        &self,
        score_mode: Option<mneme_recall::Mode>,
    ) -> Option<mneme_recall::CalibrationConfig> {
        self.abstention
            .as_ref()
            .map(|abs| mneme_recall::CalibrationConfig {
                profile_digest: self.profile_digest.clone(),
                lambda_hat: abs.lambda_hat,
                alpha: abs.alpha,
                score_mode,
            })
    }

    /// Recompute and verify this profile's content-addressed BLAKE3 digest.
    pub fn verify_digest(&self) -> bool {
        compute_profile_digest(
            &self.schema,
            &self.score_mode,
            &self.index_version,
            &self.dataset_digest,
            &self.recall_coverage,
            &self.abstention,
        )
        .is_ok_and(|expected| expected == self.profile_digest)
    }
}

/// Evaluation metrics for one held-out test split at a fixed score threshold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitMetrics {
    pub answerable_queries: u64,
    pub abstention_queries: u64,
    pub empirical_recall_risk: f64,
    pub empirical_abstention_risk: f64,
    pub baseline_bytes: u64,
    pub filtered_bytes: u64,
    pub byte_reduction_fraction: f64,
}

/// Summary across repeated random 50/50 calibration/test splits.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepeatedSplitReport {
    pub splits: u32,
    pub recall_alpha: f64,
    pub abstention_alpha: Option<f64>,
    pub mean_recall_test_risk: f64,
    pub max_recall_test_risk: f64,
    pub mean_abstention_test_risk: Option<f64>,
    pub mean_byte_reduction_fraction: f64,
    pub mean_threshold: f64,
}

/// Build a [`CalibrationSample`] directly from a production `mneme_recall::Response`
/// using strictly pre-RRF normalized scores.
pub fn sample_from_recall_response(
    query_id: &str,
    gold_ids: std::collections::BTreeSet<String>,
    response: &mneme_recall::Response,
    score_mode: Option<mneme_recall::Mode>,
) -> CalibrationSample {
    let is_abstention = gold_ids.is_empty();
    let candidates = response
        .candidates
        .iter()
        .map(|candidate| ScoredCandidate {
            id: candidate.id.clone(),
            pre_rrf_score: mneme_recall::pre_rrf_normalized_score(candidate, score_mode),
            bytes: candidate.text.len() as u64,
        })
        .collect();
    CalibrationSample {
        query_id: query_id.to_owned(),
        is_abstention,
        gold_ids,
        candidates,
    }
}

/// Calibrate recall-coverage CRC (`lambda_hat`) over answerable calibration samples.
pub fn calibrate_recall_coverage(
    samples: &[CalibrationSample],
    alpha: f64,
) -> Result<RecallCoverageCalibration, String> {
    validate_alpha(alpha, "recall_alpha")?;
    let answerable: Vec<&CalibrationSample> = samples
        .iter()
        .filter(|sample| !sample.is_abstention && !sample.gold_ids.is_empty())
        .collect();
    let n = u64::try_from(answerable.len())
        .map_err(|_| "calibration sample count exceeds u64".to_owned())?;
    if n == 0 {
        return Err("at least one answerable calibration sample is required".to_owned());
    }

    // Collect every exact jump point `lambda = 1.0 - score` where a gold item enters C_lambda.
    let mut grid = Vec::new();
    grid.push(0.0_f64);
    grid.push(1.0_f64);
    for sample in &answerable {
        let scores = score_lookup(sample);
        for gold_id in &sample.gold_ids {
            let s = scores.get(gold_id.as_str()).copied().unwrap_or(0.0);
            let lam = clamp_unit(1.0 - s);
            grid.push(lam);
        }
    }
    grid.sort_by(f64::total_cmp);
    grid.dedup_by(|left, right| left.to_bits() == right.to_bits());

    let n_f = n as f64;
    let denom = n_f + 1.0;
    let mut chosen_lambda = 1.0_f64;
    let mut chosen_emp_risk = 0.0_f64;
    let mut chosen_upper = BOUNDED_LOSS_MAX / denom;
    let mut is_found = false;

    for &lambda in &grid {
        let threshold = clamp_unit(1.0 - lambda);
        let emp_risk = mean_recall_loss(&answerable, threshold);
        let upper = (n_f / denom) * emp_risk + BOUNDED_LOSS_MAX / denom;
        if upper <= alpha {
            chosen_lambda = lambda;
            chosen_emp_risk = emp_risk;
            chosen_upper = upper;
            is_found = true;
            break;
        }
    }

    if !is_found {
        chosen_lambda = 1.0;
        chosen_emp_risk = mean_recall_loss(&answerable, 0.0);
        chosen_upper = (n_f / denom) * chosen_emp_risk + BOUNDED_LOSS_MAX / denom;
    }

    Ok(RecallCoverageCalibration {
        alpha,
        lambda_hat: chosen_lambda,
        score_threshold: clamp_unit(1.0 - chosen_lambda),
        calibration_size: n,
        empirical_risk: chosen_emp_risk,
        upper_risk_bound: chosen_upper,
    })
}

/// Calibrate unanswerable-abstention CRC over abstention calibration samples
/// (such as LongMemEval_S `_abs` queries).
pub fn calibrate_abstention(
    samples: &[CalibrationSample],
    alpha: f64,
) -> Result<AbstentionCalibration, String> {
    validate_alpha(alpha, "abstention_alpha")?;
    let abstentions: Vec<&CalibrationSample> = samples
        .iter()
        .filter(|sample| sample.is_abstention || sample.gold_ids.is_empty())
        .collect();
    let n = u64::try_from(abstentions.len())
        .map_err(|_| "abstention sample count exceeds u64".to_owned())?;
    if n == 0 {
        return Err("at least one abstention calibration sample is required".to_owned());
    }

    let max_scores: Vec<f64> = abstentions
        .iter()
        .map(|sample| max_candidate_score(sample))
        .collect();

    // Loss L_i(tau) = 1[max_score_i >= tau] is monotonically non-increasing in tau.
    // Exact jump points occur strictly above each observed max_score_i.
    let mut thresholds = Vec::with_capacity(max_scores.len().saturating_add(2));
    thresholds.push(0.0_f64);
    for &score in &max_scores {
        thresholds.push(clamp_unit(score + THRESHOLD_STEP_EPS));
    }
    thresholds.push(1.0_f64);
    thresholds.sort_by(f64::total_cmp);
    thresholds.dedup_by(|left, right| left.to_bits() == right.to_bits());

    let n_f = n as f64;
    let denom = n_f + 1.0;
    let mut chosen_threshold = 1.0_f64;
    let mut chosen_emp_risk = 0.0_f64;
    let mut chosen_upper = BOUNDED_LOSS_MAX / denom;
    let mut is_found = false;

    for &threshold in &thresholds {
        let emp_risk = mean_abstention_loss(&max_scores, threshold);
        let upper = (n_f / denom) * emp_risk + BOUNDED_LOSS_MAX / denom;
        if upper <= alpha {
            chosen_threshold = threshold;
            chosen_emp_risk = emp_risk;
            chosen_upper = upper;
            is_found = true;
            break;
        }
    }

    if !is_found {
        chosen_threshold = 1.0;
        chosen_emp_risk = mean_abstention_loss(&max_scores, 1.0);
        chosen_upper = (n_f / denom) * chosen_emp_risk + BOUNDED_LOSS_MAX / denom;
    }

    Ok(AbstentionCalibration {
        alpha,
        lambda_hat: clamp_unit(1.0 - chosen_threshold),
        score_threshold: chosen_threshold,
        calibration_size: n,
        empirical_risk: chosen_emp_risk,
        upper_risk_bound: chosen_upper,
    })
}

/// Calibrate and emit a content-addressed [`CalibrationProfile`].
pub fn calibrate_profile(
    samples: &[CalibrationSample],
    inputs: &ProfileInputs,
) -> Result<CalibrationProfile, String> {
    if inputs.score_mode.trim().is_empty() {
        return Err("score_mode must not be empty".to_owned());
    }
    if inputs.index_version.trim().is_empty() {
        return Err("index_version must not be empty".to_owned());
    }
    if inputs.dataset_digest.trim().is_empty() {
        return Err("dataset_digest must not be empty".to_owned());
    }
    let recall_coverage = calibrate_recall_coverage(samples, inputs.recall_alpha)?;
    let abstention = match inputs.abstention_alpha {
        Some(alpha) => Some(calibrate_abstention(samples, alpha)?),
        None => None,
    };
    let profile_digest = compute_profile_digest(
        CALIBRATION_PROFILE_SCHEMA,
        &inputs.score_mode,
        &inputs.index_version,
        &inputs.dataset_digest,
        &recall_coverage,
        &abstention,
    )?;
    Ok(CalibrationProfile {
        schema: CALIBRATION_PROFILE_SCHEMA.to_owned(),
        profile_digest,
        score_mode: inputs.score_mode.clone(),
        index_version: inputs.index_version.clone(),
        dataset_digest: inputs.dataset_digest.clone(),
        recall_coverage,
        abstention,
    })
}

/// Evaluate a calibrated threshold on a held-out test set.
pub fn evaluate_split(samples: &[CalibrationSample], score_threshold: f64) -> SplitMetrics {
    let threshold = clamp_unit(score_threshold);
    let mut answerable_count: u64 = 0;
    let mut abstention_count: u64 = 0;
    let mut recall_loss_sum = 0.0_f64;
    let mut abstention_loss_sum = 0.0_f64;
    let mut baseline_bytes: u64 = 0;
    let mut filtered_bytes: u64 = 0;

    for sample in samples {
        for candidate in &sample.candidates {
            baseline_bytes = baseline_bytes.saturating_add(candidate.bytes);
            if clamp_unit(candidate.pre_rrf_score) >= threshold {
                filtered_bytes = filtered_bytes.saturating_add(candidate.bytes);
            }
        }
        if sample.is_abstention || sample.gold_ids.is_empty() {
            abstention_count = abstention_count.saturating_add(1);
            if max_candidate_score(sample) >= threshold {
                abstention_loss_sum += 1.0;
            }
        } else {
            answerable_count = answerable_count.saturating_add(1);
            recall_loss_sum += recall_miss_loss(sample, threshold);
        }
    }

    let empirical_recall_risk = if answerable_count > 0 {
        recall_loss_sum / (answerable_count as f64)
    } else {
        0.0
    };
    let empirical_abstention_risk = if abstention_count > 0 {
        abstention_loss_sum / (abstention_count as f64)
    } else {
        0.0
    };
    let byte_reduction_fraction = if baseline_bytes > 0 {
        (baseline_bytes.saturating_sub(filtered_bytes) as f64) / (baseline_bytes as f64)
    } else {
        0.0
    };
    SplitMetrics {
        answerable_queries: answerable_count,
        abstention_queries: abstention_count,
        empirical_recall_risk,
        empirical_abstention_risk,
        baseline_bytes,
        filtered_bytes,
        byte_reduction_fraction,
    }
}

/// Run `splits` deterministic 50/50 calibration/test splits and aggregate
/// held-out risk and context-byte reduction statistics.
pub fn run_repeated_splits(
    samples: &[CalibrationSample],
    recall_alpha: f64,
    abstention_alpha: Option<f64>,
    splits: u32,
    seed: u64,
) -> Result<RepeatedSplitReport, String> {
    if splits == 0 {
        return Err("splits must be greater than zero".to_owned());
    }
    validate_alpha(recall_alpha, "recall_alpha")?;
    if let Some(alpha) = abstention_alpha {
        validate_alpha(alpha, "abstention_alpha")?;
    }
    let answerable: Vec<CalibrationSample> = samples
        .iter()
        .filter(|s| !s.is_abstention && !s.gold_ids.is_empty())
        .cloned()
        .collect();
    let abstentions: Vec<CalibrationSample> = samples
        .iter()
        .filter(|s| s.is_abstention || s.gold_ids.is_empty())
        .cloned()
        .collect();
    if answerable.len() < 2 {
        return Err("at least 2 answerable samples are required for 50/50 splits".to_owned());
    }
    if abstention_alpha.is_some() && abstentions.len() < 2 {
        return Err("at least 2 abstention samples are required for 50/50 splits".to_owned());
    }

    let mut rng = SplitMix64::new(seed);
    let mut recall_risk_sum = 0.0_f64;
    let mut max_recall_risk = 0.0_f64;
    let mut abstention_risk_sum = 0.0_f64;
    let mut byte_reduction_sum = 0.0_f64;
    let mut threshold_sum = 0.0_f64;

    let mut ans_indices: Vec<usize> = (0..answerable.len()).collect();
    let mut abs_indices: Vec<usize> = (0..abstentions.len()).collect();
    let ans_mid = answerable.len() / 2;
    let abs_mid = abstentions.len() / 2;

    for _ in 0..splits {
        rng.shuffle(&mut ans_indices);
        rng.shuffle(&mut abs_indices);

        let mut cal = Vec::with_capacity(ans_mid.saturating_add(abs_mid));
        let mut test = Vec::with_capacity(
            answerable
                .len()
                .saturating_sub(ans_mid)
                .saturating_add(abstentions.len().saturating_sub(abs_mid)),
        );
        for &idx in &ans_indices[..ans_mid] {
            cal.push(answerable[idx].clone());
        }
        for &idx in &ans_indices[ans_mid..] {
            test.push(answerable[idx].clone());
        }
        for &idx in &abs_indices[..abs_mid] {
            cal.push(abstentions[idx].clone());
        }
        for &idx in &abs_indices[abs_mid..] {
            test.push(abstentions[idx].clone());
        }

        let recall_cal = calibrate_recall_coverage(&cal, recall_alpha)?;
        let eval_recall = evaluate_split(&test, recall_cal.score_threshold);
        recall_risk_sum += eval_recall.empirical_recall_risk;
        max_recall_risk = max_recall_risk.max(eval_recall.empirical_recall_risk);
        byte_reduction_sum += eval_recall.byte_reduction_fraction;
        threshold_sum += recall_cal.score_threshold;

        if let Some(abs_alpha) = abstention_alpha {
            let abs_cal = calibrate_abstention(&cal, abs_alpha)?;
            let eval_abs = evaluate_split(&test, abs_cal.score_threshold);
            abstention_risk_sum += eval_abs.empirical_abstention_risk;
        }
    }

    let denom = f64::from(splits);
    Ok(RepeatedSplitReport {
        splits,
        recall_alpha,
        abstention_alpha,
        mean_recall_test_risk: recall_risk_sum / denom,
        max_recall_test_risk: max_recall_risk,
        mean_abstention_test_risk: abstention_alpha.map(|_| abstention_risk_sum / denom),
        mean_byte_reduction_fraction: byte_reduction_sum / denom,
        mean_threshold: threshold_sum / denom,
    })
}

fn validate_alpha(alpha: f64, label: &str) -> Result<(), String> {
    if !alpha.is_finite() || alpha <= 0.0 || alpha > 1.0 {
        return Err(format!("{label} must be finite and in (0.0, 1.0]"));
    }
    Ok(())
}

fn clamp_unit(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 0.0;
    }
    value.min(1.0)
}

fn score_lookup(sample: &CalibrationSample) -> std::collections::BTreeMap<&str, f64> {
    let mut map = std::collections::BTreeMap::new();
    for candidate in &sample.candidates {
        let score = clamp_unit(candidate.pre_rrf_score);
        let slot = map.entry(candidate.id.as_str()).or_insert(0.0_f64);
        *slot = (*slot).max(score);
    }
    map
}

fn max_candidate_score(sample: &CalibrationSample) -> f64 {
    sample
        .candidates
        .iter()
        .map(|candidate| clamp_unit(candidate.pre_rrf_score))
        .fold(0.0_f64, f64::max)
}

fn recall_miss_loss(sample: &CalibrationSample, threshold: f64) -> f64 {
    if sample.gold_ids.is_empty() {
        return 0.0;
    }
    let scores = score_lookup(sample);
    let covered = sample
        .gold_ids
        .iter()
        .filter(|gold_id| scores.get(gold_id.as_str()).copied().unwrap_or(0.0) >= threshold)
        .count();
    let total = sample.gold_ids.len();
    1.0 - (covered as f64) / (total as f64)
}

fn mean_recall_loss(samples: &[&CalibrationSample], threshold: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples
        .iter()
        .map(|sample| recall_miss_loss(sample, threshold))
        .sum();
    sum / (samples.len() as f64)
}

fn mean_abstention_loss(max_scores: &[f64], threshold: f64) -> f64 {
    if max_scores.is_empty() {
        return 0.0;
    }
    let violations = max_scores
        .iter()
        .filter(|&&score| score >= threshold)
        .count();
    (violations as f64) / (max_scores.len() as f64)
}

fn compute_profile_digest(
    schema: &str,
    score_mode: &str,
    index_version: &str,
    dataset_digest: &str,
    recall_coverage: &RecallCoverageCalibration,
    abstention: &Option<AbstentionCalibration>,
) -> Result<String, String> {
    let body = ProfileDigestBody {
        schema,
        score_mode,
        index_version,
        dataset_digest,
        recall_coverage,
        abstention,
    };
    let bytes = serde_json::to_vec(&body)
        .map_err(|error| format!("failed to serialize calibration profile: {error}"))?;
    let hash = blake3::hash(&bytes);
    Ok(format!("b3:{}", hash.to_hex()))
}

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    const fn new(seed: u64) -> Self {
        SplitMix64 { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(SPLITMIX_GAMMA);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(SPLITMIX_MUL_1);
        z = (z ^ (z >> 27)).wrapping_mul(SPLITMIX_MUL_2);
        z ^ (z >> 31)
    }

    fn shuffle(&mut self, values: &mut [usize]) {
        for idx in (1..values.len()).rev() {
            let bound = idx.saturating_add(1) as u64;
            let pick = (self.next_u64() % bound) as usize;
            values.swap(idx, pick);
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn synthetic_benchmark_samples() -> Vec<CalibrationSample> {
        let mut samples = Vec::new();
        // 120 answerable queries (BEIR / LMEB / LongMemEval_S style):
        // each has 1-2 gold items with strong pre-RRF scores [0.42, 0.95]
        // plus 10 noisy low-score stopword matches [0.02, 0.28].
        let mut rng = SplitMix64::new(0xC0AF_0202_0261_u64);
        for idx in 0_u32..120_u32 {
            let gold_id = format!("doc-gold-{idx}");
            let mut gold_ids = std::collections::BTreeSet::new();
            gold_ids.insert(gold_id.clone());
            let mut candidates = Vec::new();
            // 92% of answerable queries have high gold score in [0.48, 0.94];
            // 8% have harder tail gold scores in [0.18, 0.45].
            let u = (rng.next_u64() % 10_000) as f64 / 10_000.0;
            let gold_score = if u < 0.08 {
                0.18 + (u / 0.08) * 0.27
            } else {
                0.48 + ((u - 0.08) / 0.92) * 0.46
            };
            candidates.push(ScoredCandidate {
                id: gold_id,
                pre_rrf_score: gold_score,
                bytes: 240,
            });
            for noise in 0_u32..10_u32 {
                let nu = (rng.next_u64() % 10_000) as f64 / 10_000.0;
                candidates.push(ScoredCandidate {
                    id: format!("doc-noise-{idx}-{noise}"),
                    pre_rrf_score: 0.02 + nu * 0.26,
                    bytes: 320,
                });
            }
            samples.push(CalibrationSample {
                query_id: format!("q-ans-{idx}"),
                is_abstention: false,
                gold_ids,
                candidates,
            });
        }
        // 30 LongMemEval_S `_abs` unanswerable abstention queries:
        // only stopword/partial noise candidates in [0.03, 0.34].
        for idx in 0_u32..30_u32 {
            let mut candidates = Vec::new();
            for noise in 0_u32..8_u32 {
                let nu = (rng.next_u64() % 10_000) as f64 / 10_000.0;
                candidates.push(ScoredCandidate {
                    id: format!("abs-noise-{idx}-{noise}"),
                    pre_rrf_score: 0.03 + nu * 0.31,
                    bytes: 300,
                });
            }
            samples.push(CalibrationSample {
                query_id: format!("lme_{idx}_abs"),
                is_abstention: true,
                gold_ids: std::collections::BTreeSet::new(),
                candidates,
            });
        }
        samples
    }

    #[test]
    fn repeated_100_splits_respect_conformal_risk_bounds_and_reduce_context_bytes() {
        let samples = synthetic_benchmark_samples();
        let recall_alpha = 0.10;
        let abstention_alpha = 0.15;
        let report = run_repeated_splits(
            &samples,
            recall_alpha,
            Some(abstention_alpha),
            100,
            0x5EED_CAFE_u64,
        )
        .expect("repeated splits");

        assert_eq!(report.splits, 100);
        // Finite-sample CRC guarantee: E[R_test] <= alpha (allow tiny Monte Carlo slack O(1/sqrt(100 * n_test))).
        assert!(
            report.mean_recall_test_risk <= recall_alpha + 0.02,
            "mean recall test risk {:.4} exceeded alpha {:.2}",
            report.mean_recall_test_risk,
            recall_alpha
        );
        let mean_abs = report
            .mean_abstention_test_risk
            .expect("abstention test risk");
        assert!(
            mean_abs <= abstention_alpha + 0.03,
            "mean abstention test risk {:.4} exceeded alpha {:.2}",
            mean_abs,
            abstention_alpha
        );
        assert!(
            report.mean_byte_reduction_fraction >= 0.25,
            "byte reduction {:.3} < 0.25",
            report.mean_byte_reduction_fraction
        );
    }

    #[test]
    fn calibration_profile_is_content_addressed_and_deterministic() {
        let samples = synthetic_benchmark_samples();
        let inputs = ProfileInputs {
            score_mode: "lexical".to_owned(),
            index_version: mneme_recall::LEXICAL_INDEX_VERSION.to_owned(),
            dataset_digest: "sha256:synthetic-lme-s".to_owned(),
            recall_alpha: 0.10,
            abstention_alpha: Some(0.15),
        };
        let first = calibrate_profile(&samples, &inputs).expect("first profile");
        let second = calibrate_profile(&samples, &inputs).expect("second profile");
        assert_eq!(first, second);
        assert!(first.profile_digest.starts_with("b3:"));
        assert!(first.verify_digest());

        let recall_cfg = first.to_recall_config(Some(mneme_recall::Mode::Lexical));
        assert_eq!(recall_cfg.profile_digest, first.profile_digest);
        assert_eq!(recall_cfg.lambda_hat, first.recall_coverage.lambda_hat);
        let abs_cfg = first
            .to_abstention_recall_config(Some(mneme_recall::Mode::Lexical))
            .expect("abstention cfg");
        assert_eq!(abs_cfg.profile_digest, first.profile_digest);
    }

    #[test]
    fn production_recall_with_calibrated_profile_abstains_on_abs_queries_without_claiming_absence()
    {
        let docs = [
            "Alice deployed the telemetry pipeline on Tuesday using DuckDB and Parquet files.",
            "Bob configured TLS certificates for the production ingress controller.",
            "Carol wrote the quarterly budget summary for infrastructure storage costs.",
            "Dave migrated the authentication service to hardware security keys.",
        ];
        let mut scene = crate::benchmark::recall::Scene::ingest(&docs).expect("ingest");
        let answers = scene.rank(
            &[
                "telemetry pipeline DuckDB Parquet",
                "quantum unicorn recipe mars",
            ],
            &[crate::benchmark::recall::Configuration::Lexical],
        );
        assert_eq!(answers.ranked.len(), 2);

        // Verify directly on a real production workspace with CalibrationConfig.
        let temp = tempfile::tempdir().expect("tempdir");
        let mut workspace = mneme_store::Workspace::create(
            temp.path(),
            mneme_store::WorkspaceConfig {
                clock: Box::new(mneme_store::FixedClock::new(
                    mneme_core::Timestamp::from_nanos(1_000),
                )),
                faults: Box::new(mneme_store::NoFaults),
            },
        )
        .expect("workspace");
        let scope =
            mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "lme").expect("scope");
        let mut records = Vec::new();
        let mut blobs = Vec::new();
        for (idx, text) in docs.iter().enumerate() {
            let tag = u8::try_from(idx.saturating_add(1)).expect("tag");
            let (draft, blob) = mneme_memory::build_source(
                mneme_core::RecordId::from_bytes([tag; 16]),
                mneme_core::RevisionId::from_bytes([tag.saturating_add(10); 16]),
                &scope,
                mneme_memory::SourceOptions {
                    bytes: text.as_bytes(),
                    media_type: "text/plain",
                    entity: None,
                    path_hint: None,
                },
            )
            .expect("source");
            records.push(draft);
            blobs.push(blob);
        }
        let base = workspace.current_revision().expect("base");
        workspace
            .commit(mneme_store::CommitCommand {
                base,
                actor: "crc-eval".to_owned(),
                scope: scope.clone(),
                idempotency_key: "seed".to_owned(),
                records,
                source_blobs: blobs,
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit");
        let rev = workspace.current_revision().expect("rev");
        let mut svc = mneme_recall::Service::new(&mut workspace);
        let base_resp = svc
            .recall(mneme_recall::Request::lexical(
                "crc-eval",
                scope.clone(),
                rev,
                mneme_core::Timestamp::from_nanos(2_000),
                "the telemetry unicorn mars",
            ))
            .expect("base recall");
        let abs_sample = sample_from_recall_response(
            "lme_0_abs",
            std::collections::BTreeSet::new(),
            &base_resp,
            Some(mneme_recall::Mode::Lexical),
        );
        assert!(abs_sample.is_abstention);

        let calibrated = svc
            .recall(
                mneme_recall::Request::lexical(
                    "crc-eval",
                    scope,
                    rev,
                    mneme_core::Timestamp::from_nanos(2_000),
                    "the telemetry unicorn mars",
                )
                .with_calibration(mneme_recall::CalibrationConfig {
                    profile_digest: "b3:lme-abs-test".to_owned(),
                    lambda_hat: 0.25,
                    alpha: 0.10,
                    score_mode: Some(mneme_recall::Mode::Lexical),
                }),
            )
            .expect("calibrated recall");
        assert!(calibrated.candidates.is_empty());
        assert!(!calibrated.absence_established);
        assert!(!calibrated.exhaustive);
        assert!(
            calibrated
                .omissions
                .iter()
                .any(|o| o.reason == "below-conformal-threshold")
        );
    }
}
