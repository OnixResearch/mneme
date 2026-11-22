use serde::{Deserialize, Serialize};

/// Only this manifest and original bytes describe recognizer-visible data.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Corpus {
    pub version: u32,
    pub identity: String,
    pub license: String,
    pub generator: Option<String>,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Modality {
    Audio,
    Page,
    Pdf,
    Ink,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Split {
    Development,
    HeldOut,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Asset {
    pub id: String,
    pub path: String,
    /// SHA-256 of exact original bytes, not an engine's framed digest.
    pub sha256: String,
    pub modality: Modality,
    pub split: Split,
}

/// Evaluator-only file; it is read for scoring only after workers finish.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Truth {
    pub version: u32,
    pub corpus: String,
    pub author: String,
    pub method: String,
    pub cases: Vec<TruthCase>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct TruthCase {
    pub asset: String,
    pub transcript: String,
    pub labels: Vec<String>,
    /// Technical words and exact numbers, with multiplicity preserved.
    pub technical: Vec<String>,
    pub numbers: Vec<String>,
    pub segments: Vec<ExpectedSegment>,
    pub queries: Vec<String>,
    pub corrections: Vec<CorrectionTask>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ExpectedSegment {
    pub id: String,
    pub text: String,
    pub location: Location,
    /// Authored reading order. Absent when the source supplies none (such as
    /// annotation order that is not reading order); reading order is then
    /// not evaluable rather than scored against a guess. A missing key reads
    /// as `None`.
    pub order: Option<u32>,
    pub formula: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct CorrectionTask {
    /// Segment selected by source location, not guessed output offsets.
    pub target: String,
    pub replacement: String,
    pub query: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "kebab-case",
    deny_unknown_fields
)]
pub enum Location {
    Audio {
        start_ms: f64,
        end_ms: f64,
        channel: u32,
    },
    /// Regions always use original normalized coordinates.
    Region {
        page: u32,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    },
    Strokes {
        page: u32,
        layer: String,
        strokes: Vec<String>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Lane {
    RealInference,
    DeterministicLifecycle,
}

/// The operator selects code; a corpus cannot select an executable.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Profile {
    pub version: u32,
    pub arm: String,
    pub lane: Lane,
    pub split: Split,
    pub repetitions: u32,
    /// Absolute directory containing production recognizer configurations.
    pub configuration: std::path::PathBuf,
    /// Separately named preprocessing/decoding arm for reprocessing.
    pub reprocess_configuration: std::path::PathBuf,
    pub allowed_vocabulary: Vec<String>,
    pub hardware_note: String,
    pub thresholds: Thresholds,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Thresholds {
    pub max_audio_wer: f64,
    pub max_page_cer: f64,
    pub max_page_wer: f64,
    pub max_technical_error: f64,
    pub max_number_error: f64,
    pub max_silence_words: u64,
    pub min_coverage: f64,
    pub min_region_iou: f64,
    pub max_seek_error_ms: f64,
    pub max_reading_order_error: f64,
    pub max_formula_cer: f64,
    pub min_product_success: f64,
    /// Missing measurements make these optional gates inconclusive.
    pub max_real_time_factor: Option<f64>,
    pub max_stable_text_ms: Option<f64>,
    pub max_peak_worker_bytes: Option<u64>,
    pub max_human_correction_ms: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct RecognizerIdentity {
    pub executable: std::path::PathBuf,
    pub arguments: Vec<String>,
    pub model: String,
    pub runtime: String,
    pub adapter: String,
    pub preprocessing: String,
    pub configuration: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ConfigurationIdentity {
    pub files: std::collections::BTreeMap<String, String>,
    pub speech: Option<RecognizerIdentity>,
    pub pages: Option<RecognizerIdentity>,
    pub unavailable: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Freeze {
    pub version: u32,
    pub corpus_sha256: String,
    pub truth_sha256: String,
    pub profile: Profile,
    pub scorer: String,
    pub configurations: Vec<ConfigurationIdentity>,
    pub build: BuildIdentity,
    pub asset_sha256: std::collections::BTreeMap<String, String>,
    pub selected_assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct BuildIdentity {
    pub executable_sha256: String,
    pub cargo_lock_sha256: String,
    pub engine_source: String,
    pub rust_toolchain_sha256: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ErrorRate {
    pub errors: u64,
    pub reference: u64,
    pub observed: u64,
    pub rate: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Quality {
    pub word_error: ErrorRate,
    pub character_error: ErrorRate,
    pub technical_error: ErrorRate,
    pub number_error: ErrorRate,
    /// Truth search queries the recognized text does not hold, each word a
    /// lowercase substring as production search matches it.
    pub query_misses: ErrorRate,
    pub silence_words: Option<u64>,
    pub expected_regions: u64,
    pub missed_regions: u64,
    pub source_accuracy: Option<f64>,
    pub mean_region_iou: Option<f64>,
    pub reading_order_error: Option<f64>,
    pub formula_error: ErrorRate,
    pub max_seek_error_ms: Option<f64>,
    pub coverage: Option<f64>,
    /// Minimum Unicode edit operations, not measured human effort.
    pub correction_edit_operations: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Runtime {
    pub processing_ms: Option<f64>,
    pub real_time_factor: Option<f64>,
    pub stable_text_ms: Option<f64>,
    pub peak_worker_bytes: Option<u64>,
    pub human_correction_ms: Option<f64>,
    pub cpu_ms: Option<f64>,
    pub gpu_bytes: Option<u64>,
    pub unknown: Vec<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum Disposition {
    Complete,
    Partial,
    Refused,
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ObservedSegment {
    pub text_pin: String,
    pub span_start: u64,
    pub span_end: u64,
    pub text: String,
    pub location: Option<Location>,
    pub corrected: bool,
    pub block_identity: Option<String>,
    pub block_reading: Option<String>,
    pub block_label: Option<String>,
    pub block_order: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Check {
    pub name: String,
    /// None is unavailable/inconclusive, never passing.
    pub passed: Option<bool>,
    pub detail: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Attempt {
    pub id: String,
    pub asset: String,
    pub phase: String,
    pub settled: bool,
    pub disposition: Disposition,
    pub detail: String,
    pub capture: Option<String>,
    pub job: Option<String>,
    pub recognizer: Option<RecognizerIdentity>,
    pub original_sha256: String,
    pub admitted_sha256: Option<String>,
    pub output_sha256: Option<String>,
    pub transcript: String,
    pub segments: Vec<ObservedSegment>,
    pub coverage_units: Option<(u64, u64)>,
    pub invocations: Option<u64>,
    pub unit_attempts: Option<u64>,
    /// Exact engine progress, including failed/abstained unit details.
    pub progress: Option<String>,
    pub provider_telemetry: serde_json::Value,
    pub runtime: Runtime,
    pub quality: Option<Quality>,
    pub checks: Vec<Check>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Report {
    pub version: u32,
    pub freeze_sha256: String,
    pub lane: Lane,
    pub arm: String,
    pub split: Split,
    pub scorer: String,
    pub engine_source: String,
    pub hardware: serde_json::Value,
    pub attempts: Vec<Attempt>,
    pub dispositions: std::collections::BTreeMap<Disposition, u64>,
    pub denominator: u64,
    pub unit_attempt_denominator: u64,
    pub unknown_unit_attempts: u64,
    pub checks: Vec<Check>,
    pub qualification: String,
    pub completed: bool,
}
