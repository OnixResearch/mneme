//! The measurement report: every timed call of the five operations, the
//! summaries derived from them and the median call's stage diagnostic.

/// The measurement report format name.
pub const REPORT_FORMAT: &str = "mneme.first-journey-stages";

/// The measurement report format version. Version 7 is the first report
/// version that guarantees byte-level tree verification of tracked inputs:
/// its build script hashes every file HEAD's tree records instead of trusting
/// git's index, so a tracked file marked `assume-unchanged` or
/// `skip-worktree` reads as dirty. Version 6 first guaranteed the nested-mount
/// scan behind `host.storage_split`. The gate refuses earlier versions, whose
/// cleanliness readings need not reflect the bytes the build compiled.
pub const REPORT_VERSION: u32 = 7;

/// The five first-journey operations, in report order.
pub const OPERATIONS: [&str; 5] = [
    "startup_recovery",
    "open_note",
    "save",
    "refresh",
    "history_page",
];

/// The timed endpoint of each operation, in [`OPERATIONS`] order.
const ENDPOINTS: [&str; 5] = [
    "Vault::ensure_folder",
    "Vault::open_note",
    "WorkspaceController::apply(SaveDraft)",
    "WorkspaceController::apply(Refresh)",
    "Vault::history_page",
];

/// Full snapshot materializations inside one timed call.
///
/// The pinned engine has no hook that counts them, so a report of this
/// version records [`SnapshotCount::UnknownPendingEngineHook`] for every
/// call; [`super::policy::ScalingRule::validate`] rejects any other value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotCount {
    /// Counted by an engine hook inside the timed call. No report version so
    /// far may carry it.
    Observed(u64),
    /// The pinned engine exposes no hook that counts them; the count is
    /// unknown, not zero.
    UnknownPendingEngineHook,
}

/// Where a diagnostic stage's duration came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StageSource {
    /// Bounded by engine clock reads and fault points inside a hooked save.
    Hook,
    /// A public engine call re-run on its own.
    Replay,
}

/// How a stage diagnostic was taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticMethod {
    /// The public engine calls the desktop makes, re-run after all timed calls.
    Replay,
    /// One extra save on a separately opened, hooked controller after all
    /// timed calls.
    HookedSave,
}

/// One stage of a diagnostic.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageTiming {
    pub stage: String,
    pub source: StageSource,
    pub calls: u64,
    pub elapsed_ns: u64,
}

/// The stage breakdown taken for the median call of one operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageDiagnostic {
    /// The median call this diagnostic describes.
    pub sample: u64,
    pub method: DiagnosticMethod,
    /// The diagnostic's own duration, not the timed call's.
    pub elapsed_ns: u64,
    pub stages: Vec<StageTiming>,
    /// Replayed public calls that read a full snapshot by the pinned engine's
    /// contract (`Workspace::recover`, `Workspace::snapshot`,
    /// `Documents::current_reads`); `None` when the diagnostic cannot tell.
    pub replayed_snapshot_reads: Option<u64>,
    /// What the diagnostic leaves out of the timed call.
    pub omissions: Vec<String>,
}

/// One timed call of one operation.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallRecord {
    /// The call's position among all calls of its operation, warmups first.
    pub sample: u64,
    pub warmup: bool,
    pub elapsed_ns: u64,
    /// One-minute load average read just before the call, in hundredths and
    /// rounded down; `None` when the host does not report it.
    pub load1_centis: Option<u64>,
    /// The vault-relative note the call targeted.
    pub target: Option<String>,
    pub snapshot_builds: SnapshotCount,
}

/// Every call of one operation and the summary derived from them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OperationReport {
    pub operation: String,
    pub endpoint: String,
    /// Nearest-rank p50 of the measured (non-warmup) calls.
    pub p50_ns: u64,
    /// Nearest-rank p95 of the measured calls.
    pub p95_ns: u64,
    /// The `sample` of the measured call at the nearest-rank median.
    pub median_sample: u64,
    /// Calls, warmups included, that started below the admission load.
    pub admitted_calls: u64,
    pub calls: Vec<CallRecord>,
    pub diagnostic: Option<StageDiagnostic>,
}

/// One `measure` run.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasureReport {
    pub format: String,
    pub version: u32,
    pub notes: u64,
    pub warmup: u64,
    pub samples: u64,
    /// Every timed call must start below this one-minute load, in hundredths.
    pub admission_load1_centis: u64,
    pub seed: super::corpus::SeedBinding,
    /// SHA-256 of the canonical seed binding bytes.
    pub seed_binding_sha256: String,
    pub host: super::environment::HostMetadata,
    pub load1_end_centis: Option<u64>,
    /// Every timed call of every operation started below the admission load.
    pub admitted: bool,
    pub operations: Vec<OperationReport>,
    pub unmeasured: Vec<String>,
}

impl MeasureReport {
    /// The report of one operation.
    pub fn operation(&self, name: &str) -> Option<&OperationReport> {
        self.operations
            .iter()
            .find(|operation| operation.operation == name)
    }
}

/// The summary fields of an [`OperationReport`], derived from its calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Summary {
    pub(super) p50_ns: u64,
    pub(super) p95_ns: u64,
    pub(super) median_sample: u64,
    pub(super) admitted_calls: u64,
}

pub(super) fn summarize(
    calls: &[CallRecord],
    admission_centis: u64,
) -> std::result::Result<Summary, String> {
    let measured: Vec<&CallRecord> = calls.iter().filter(|call| !call.warmup).collect();
    let samples: Vec<u64> = measured.iter().map(|call| call.elapsed_ns).collect();
    let median = super::profiler::nearest_rank_position(&samples, 500)
        .and_then(|position| measured.get(position))
        .ok_or("no measured calls")?;
    let p95_ns = super::profiler::nearest_rank(&samples, 950).ok_or("no measured calls")?;
    let admitted = calls
        .iter()
        .filter(|call| super::profiler::is_admitted(call.load1_centis, admission_centis))
        .count();
    Ok(Summary {
        p50_ns: median.elapsed_ns,
        p95_ns,
        median_sample: median.sample,
        admitted_calls: u64::try_from(admitted).map_err(|error| error.to_string())?,
    })
}

impl OperationReport {
    /// The report of `operation` with its summary derived from `calls`.
    pub fn from_calls(
        operation: &str,
        calls: Vec<CallRecord>,
        diagnostic: Option<StageDiagnostic>,
    ) -> std::result::Result<Self, String> {
        let endpoint = endpoint(operation)
            .ok_or_else(|| format!("{operation} is not a first-journey operation"))?;
        let summary = summarize(&calls, super::policy::FROZEN_RULE.max_load1_centis)?;
        Ok(OperationReport {
            operation: operation.to_owned(),
            endpoint: endpoint.to_owned(),
            p50_ns: summary.p50_ns,
            p95_ns: summary.p95_ns,
            median_sample: summary.median_sample,
            admitted_calls: summary.admitted_calls,
            calls,
            diagnostic,
        })
    }

    pub(super) fn median_target(&self) -> Option<&str> {
        self.calls
            .iter()
            .find(|call| call.sample == self.median_sample)
            .and_then(|call| call.target.as_deref())
    }
}

/// The timed endpoint of one operation.
pub(super) fn endpoint(operation: &str) -> Option<&'static str> {
    OPERATIONS
        .iter()
        .position(|name| *name == operation)
        .and_then(|index| ENDPOINTS.get(index).copied())
}
