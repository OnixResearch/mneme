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
    #[serde(skip_serializing_if = "Option::is_none")]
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
        compute_profile_digest(&ProfileDigestBody {
            schema: self.schema.as_str(),
            score_mode: self.score_mode.as_str(),
            index_version: self.index_version.as_str(),
            dataset_digest: self.dataset_digest.as_str(),
            recall_coverage: &self.recall_coverage,
            abstention: &self.abstention,
        })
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
pub fn calibrate_recall_coverage<'a>(
    samples: impl IntoIterator<Item = &'a CalibrationSample>,
    alpha: f64,
) -> Result<RecallCoverageCalibration, String> {
    validate_alpha(alpha, "recall_alpha")?;
    let (answerable, n) = answerable_population(samples)?;
    let grid = recall_jump_grid(&answerable);
    let choice = select_recall_lambda(&grid, &answerable, n, alpha);
    Ok(RecallCoverageCalibration {
        alpha,
        lambda_hat: choice.lambda,
        score_threshold: clamp_unit(1.0 - choice.lambda),
        calibration_samples: n,
        empirical_risk: choice.empirical_risk,
        upper_risk_bound: choice.upper,
    })
}

fn answerable_population<'a>(
    samples: impl IntoIterator<Item = &'a CalibrationSample>,
) -> Result<(Vec<&'a CalibrationSample>, u64), String> {
    let answerable: Vec<&CalibrationSample> = samples
        .into_iter()
        .filter(|sample| is_answerable(sample))
        .collect();
    let n = u64::try_from(answerable.len())
        .map_err(|_| "calibration sample count exceeds u64".to_owned())?;
    if n == 0 {
        return Err("at least one answerable calibration sample is required".to_owned());
    }
    Ok((answerable, n))
}

fn recall_jump_grid(answerable: &[&CalibrationSample]) -> Vec<f64> {
    // Collect every exact jump point `lambda = 1.0 - score` where a gold item enters C_lambda.
    let gold_jump_count = answerable
        .iter()
        .map(|sample| sample.gold_ids.len())
        .fold(0_usize, usize::saturating_add);
    let mut grid = Vec::with_capacity(gold_jump_count.saturating_add(2));
    grid.extend([0.0_f64, 1.0_f64]);
    for sample in answerable {
        let scores = score_lookup(sample);
        for gold_id in &sample.gold_ids {
            let s = scores.get(gold_id.as_str()).copied().unwrap_or(0.0);
            let lam = clamp_unit(1.0 - s);
            grid.push(lam);
        }
    }
    grid.sort_by(f64::total_cmp);
    grid.dedup_by(|left, right| left.to_bits() == right.to_bits());
    grid
}

struct RecallThresholdChoice {
    lambda: f64,
    empirical_risk: f64,
    upper: f64,
}

fn select_recall_lambda(
    grid: &[f64],
    answerable: &[&CalibrationSample],
    n: u64,
    alpha: f64,
) -> RecallThresholdChoice {
    grid.iter()
        .map(|&lambda| recall_choice(answerable, n, lambda))
        .find(|choice| choice.upper <= alpha)
        .unwrap_or_else(|| recall_choice(answerable, n, 1.0))
}

fn recall_choice(answerable: &[&CalibrationSample], n: u64, lambda: f64) -> RecallThresholdChoice {
    let empirical_risk = mean_recall_loss(answerable, clamp_unit(1.0 - lambda));
    RecallThresholdChoice {
        lambda,
        empirical_risk,
        upper: upper_risk_bound(empirical_risk, n),
    }
}

const fn upper_risk_bound(empirical_risk: f64, n: u64) -> f64 {
    let n_f = n as f64;
    let denom = n_f + 1.0;
    (n_f / denom) * empirical_risk + BOUNDED_LOSS_MAX / denom
}

/// Calibrate unanswerable-abstention CRC over abstention calibration samples
/// (such as LongMemEval_S `_abs` queries).
pub fn calibrate_abstention<'a>(
    samples: impl IntoIterator<Item = &'a CalibrationSample>,
    alpha: f64,
) -> Result<AbstentionCalibration, String> {
    validate_alpha(alpha, "abstention_alpha")?;
    let (max_scores, n) = abstention_scores(samples)?;
    let thresholds = abstention_thresholds(&max_scores);
    let choice = select_abstention_threshold(&thresholds, &max_scores, n, alpha);
    Ok(AbstentionCalibration {
        alpha,
        lambda_hat: clamp_unit(1.0 - choice.threshold),
        score_threshold: choice.threshold,
        calibration_samples: n,
        empirical_risk: choice.empirical_risk,
        upper_risk_bound: choice.upper,
    })
}

fn abstention_scores<'a>(
    samples: impl IntoIterator<Item = &'a CalibrationSample>,
) -> Result<(Vec<f64>, u64), String> {
    let max_scores: Vec<f64> = samples
        .into_iter()
        .filter(|sample| !is_answerable(sample))
        .map(max_candidate_score)
        .collect();
    let n = u64::try_from(max_scores.len())
        .map_err(|_| "abstention sample count exceeds u64".to_owned())?;
    if n == 0 {
        return Err("at least one abstention calibration sample is required".to_owned());
    }
    Ok((max_scores, n))
}

fn abstention_thresholds(max_scores: &[f64]) -> Vec<f64> {
    // Loss L_i(tau) = 1[max_score_i >= tau] is monotonically non-increasing in tau.
    // Exact jump points occur strictly above each observed max_score_i.
    let mut thresholds = Vec::with_capacity(max_scores.len().saturating_add(2));
    thresholds.push(0.0_f64);
    for &score in max_scores {
        thresholds.push(clamp_unit(score + THRESHOLD_STEP_EPS));
    }
    thresholds.push(1.0_f64);
    thresholds.sort_by(f64::total_cmp);
    thresholds.dedup_by(|left, right| left.to_bits() == right.to_bits());
    thresholds
}

struct AbstentionThresholdChoice {
    threshold: f64,
    empirical_risk: f64,
    upper: f64,
}

fn select_abstention_threshold(
    thresholds: &[f64],
    max_scores: &[f64],
    n: u64,
    alpha: f64,
) -> AbstentionThresholdChoice {
    for &threshold in thresholds {
        let emp_risk = mean_abstention_loss(max_scores, threshold);
        let upper = upper_risk_bound(emp_risk, n);
        if upper <= alpha {
            return AbstentionThresholdChoice {
                threshold,
                empirical_risk: emp_risk,
                upper,
            };
        }
    }
    let empirical_risk = mean_abstention_loss(max_scores, 1.0);
    AbstentionThresholdChoice {
        threshold: 1.0,
        empirical_risk,
        upper: upper_risk_bound(empirical_risk, n),
    }
}

/// Calibrate and emit a content-addressed [`CalibrationProfile`].
pub fn calibrate_profile(
    samples: &[CalibrationSample],
    inputs: &ProfileInputs,
) -> Result<CalibrationProfile, String> {
    validate_profile_inputs(inputs)?;
    let recall_coverage = calibrate_recall_coverage(samples, inputs.recall_alpha)?;
    let abstention = match inputs.abstention_alpha {
        Some(alpha) => Some(calibrate_abstention(samples, alpha)?),
        None => None,
    };
    let body = profile_digest_body(inputs, &recall_coverage, &abstention);
    let profile_digest = compute_profile_digest(&body)?;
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

fn validate_profile_inputs(inputs: &ProfileInputs) -> Result<(), String> {
    if inputs.score_mode.trim().is_empty() {
        return Err("score_mode must not be empty".to_owned());
    }
    if inputs.index_version.trim().is_empty() {
        return Err("index_version must not be empty".to_owned());
    }
    if inputs.dataset_digest.trim().is_empty() {
        return Err("dataset_digest must not be empty".to_owned());
    }
    Ok(())
}

fn profile_digest_body<'a>(
    inputs: &'a ProfileInputs,
    recall_coverage: &'a RecallCoverageCalibration,
    abstention: &'a Option<AbstentionCalibration>,
) -> ProfileDigestBody<'a> {
    ProfileDigestBody {
        schema: CALIBRATION_PROFILE_SCHEMA,
        score_mode: inputs.score_mode.as_str(),
        index_version: inputs.index_version.as_str(),
        dataset_digest: inputs.dataset_digest.as_str(),
        recall_coverage,
        abstention,
    }
}

/// Evaluate a calibrated threshold on a held-out test set.
pub fn evaluate_split<'a>(
    samples: impl IntoIterator<Item = &'a CalibrationSample>,
    score_threshold: f64,
) -> SplitMetrics {
    let threshold = clamp_unit(score_threshold);
    let mut totals = SplitTotals::zero();
    for sample in samples {
        totals.record_sample(sample, threshold);
    }
    totals.metrics()
}

struct SplitTotals {
    answerable_queries: u64,
    abstention_queries: u64,
    recall_loss_sum: f64,
    abstention_loss_sum: f64,
    baseline_bytes: u64,
    filtered_bytes: u64,
}

impl SplitTotals {
    fn zero() -> Self {
        Self {
            answerable_queries: 0,
            abstention_queries: 0,
            recall_loss_sum: 0.0,
            abstention_loss_sum: 0.0,
            baseline_bytes: 0,
            filtered_bytes: 0,
        }
    }

    fn record_sample(&mut self, sample: &CalibrationSample, threshold: f64) {
        for candidate in &sample.candidates {
            self.baseline_bytes = self.baseline_bytes.saturating_add(candidate.bytes);
            if clamp_unit(candidate.pre_rrf_score) >= threshold {
                self.filtered_bytes = self.filtered_bytes.saturating_add(candidate.bytes);
            }
        }
        if !is_answerable(sample) {
            self.abstention_queries = self.abstention_queries.saturating_add(1);
            if max_candidate_score(sample) >= threshold {
                self.abstention_loss_sum += 1.0;
            }
        } else {
            self.answerable_queries = self.answerable_queries.saturating_add(1);
            self.recall_loss_sum += recall_miss_loss(sample, threshold);
        }
    }

    fn metrics(&self) -> SplitMetrics {
        let byte_reduction_fraction = if self.baseline_bytes > 0 {
            (self.baseline_bytes.saturating_sub(self.filtered_bytes) as f64)
                / (self.baseline_bytes as f64)
        } else {
            0.0
        };
        SplitMetrics {
            answerable_queries: self.answerable_queries,
            abstention_queries: self.abstention_queries,
            empirical_recall_risk: ratio(self.recall_loss_sum, self.answerable_queries),
            empirical_abstention_risk: ratio(self.abstention_loss_sum, self.abstention_queries),
            baseline_bytes: self.baseline_bytes,
            filtered_bytes: self.filtered_bytes,
            byte_reduction_fraction,
        }
    }
}

const fn ratio(sum: f64, count: u64) -> f64 {
    if count > 0 { sum / (count as f64) } else { 0.0 }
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
    let request = SplitRequest {
        recall_alpha,
        abstention_alpha,
    };
    validate_split_request(splits, &request)?;
    let population = SplitPopulation::new(samples);
    population.validate(&request)?;
    let sums = accumulate_splits(population, &request, splits, seed)?;
    Ok(repeated_split_report(splits, &request, sums))
}

struct SplitRequest {
    recall_alpha: f64,
    abstention_alpha: Option<f64>,
}

fn validate_split_request(splits: u32, request: &SplitRequest) -> Result<(), String> {
    if splits == 0 {
        return Err("splits must be greater than zero".to_owned());
    }
    validate_alpha(request.recall_alpha, "recall_alpha")?;
    if let Some(alpha) = request.abstention_alpha {
        validate_alpha(alpha, "abstention_alpha")?;
    }
    Ok(())
}

fn is_answerable(sample: &CalibrationSample) -> bool {
    !sample.is_abstention && !sample.gold_ids.is_empty()
}

struct SplitPopulation<'a> {
    answerable: Vec<&'a CalibrationSample>,
    abstentions: Vec<&'a CalibrationSample>,
}

impl<'a> SplitPopulation<'a> {
    fn new(samples: &'a [CalibrationSample]) -> Self {
        let (answerable, abstentions) = samples.iter().partition(|sample| is_answerable(sample));
        Self {
            answerable,
            abstentions,
        }
    }

    fn validate(&self, request: &SplitRequest) -> Result<(), String> {
        if self.answerable.len() < 2 {
            return Err("at least 2 answerable samples are required for 50/50 splits".to_owned());
        }
        if request.abstention_alpha.is_some() && self.abstentions.len() < 2 {
            return Err("at least 2 abstention samples are required for 50/50 splits".to_owned());
        }
        Ok(())
    }
}

fn accumulate_splits(
    mut population: SplitPopulation<'_>,
    request: &SplitRequest,
    splits: u32,
    seed: u64,
) -> Result<SplitSums, String> {
    let mut rng = SplitMix64::new(seed);
    let mut sums = SplitSums::zero();
    for _ in 0..splits {
        rng.shuffle(&mut population.answerable)?;
        rng.shuffle(&mut population.abstentions)?;
        sums.record(measure_repeated_split(&population, request)?);
    }
    Ok(sums)
}

struct SplitSums {
    recall_risk_sum: f64,
    max_recall_risk: f64,
    abstention_risk_sum: f64,
    byte_reduction_sum: f64,
    threshold_sum: f64,
}

impl SplitSums {
    fn zero() -> Self {
        Self {
            recall_risk_sum: 0.0,
            max_recall_risk: 0.0,
            abstention_risk_sum: 0.0,
            byte_reduction_sum: 0.0,
            threshold_sum: 0.0,
        }
    }

    fn record(&mut self, measured: RepeatedSplitMeasurement) {
        self.recall_risk_sum += measured.recall_risk;
        self.max_recall_risk = self.max_recall_risk.max(measured.recall_risk);
        self.byte_reduction_sum += measured.byte_reduction_fraction;
        self.threshold_sum += measured.threshold;
        if let Some(risk) = measured.abstention_risk {
            self.abstention_risk_sum += risk;
        }
    }
}

fn repeated_split_report(
    splits: u32,
    request: &SplitRequest,
    sums: SplitSums,
) -> RepeatedSplitReport {
    let denom = f64::from(splits);
    RepeatedSplitReport {
        splits,
        recall_alpha: request.recall_alpha,
        abstention_alpha: request.abstention_alpha,
        mean_recall_test_risk: sums.recall_risk_sum / denom,
        max_recall_test_risk: sums.max_recall_risk,
        mean_abstention_test_risk: request
            .abstention_alpha
            .map(|_| sums.abstention_risk_sum / denom),
        mean_byte_reduction_fraction: sums.byte_reduction_sum / denom,
        mean_threshold: sums.threshold_sum / denom,
    }
}

struct RepeatedSplitMeasurement {
    recall_risk: f64,
    byte_reduction_fraction: f64,
    threshold: f64,
    abstention_risk: Option<f64>,
}

/// Calibrate on the split's calibration half, then measure held-out risk and
/// context-byte reduction on its test half.
fn measure_repeated_split(
    population: &SplitPopulation<'_>,
    request: &SplitRequest,
) -> Result<RepeatedSplitMeasurement, String> {
    let (ans_cal, ans_test) = split_in_half(&population.answerable);
    let (abs_cal, abs_test) = split_in_half(&population.abstentions);
    debug_assert_eq!(
        ans_cal.len().checked_add(ans_test.len()),
        Some(population.answerable.len()),
        "the calibration and test halves must cover every answerable sample"
    );
    debug_assert_eq!(
        abs_cal.len().checked_add(abs_test.len()),
        Some(population.abstentions.len()),
        "the calibration and test halves must cover every abstention sample"
    );
    let test = ans_test.iter().chain(abs_test).copied();
    let recall_cal = calibrate_recall_coverage(ans_cal.iter().copied(), request.recall_alpha)?;
    let recall_eval = evaluate_split(test, recall_cal.score_threshold);
    let abstention_risk = request
        .abstention_alpha
        .map(|alpha| held_out_abstention_risk(abs_cal, abs_test, alpha))
        .transpose()?;
    Ok(RepeatedSplitMeasurement {
        recall_risk: recall_eval.empirical_recall_risk,
        byte_reduction_fraction: recall_eval.byte_reduction_fraction,
        threshold: recall_cal.score_threshold,
        abstention_risk,
    })
}

fn split_in_half<T>(samples: &[T]) -> (&[T], &[T]) {
    samples.split_at(samples.len() / 2)
}

fn held_out_abstention_risk(
    calibration: &[&CalibrationSample],
    held_out: &[&CalibrationSample],
    alpha: f64,
) -> Result<f64, String> {
    let calibrated = calibrate_abstention(calibration.iter().copied(), alpha)?;
    let threshold = calibrated.score_threshold;
    let failures = held_out
        .iter()
        .filter(|sample| max_candidate_score(sample) >= threshold)
        .count();
    let count = u64::try_from(held_out.len())
        .map_err(|_| "held-out abstention sample count exceeds u64".to_owned())?;
    Ok(ratio(failures as f64, count))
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

fn compute_profile_digest(body: &ProfileDigestBody<'_>) -> Result<String, String> {
    let bytes = serde_json::to_vec(body)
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

    fn shuffle<T>(&mut self, values: &mut [T]) -> Result<(), &'static str> {
        for idx in (1..values.len()).rev() {
            let bound = u64::try_from(idx.saturating_add(1))
                .map_err(|_| "calibration shuffle bound exceeds u64")?;
            let raw = self
                .next_u64()
                .checked_rem(bound)
                .ok_or("calibration shuffle bound must be positive")?;
            let pick =
                usize::try_from(raw).map_err(|_| "calibration shuffle index exceeds usize")?;
            values.swap(idx, pick);
        }
        Ok(())
    }
}

#[cfg(test)]
// Calibration fixtures fail at the setup operation if an expected profile or value is missing.
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn synthetic_samples() -> Vec<CalibrationSample> {
        let mut samples = Vec::with_capacity(150);
        // 120 answerable queries (BEIR / LMEB / LongMemEval_S style):
        // each has 1-2 gold items with strong pre-RRF scores [0.42, 0.95]
        // plus 10 noisy low-score stopword matches [0.02, 0.28].
        let mut rng = SplitMix64::new(0xC0AF_0202_0261_u64);
        for idx in 0_u32..120_u32 {
            let gold_id = format!("doc-gold-{idx}");
            let mut gold_ids = std::collections::BTreeSet::new();
            gold_ids.insert(gold_id.clone());
            let mut candidates = Vec::with_capacity(11);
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
            let mut candidates = Vec::with_capacity(8);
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
        assert_eq!(
            samples.len(),
            150,
            "synthetic fixture must keep 120 answerable and 30 abstention samples"
        );
        assert_eq!(
            samples.iter().filter(|sample| sample.is_abstention).count(),
            30,
            "synthetic fixture must keep 30 abstention samples"
        );
        samples
    }

    #[test]
    fn repeated_100_splits_respect_risk_bounds_and_reduce_context_bytes() {
        let samples = synthetic_samples();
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
        let samples = synthetic_samples();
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
        let mut records = Vec::with_capacity(docs.len());
        let mut blobs = Vec::with_capacity(docs.len());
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
