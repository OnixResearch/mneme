use std::io::{Read, Write};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

const MAX_INVENTORY_BYTES: u64 = 16 * 1024 * 1024;
const MAX_PROFILE_BYTES: u64 = 1024 * 1024;
const MAX_REPORT_BYTES: usize = 16 * 1024 * 1024;
const MAX_GIT_OUTPUT_BYTES: usize = 1024 * 1024;
const STREAM_JOIN_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(20);
static RUN_SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct Observation {
    schema: String,
    version: u32,
    run_id: String,
    status: String,
    started_at_unix_ms: u64,
    completed_at_unix_ms: u64,
    elapsed_ms: u64,
    repository: String,
    base_commit: String,
    candidate_commit: String,
    candidate_tree: String,
    capture_reference: String,
    capture_authority: String,
    source_fingerprint: String,
    candidate_inventory_sha256: String,
    work: WorkBinding,
    profile_id: String,
    profile_digest: String,
    profile_file_sha256: String,
    environment: EnvironmentBinding,
    gates: Vec<GateObservation>,
    accepted: bool,
    authority: String,
    acceptance_receipt: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct WorkBinding {
    projection_sha256: String,
    projection_version: u32,
    plan_sha256: String,
    slice_id: String,
    work_version: String,
    change: String,
    capability: String,
    task: String,
    task_sha256: String,
    mapping_sha256: String,
    package_path: String,
    readiness: String,
    obligation_ids: Vec<String>,
    obligations: Vec<ObligationBinding>,
    prerequisites: Vec<PrerequisiteBinding>,
    source_files: Vec<WorkSourceBinding>,
    slice_profile_id: String,
    slice_profile_digest: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct PrerequisiteBinding {
    change: String,
    task: String,
    expected_work_version: String,
    trusted_receipt: Option<String>,
    status: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct ObligationBinding {
    id: String,
    kind: String,
    source_path: String,
    source_sha256: String,
    identity_sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct WorkSourceBinding {
    path: String,
    sha256: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct EnvironmentBinding {
    platform: String,
    architecture: String,
    inherited_environment_policy: String,
    hashed_environment: Vec<(String, String)>,
    cargo_target_dir_sha256: String,
    temporary_directory_sha256: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct GateObservation {
    id: String,
    argv: Vec<String>,
    disposition: String,
    started_at_unix_ms: Option<u64>,
    completed_at_unix_ms: Option<u64>,
    elapsed_ms: Option<u64>,
    exit_code: Option<i32>,
    signal: Option<i32>,
    termination: String,
    stdout: Option<LogArtifact>,
    stderr: Option<LogArtifact>,
    detail: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct LogArtifact {
    path: String,
    sha256: String,
    captured_bytes: u64,
    observed_bytes: u64,
    truncated: bool,
}

#[derive(Debug)]
struct StreamCapture {
    bytes: Vec<u8>,
    observed_bytes: u64,
    truncated: bool,
    error: Option<String>,
}

#[derive(Debug)]
pub(super) struct RunOutput {
    pub(super) summary: serde_json::Value,
    pub(super) passed: bool,
}

pub(super) struct VerificationInputs<'a> {
    pub(super) candidate_root: &'a std::path::Path,
    pub(super) candidate_inventory_path: &'a std::path::Path,
    pub(super) candidate_inventory_sha256: &'a str,
    pub(super) profile_path: &'a std::path::Path,
    pub(super) profile_sha256: &'a str,
    pub(super) projection_path: &'a std::path::Path,
    pub(super) projection_sha256: &'a str,
    pub(super) slice_id: &'a str,
    pub(super) work_version: &'a str,
    pub(super) artifact_dir: &'a std::path::Path,
    pub(super) report_path: &'a std::path::Path,
}

struct ExecutionPaths {
    candidate_root: std::path::PathBuf,
    artifact_dir: std::path::PathBuf,
    report_path: std::path::PathBuf,
    inventory_path: std::path::PathBuf,
    profile_path: std::path::PathBuf,
    projection_path: std::path::PathBuf,
    cancellation_path: Option<std::path::PathBuf>,
    candidate_inventory_sha256: String,
    profile_sha256: String,
    projection_sha256: String,
    slice_id: String,
    work_version: String,
}

struct PreparedExecution {
    paths: ExecutionPaths,
    inventory: super::source::CandidateInventory,
    inventory_digest: String,
    profile: super::profile::VerificationContract,
    profile_file_digest: String,
    work: WorkBinding,
}

struct ExecutionRun {
    started_at_unix_ms: u64,
    run_id: String,
    run_directory: std::path::PathBuf,
    temporary_directory: std::path::PathBuf,
    cargo_target_dir: std::path::PathBuf,
    start: std::time::Instant,
    environment: EnvironmentBinding,
}

struct GateRunResults {
    observations: Vec<GateObservation>,
    has_source_drift: bool,
    is_cancelled: bool,
}

fn resolve_execution_paths(
    inputs: VerificationInputs<'_>,
    cancellation_file: Option<&std::path::Path>,
) -> Result<ExecutionPaths, String> {
    let VerificationInputs {
        candidate_root,
        candidate_inventory_path,
        candidate_inventory_sha256,
        profile_path,
        profile_sha256,
        projection_path,
        projection_sha256,
        slice_id,
        work_version,
        artifact_dir,
        report_path,
    } = inputs;
    let candidate_root = candidate_root
        .canonicalize()
        .map_err(|error| format!("candidate root: {error}"))?;
    if !candidate_root.is_dir() {
        return Err("candidate root must be a directory".to_owned());
    }
    let artifact_dir =
        prepare_external_directory(artifact_dir, &candidate_root, "artifact directory")?;
    let report_path = prepare_report_path(report_path, &candidate_root)?;
    let inventory_path = external_file(
        candidate_inventory_path,
        &candidate_root,
        "candidate inventory",
    )?;
    let profile_path = external_file(profile_path, &candidate_root, "verification profile")?;
    let projection_path = external_file(projection_path, &candidate_root, "work projection")?;
    ensure_distinct_outputs(&artifact_dir, &report_path, &inventory_path, &profile_path)?;
    if projection_path.starts_with(&artifact_dir)
        || projection_path == inventory_path
        || projection_path == profile_path
        || projection_path == report_path
    {
        return Err(
            "work projection must be disjoint from all verification inputs and outputs".to_owned(),
        );
    }
    let cancellation_path = cancellation_file
        .map(|path| prepare_cancellation_path(path, &candidate_root, &artifact_dir))
        .transpose()?;
    if cancellation_path.as_ref().is_some_and(|path| {
        path == &inventory_path
            || path == &profile_path
            || path == &projection_path
            || path == &report_path
    }) {
        return Err(
            "cancellation marker must not overlap another verification input or output".to_owned(),
        );
    }
    Ok(ExecutionPaths {
        candidate_root,
        artifact_dir,
        report_path,
        inventory_path,
        profile_path,
        projection_path,
        cancellation_path,
        candidate_inventory_sha256: candidate_inventory_sha256.to_owned(),
        profile_sha256: profile_sha256.to_owned(),
        projection_sha256: projection_sha256.to_owned(),
        slice_id: slice_id.to_owned(),
        work_version: work_version.to_owned(),
    })
}

fn prepare_execution(
    inputs: VerificationInputs<'_>,
    cancellation_file: Option<&std::path::Path>,
) -> Result<PreparedExecution, String> {
    let paths = resolve_execution_paths(inputs, cancellation_file)?;
    let (inventory_bytes, inventory_digest) = read_pinned_file(
        &paths.inventory_path,
        &paths.candidate_inventory_sha256,
        MAX_INVENTORY_BYTES,
        "candidate inventory",
    )?;
    let inventory: super::source::CandidateInventory = serde_json::from_slice(&inventory_bytes)
        .map_err(|error| format!("candidate inventory JSON: {error}"))?;
    inventory.validate()?;
    let (profile_bytes, profile_file_digest) = read_pinned_file(
        &paths.profile_path,
        &paths.profile_sha256,
        MAX_PROFILE_BYTES,
        "verification profile",
    )?;
    let profile = super::profile::parse(&profile_bytes)?;
    let (projection_bytes, projection_file_digest) = read_pinned_file(
        &paths.projection_path,
        &paths.projection_sha256,
        MAX_REPORT_BYTES as u64,
        "work projection",
    )?;
    let work = bind_work(WorkBindingRequest {
        root: &paths.candidate_root,
        projection_bytes: &projection_bytes,
        projection_sha256: &projection_file_digest,
        requested_slice_id: &paths.slice_id,
        requested_work_version: &paths.work_version,
        profile: &profile,
    })?;
    validate_candidate(&paths.candidate_root, &inventory, &profile)?;
    Ok(PreparedExecution {
        paths,
        inventory,
        inventory_digest,
        profile,
        profile_file_digest,
        work,
    })
}

#[allow(unknown_lints, ambient_clock)] // Run timestamps and elapsed-time evidence start at execution setup.
fn prepare_execution_run(prepared: &PreparedExecution) -> Result<ExecutionRun, String> {
    let started_at_unix_ms = unix_ms()?;
    let run_id = run_id(started_at_unix_ms);
    let run_directory = prepared.paths.artifact_dir.join(&run_id);
    std::fs::create_dir(&run_directory)
        .map_err(|error| format!("create run artifact directory: {error}"))?;
    let temporary_directory = run_directory.join("tmp");
    let cargo_target_dir = run_directory.join("target");
    std::fs::create_dir(&temporary_directory)
        .map_err(|error| format!("create temporary directory: {error}"))?;
    std::fs::create_dir(&cargo_target_dir)
        .map_err(|error| format!("create Cargo target directory: {error}"))?;
    let start = std::time::Instant::now();
    let environment = environment_binding(&cargo_target_dir, &temporary_directory);
    Ok(ExecutionRun {
        started_at_unix_ms,
        run_id,
        run_directory,
        temporary_directory,
        cargo_target_dir,
        start,
        environment,
    })
}

pub(crate) fn execute(
    inputs: VerificationInputs<'_>,
    cancellation_file: Option<&std::path::Path>,
) -> Result<RunOutput, String> {
    let prepared = prepare_execution(inputs, cancellation_file)?;
    let run = prepare_execution_run(&prepared)?;
    let results = run_profile_gates(&prepared, &run);
    let observation = build_observation(&prepared, &run, results)?;
    write_observation(&prepared.paths.report_path, &observation)
}

struct GateStep {
    observation: GateObservation,
    stop_after: Option<&'static str>,
    has_source_drift: bool,
    is_cancelled: bool,
}

fn run_profile_gates(prepared: &PreparedExecution, run: &ExecutionRun) -> GateRunResults {
    let gates = &prepared.profile.gates;
    let mut results = Vec::with_capacity(gates.len());
    let mut has_source_drift = false;
    let mut is_cancelled = false;
    for (index, gate) in gates.iter().enumerate() {
        let step = match preflight_gate(prepared, gate) {
            Some(step) => step,
            None => execute_gate_step(prepared, run, gate),
        };
        has_source_drift |= step.has_source_drift;
        is_cancelled |= step.is_cancelled;
        results.push(step.observation);
        if let Some(disposition) = step.stop_after {
            append_not_run(gates, &mut results, index + 1, disposition);
            break;
        }
    }
    if validate_candidate(
        &prepared.paths.candidate_root,
        &prepared.inventory,
        &prepared.profile,
    )
    .is_err()
    {
        has_source_drift = true;
    }
    if has_source_drift {
        let first_missing = results.len();
        append_not_run(
            gates,
            &mut results,
            first_missing,
            "not-run-after-source-drift",
        );
    }
    GateRunResults {
        observations: results,
        has_source_drift,
        is_cancelled,
    }
}

fn preflight_gate(prepared: &PreparedExecution, gate: &super::profile::Gate) -> Option<GateStep> {
    match cancellation_requested(prepared.paths.cancellation_path.as_deref()) {
        Ok(true) => {
            return Some(GateStep {
                observation: not_run(gate, "not-run-cancelled"),
                stop_after: Some("not-run-cancelled"),
                has_source_drift: false,
                is_cancelled: true,
            });
        }
        Ok(false) => {}
        Err(detail) => {
            return Some(GateStep {
                observation: not_run(gate, &format!("runner-error:cancellation:{detail}")),
                stop_after: Some("not-run-after-cancellation-error"),
                has_source_drift: false,
                is_cancelled: false,
            });
        }
    }
    if check_external_pins([
        PinnedInput {
            path: &prepared.paths.inventory_path,
            sha256: &prepared.paths.candidate_inventory_sha256,
            max_bytes: MAX_INVENTORY_BYTES,
            label: "candidate inventory",
        },
        PinnedInput {
            path: &prepared.paths.profile_path,
            sha256: &prepared.paths.profile_sha256,
            max_bytes: MAX_PROFILE_BYTES,
            label: "verification profile",
        },
        PinnedInput {
            path: &prepared.paths.projection_path,
            sha256: &prepared.paths.projection_sha256,
            max_bytes: MAX_REPORT_BYTES as u64,
            label: "work projection",
        },
    ])
    .is_err()
    {
        return Some(GateStep {
            observation: not_run(gate, "external-input-drift"),
            stop_after: Some("not-run-after-source-drift"),
            has_source_drift: true,
            is_cancelled: false,
        });
    }
    if validate_candidate_source(&prepared.paths.candidate_root, &prepared.inventory).is_err() {
        return Some(GateStep {
            observation: not_run(gate, "source-drift-before-gate"),
            stop_after: Some("not-run-after-source-drift"),
            has_source_drift: true,
            is_cancelled: false,
        });
    }
    if let Some(detail) = unavailable_gate_detail(gate) {
        return Some(GateStep {
            observation: not_run_with_detail(gate, "unavailable-platform", detail),
            stop_after: None,
            has_source_drift: false,
            is_cancelled: false,
        });
    }
    None
}

#[allow(unknown_lints, ambient_env)] // the preflight checks the operator's PATH for the display tools
fn unavailable_gate_detail(gate: &super::profile::Gate) -> Option<&'static str> {
    unavailable_gate_detail_for_path(gate, std::env::var_os("PATH").as_deref())
}

fn unavailable_gate_detail_for_path(
    gate: &super::profile::Gate,
    search_path: Option<&std::ffi::OsStr>,
) -> Option<&'static str> {
    if gate.id == "kernel-proofs"
        && (std::env::consts::OS != "linux" || std::env::consts::ARCH != "x86_64")
    {
        Some("kernel proof replay is only available on x86_64-linux")
    } else if gate.id == "native-ui" && std::env::consts::OS != "linux" {
        Some("native UI gate is only available on Linux/X11")
    } else if gate.id == "native-ui" && !missing_native_ui_tools(search_path).is_empty() {
        Some("native UI gate requires Nix-provided Xvfb, xvfb-run, and xdotool on PATH")
    } else if !cfg!(unix) {
        Some("the local runner requires Unix process-group termination and reaping")
    } else {
        None
    }
}

/// Gates whose scripts exit with [`UNAVAILABLE_EXIT_CODE`] when the host lacks
/// their infrastructure (no Nix, no display server) rather than when the
/// candidate fails. Any other gate's exit 77 stays a failure.
const UNAVAILABLE_REPORTING_GATES: [&str; 2] = ["native-ui", "installed-package"];

/// The conventional "skipped: requirement unavailable" exit status.
const UNAVAILABLE_EXIT_CODE: i32 = 77;

/// The unavailability a gate reported for its host, if it reported one: only
/// the gates in [`UNAVAILABLE_REPORTING_GATES`], only through
/// [`UNAVAILABLE_EXIT_CODE`], with the first stderr line as the reason.
fn reported_unavailable(
    gate: &super::profile::Gate,
    exit_code: Option<i32>,
    stderr: &StreamCapture,
) -> Option<String> {
    if exit_code != Some(UNAVAILABLE_EXIT_CODE)
        || !UNAVAILABLE_REPORTING_GATES.contains(&gate.id.as_str())
    {
        return None;
    }
    let reason = String::from_utf8_lossy(&stderr.bytes)
        .lines()
        .find(|line| !line.trim().is_empty())
        .map_or_else(
            || "the gate reported its infrastructure unavailable".to_owned(),
            |line| line.trim().chars().take(240).collect(),
        );
    Some(reason)
}

fn missing_native_ui_tools(search_path: Option<&std::ffi::OsStr>) -> Vec<&'static str> {
    const REQUIRED_TOOLS: &[&str] = &["Xvfb", "xvfb-run", "xdotool"];
    let search_path = search_path.unwrap_or_else(|| std::ffi::OsStr::new(""));
    REQUIRED_TOOLS
        .iter()
        .copied()
        .filter(|tool| !native_ui_tool_is_executable(search_path, tool))
        .collect()
}

fn native_ui_tool_is_executable(search_path: &std::ffi::OsStr, tool: &str) -> bool {
    std::env::split_paths(search_path).any(|directory| {
        let Ok(metadata) = std::fs::metadata(directory.join(tool)) else {
            return false;
        };
        if !metadata.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

fn execute_gate_step(
    prepared: &PreparedExecution,
    run: &ExecutionRun,
    gate: &super::profile::Gate,
) -> GateStep {
    let observation = match run_gate(
        gate,
        GateExecution {
            candidate_root: &prepared.paths.candidate_root,
            run_directory: &run.run_directory,
            run_id: &run.run_id,
            cargo_target_dir: &run.cargo_target_dir,
            temporary_directory: &run.temporary_directory,
            cancellation_file: prepared.paths.cancellation_path.as_deref(),
        },
    ) {
        Ok(value) => value,
        Err(detail) => {
            return GateStep {
                observation: GateObservation {
                    detail: Some(detail),
                    ..not_run(gate, "runner-error")
                },
                stop_after: Some("not-run-after-runner-error"),
                has_source_drift: false,
                is_cancelled: false,
            };
        }
    };
    if validate_candidate(
        &prepared.paths.candidate_root,
        &prepared.inventory,
        &prepared.profile,
    )
    .is_err()
    {
        return GateStep {
            observation: GateObservation {
                disposition: "source-drift-after-gate".to_owned(),
                detail: Some(
                    "candidate source inventory changed while the gate executed".to_owned(),
                ),
                ..observation
            },
            stop_after: Some("not-run-after-source-drift"),
            has_source_drift: true,
            is_cancelled: false,
        };
    }
    gate_step_after_execution(observation)
}

fn gate_step_after_execution(observation: GateObservation) -> GateStep {
    if observation.disposition.starts_with("runner-error") {
        return GateStep {
            observation,
            stop_after: Some("not-run-after-runner-error"),
            has_source_drift: false,
            is_cancelled: false,
        };
    }
    if gate_requires_unconfirmed_termination(&observation) {
        return GateStep {
            observation: GateObservation {
                detail: Some(
                    "gate worker termination is not confirmed; later gates were not started"
                        .to_owned(),
                ),
                ..observation
            },
            stop_after: Some("not-run-after-unconfirmed-termination"),
            has_source_drift: false,
            is_cancelled: false,
        };
    }
    let is_cancelled = observation.disposition == "cancelled";
    GateStep {
        observation,
        stop_after: is_cancelled.then_some("not-run-cancelled"),
        has_source_drift: false,
        is_cancelled,
    }
}

fn gate_requires_unconfirmed_termination(observation: &GateObservation) -> bool {
    let is_termination_required = matches!(
        observation.disposition.as_str(),
        "timed-out" | "output-limit" | "cancelled" | "process-error" | "output-read-error"
    ) || observation
        .disposition
        .starts_with("runner-error:cancellation");
    let is_teardown_uncertain = !observation
        .termination
        .starts_with("process-group-killed-and-reaped")
        || observation.termination.contains("unresolved")
        || observation.termination.contains("unknown");
    is_termination_required && is_teardown_uncertain
}

fn append_not_run(
    gates: &[super::profile::Gate],
    observations: &mut Vec<GateObservation>,
    start: usize,
    disposition: &str,
) {
    observations.extend(
        gates
            .iter()
            .skip(start)
            .map(|gate| not_run(gate, disposition)),
    );
}

fn build_observation(
    prepared: &PreparedExecution,
    run: &ExecutionRun,
    mut results: GateRunResults,
) -> Result<Observation, String> {
    if validate_candidate(
        &prepared.paths.candidate_root,
        &prepared.inventory,
        &prepared.profile,
    )
    .is_err()
    {
        results.has_source_drift = true;
    }
    let status = observation_status(
        &results.observations,
        StatusConditions {
            has_source_drift: results.has_source_drift,
            is_cancelled: results.is_cancelled,
        },
    );
    let elapsed_ms = elapsed_millis(run.start);
    let completed_at_unix_ms = run.started_at_unix_ms.saturating_add(elapsed_ms);
    let inventory = &prepared.inventory;
    Ok(Observation {
        schema: "mneme.local-verification-observation".to_owned(),
        version: 1,
        run_id: run.run_id.clone(),
        status: status.to_owned(),
        started_at_unix_ms: run.started_at_unix_ms,
        completed_at_unix_ms,
        elapsed_ms,
        repository: inventory.repository.clone(),
        base_commit: inventory.base_commit.clone(),
        candidate_commit: inventory.candidate_commit.clone(),
        candidate_tree: inventory.candidate_tree.clone(),
        capture_reference: inventory.capture_reference.clone(),
        capture_authority: "caller-supplied-reference-not-verified-by-mneme".to_owned(),
        source_fingerprint: inventory.source_fingerprint.clone(),
        candidate_inventory_sha256: prepared.inventory_digest.clone(),
        work: prepared.work.clone(),
        profile_id: prepared.profile.id.clone(),
        profile_digest: prepared.profile.digest.clone(),
        profile_file_sha256: prepared.profile_file_digest.clone(),
        environment: run.environment.clone(),
        gates: results.observations,
        accepted: false,
        authority: "local-observation-only".to_owned(),
        acceptance_receipt: None,
    })
}

fn write_observation(
    report_path: &std::path::Path,
    observation: &Observation,
) -> Result<RunOutput, String> {
    let mut report_bytes = serde_json::to_vec_pretty(observation)
        .map_err(|error| format!("verification observation serialization: {error}"))?;
    report_bytes.push(b'\n');
    if report_bytes.len() > MAX_REPORT_BYTES {
        return Err(format!(
            "verification report exceeds {MAX_REPORT_BYTES} bytes"
        ));
    }
    write_new_file(report_path, &report_bytes)?;
    let report_digest = hash_bytes(&report_bytes);
    let summary = serde_json::json!({
        "schema": "mneme.local-verification-result.v1",
        "status": observation.status,
        "report": report_path.display().to_string(),
        "reportSha256": report_digest,
        "candidateCommit": observation.candidate_commit,
        "candidateTree": observation.candidate_tree,
        "captureAuthority": observation.capture_authority,
        "candidateSourceFingerprint": observation.source_fingerprint,
        "sliceId": observation.work.slice_id,
        "workVersion": observation.work.work_version,
        "workProjectionSha256": observation.work.projection_sha256,
        "workReadiness": observation.work.readiness,
        "profileId": observation.profile_id,
        "profileDigest": observation.profile_digest,
        "gateCount": observation.gates.len(),
        "accepted": false,
        "authority": "local-observation-only",
        "acceptanceReceipt": null,
    });
    Ok(RunOutput {
        passed: observation.status == "passed",
        summary,
    })
}

struct CheckPaths {
    candidate_root: std::path::PathBuf,
    artifact_dir: std::path::PathBuf,
    report_path: std::path::PathBuf,
    inventory_path: std::path::PathBuf,
    profile_path: std::path::PathBuf,
    projection_path: std::path::PathBuf,
}

struct CheckContext {
    paths: CheckPaths,
    report_digest: String,
    inventory: super::source::CandidateInventory,
    inventory_digest: String,
    profile: super::profile::VerificationContract,
    profile_file_digest: String,
    work: WorkBinding,
    observation: Observation,
}

fn resolve_check_paths(inputs: &VerificationInputs<'_>) -> Result<CheckPaths, String> {
    let candidate_root = inputs
        .candidate_root
        .canonicalize()
        .map_err(|error| format!("candidate root: {error}"))?;
    let artifact_dir = inputs
        .artifact_dir
        .canonicalize()
        .map_err(|error| format!("artifact directory: {error}"))?;
    let report_path = inputs
        .report_path
        .canonicalize()
        .map_err(|error| format!("verification report: {error}"))?;
    let inventory_path = external_file(
        inputs.candidate_inventory_path,
        &candidate_root,
        "candidate inventory",
    )?;
    let profile_path = external_file(inputs.profile_path, &candidate_root, "verification profile")?;
    let projection_path =
        external_file(inputs.projection_path, &candidate_root, "work projection")?;
    let has_overlapping_paths = report_path.starts_with(&artifact_dir)
        || inventory_path.starts_with(&artifact_dir)
        || profile_path.starts_with(&artifact_dir)
        || projection_path.starts_with(&artifact_dir)
        || inventory_path == profile_path
        || inventory_path == projection_path
        || profile_path == projection_path
        || report_path == inventory_path
        || report_path == profile_path
        || report_path == projection_path;
    if has_overlapping_paths {
        return Err(
            "report, artifact, inventory, projection, and profile paths must not overlap"
                .to_owned(),
        );
    }
    if artifact_dir.starts_with(&candidate_root) || report_path.starts_with(&candidate_root) {
        return Err("report and artifact paths must remain outside the candidate tree".to_owned());
    }
    Ok(CheckPaths {
        candidate_root,
        artifact_dir,
        report_path,
        inventory_path,
        profile_path,
        projection_path,
    })
}

fn load_check_context(
    inputs: VerificationInputs<'_>,
    report_sha256: &str,
) -> Result<CheckContext, String> {
    let paths = resolve_check_paths(&inputs)?;
    let (inventory_bytes, inventory_digest) = read_pinned_file(
        &paths.inventory_path,
        inputs.candidate_inventory_sha256,
        MAX_INVENTORY_BYTES,
        "candidate inventory",
    )?;
    let inventory: super::source::CandidateInventory = serde_json::from_slice(&inventory_bytes)
        .map_err(|error| format!("candidate inventory JSON: {error}"))?;
    inventory.validate()?;
    let (profile_bytes, profile_file_digest) = read_pinned_file(
        &paths.profile_path,
        inputs.profile_sha256,
        MAX_PROFILE_BYTES,
        "verification profile",
    )?;
    let profile = super::profile::parse(&profile_bytes)?;
    let (projection_bytes, projection_digest) = read_pinned_file(
        &paths.projection_path,
        inputs.projection_sha256,
        MAX_REPORT_BYTES as u64,
        "work projection",
    )?;
    let work = bind_work(WorkBindingRequest {
        root: &paths.candidate_root,
        projection_bytes: &projection_bytes,
        projection_sha256: &projection_digest,
        requested_slice_id: inputs.slice_id,
        requested_work_version: inputs.work_version,
        profile: &profile,
    })?;
    let (report_bytes, report_digest) = read_pinned_file(
        &paths.report_path,
        report_sha256,
        MAX_REPORT_BYTES as u64,
        "verification report",
    )?;
    let observation: Observation = serde_json::from_slice(&report_bytes)
        .map_err(|error| format!("verification report JSON: {error}"))?;
    Ok(CheckContext {
        paths,
        report_digest,
        inventory,
        inventory_digest,
        profile,
        profile_file_digest,
        work,
        observation,
    })
}

pub(crate) fn check(
    inputs: VerificationInputs<'_>,
    report_sha256: &str,
) -> Result<serde_json::Value, String> {
    let context = load_check_context(inputs, report_sha256)?;
    let mut errors = validate_check_context(&context);
    validate_passing_report(&context.observation, &context.profile, &mut errors);
    let integrity = if errors.is_empty() {
        "valid"
    } else {
        "invalid"
    };
    let observation = &context.observation;
    Ok(serde_json::json!({
        "schema": "mneme.local-verification-integrity.v1",
        "integrity": integrity,
        "errors": errors,
        "reportSha256": context.report_digest,
        "status": observation.status,
        "candidateCommit": observation.candidate_commit,
        "candidateTree": observation.candidate_tree,
        "sourceFingerprint": observation.source_fingerprint,
        "sliceId": observation.work.slice_id,
        "workVersion": observation.work.work_version,
        "workProjectionSha256": observation.work.projection_sha256,
        "workReadiness": observation.work.readiness,
        "profileId": observation.profile_id,
        "profileDigest": observation.profile_digest,
        "accepted": false,
        "authority": "local-observation-only",
        "acceptanceReceipt": null,
    }))
}

fn validate_check_context(context: &CheckContext) -> Vec<String> {
    let mut errors = Vec::with_capacity(2 * super::profile::MAX_GATE_COUNT + 6);
    validate_report_identity(context, &mut errors);
    validate_gate_evidence(context, &mut errors);
    validate_runner_metadata(context, &mut errors);
    if validate_candidate(
        &context.paths.candidate_root,
        &context.inventory,
        &context.profile,
    )
    .is_err()
    {
        errors.push("candidate source or profile input drifted after verification".to_owned());
    }
    errors
}

fn validate_report_identity(context: &CheckContext, errors: &mut Vec<String>) {
    let observation = &context.observation;
    if observation.schema != "mneme.local-verification-observation"
        || observation.version != 1
        || observation.accepted
        || observation.authority != "local-observation-only"
        || observation.acceptance_receipt.is_some()
    {
        errors.push("report schema or local-only authority boundary is invalid".to_owned());
    }
    let has_invalid_run_identity = observation.run_id.is_empty()
        || observation.run_id.len() > 128
        || !observation
            .run_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
        || observation.completed_at_unix_ms < observation.started_at_unix_ms
        || observation.elapsed_ms
            > observation
                .completed_at_unix_ms
                .saturating_sub(observation.started_at_unix_ms);
    if has_invalid_run_identity {
        errors.push("report run identity or timing fields are invalid".to_owned());
    }
    let inventory = &context.inventory;
    let profile = &context.profile;
    if observation.candidate_inventory_sha256 != context.inventory_digest
        || observation.profile_file_sha256 != context.profile_file_digest
        || observation.profile_id != profile.id
        || observation.profile_digest != profile.digest
        || observation.source_fingerprint != inventory.source_fingerprint
        || observation.candidate_commit != inventory.candidate_commit
        || observation.candidate_tree != inventory.candidate_tree
        || observation.base_commit != inventory.base_commit
        || observation.capture_reference != inventory.capture_reference
        || observation.capture_authority != "caller-supplied-reference-not-verified-by-mneme"
        || observation.work != context.work
    {
        errors.push(
            "report candidate/profile identities differ from the pinned input files".to_owned(),
        );
    }
}

fn validate_gate_evidence(context: &CheckContext, errors: &mut Vec<String>) {
    let observation = &context.observation;
    if observation.gates.len() != context.profile.gates.len() {
        errors.push("report gate count differs from the selected profile".to_owned());
        return;
    }
    for (record, gate) in observation.gates.iter().zip(&context.profile.gates) {
        if record.id != gate.id || record.argv != gate.argv {
            errors.push(format!(
                "report gate {} does not match the immutable profile",
                record.id
            ));
        }
        if !validate_gate_logs(&context.paths.artifact_dir, record, gate) {
            errors.push(format!(
                "report logs for gate {} are missing, changed, or oversized",
                record.id
            ));
        }
    }
}

fn validate_runner_metadata(context: &CheckContext, errors: &mut Vec<String>) {
    let observation = &context.observation;
    let artifact_dir = &context.paths.artifact_dir;
    let expected_environment = environment_binding(
        &artifact_dir.join(&observation.run_id).join("target"),
        &artifact_dir.join(&observation.run_id).join("tmp"),
    );
    if observation.environment != expected_environment {
        errors.push(
            "runner platform or hashed environment differs from the recorded execution".to_owned(),
        );
    }
    let expected_status = observation_status(
        &observation.gates,
        StatusConditions {
            has_source_drift: observation.status == "source-drift",
            is_cancelled: observation.status == "cancelled",
        },
    );
    if observation.status != expected_status {
        errors.push("report status is inconsistent with its gate dispositions".to_owned());
    }
}

fn validate_passing_report(
    observation: &Observation,
    profile: &super::profile::VerificationContract,
    errors: &mut Vec<String>,
) {
    let is_every_gate_passing = observation.status == "passed"
        && observation.gates.len() == profile.gates.len()
        && observation.gates.iter().all(|gate| {
            gate.disposition == "passed"
                && gate.exit_code == Some(0)
                && gate.signal.is_none()
                && gate.termination == "natural-exit"
                && gate.stdout.as_ref().is_some_and(|log| !log.truncated)
                && gate.stderr.as_ref().is_some_and(|log| !log.truncated)
        });
    if observation.status == "passed" && (!errors.is_empty() || !is_every_gate_passing) {
        errors.push("a passing report contains failed, missing, or tampered evidence".to_owned());
    }
}

fn validate_candidate(
    root: &std::path::Path,
    inventory: &super::source::CandidateInventory,
    profile: &super::profile::VerificationContract,
) -> Result<(), String> {
    inventory.validate()?;
    validate_git_candidate(root, inventory)?;
    validate_candidate_source(root, inventory)?;
    super::profile::validate_candidate_inputs(root, profile)?;
    Ok(())
}

fn validate_candidate_source(
    root: &std::path::Path,
    inventory: &super::source::CandidateInventory,
) -> Result<(), String> {
    let (fingerprint, entries) = super::source::scan_candidate_root(root)?;
    if fingerprint != inventory.source_fingerprint || entries != inventory.entries {
        return Err(
            "candidate source inventory differs from the immutable captured inventory".to_owned(),
        );
    }
    Ok(())
}

struct WorkBindingRequest<'a> {
    root: &'a std::path::Path,
    projection_bytes: &'a [u8],
    projection_sha256: &'a str,
    requested_slice_id: &'a str,
    requested_work_version: &'a str,
    profile: &'a super::profile::VerificationContract,
}

struct WorkBindingDetails {
    plan_sha256: String,
    slice_id: String,
    work_version: String,
    change: String,
    capability: String,
    task: String,
    task_sha256: String,
    mapping_sha256: String,
    package_path: String,
    readiness: String,
    obligation_ids: Vec<String>,
    obligations: Vec<ObligationBinding>,
    prerequisites: Vec<PrerequisiteBinding>,
    source_files: Vec<WorkSourceBinding>,
    slice_profile_id: String,
    slice_profile_digest: String,
}

struct WorkIdentity {
    plan_sha256: String,
    slice_id: String,
    work_version: String,
    change: String,
    capability: String,
    task: String,
    task_sha256: String,
    mapping_sha256: String,
    package_path: String,
    readiness: String,
    obligation_ids: Vec<String>,
    slice_profile_id: String,
    slice_profile_digest: String,
}

fn bind_work(request: WorkBindingRequest<'_>) -> Result<WorkBinding, String> {
    let projection = load_work_projection(
        request.root,
        request.projection_bytes,
        request.projection_sha256,
    )?;
    let slice = selected_work_slice(
        &projection,
        request.requested_slice_id,
        request.requested_work_version,
        request.profile,
    )?;
    let details = parse_work_details(&projection, slice)?;
    Ok(WorkBinding {
        projection_sha256: request.projection_sha256.to_owned(),
        projection_version: 3,
        plan_sha256: details.plan_sha256,
        slice_id: details.slice_id,
        work_version: details.work_version,
        change: details.change,
        capability: details.capability,
        task: details.task,
        task_sha256: details.task_sha256,
        mapping_sha256: details.mapping_sha256,
        package_path: details.package_path,
        readiness: details.readiness,
        obligation_ids: details.obligation_ids,
        obligations: details.obligations,
        prerequisites: details.prerequisites,
        source_files: details.source_files,
        slice_profile_id: details.slice_profile_id,
        slice_profile_digest: details.slice_profile_digest,
    })
}

fn load_work_projection(
    root: &std::path::Path,
    projection_bytes: &[u8],
    projection_sha256: &str,
) -> Result<serde_json::Value, String> {
    let (projection, is_valid) = super::projection::project(root);
    if !is_valid {
        return Err(format!(
            "candidate work projection is invalid: {}",
            projection["diagnostics"]
        ));
    }
    if projection["schema"] != "mneme.openspec-work-projection"
        || projection["version"] != 3
        || projection["status"] != "projected"
        || projection["acceptance"]["authority"] != "Kiln candidate-verification executor"
        || projection["acceptance"]["status"] != "unavailable"
    {
        return Err("candidate projection schema or acceptance boundary is unsupported".to_owned());
    }
    let mut expected_bytes = serde_json::to_vec_pretty(&projection)
        .map_err(|error| format!("candidate work projection serialization: {error}"))?;
    expected_bytes.push(b'\n');
    if expected_bytes != projection_bytes || hash_bytes(&expected_bytes) != projection_sha256 {
        return Err(
            "pinned work projection does not exactly match current candidate source".to_owned(),
        );
    }
    Ok(projection)
}

fn selected_work_slice<'a>(
    projection: &'a serde_json::Value,
    requested_slice_id: &str,
    requested_work_version: &str,
    profile: &super::profile::VerificationContract,
) -> Result<&'a serde_json::Value, String> {
    let slices = projection["slices"]
        .as_array()
        .ok_or_else(|| "candidate projection has no slice array".to_owned())?;
    let slice = slices
        .iter()
        .find(|slice| slice["id"] == requested_slice_id)
        .ok_or_else(|| {
            format!("candidate projection has no selected slice {requested_slice_id:?}")
        })?;
    if slice["workVersion"] != requested_work_version {
        return Err("selected work version differs from the exact current projection".to_owned());
    }
    let readiness = json_string(slice, "readiness")?;
    if readiness != "ready-for-external-intake"
        || slice["accepted"] != false
        || !slice["acceptanceReceipt"].is_null()
    {
        return Err("selected slice is blocked or claims repository-local acceptance".to_owned());
    }
    let slice_profile_id = json_string(slice, "profileId")?;
    let slice_profile_digest = json_string(slice, "profileSha256")?;
    if profile.name != super::profile::VerificationMode::FullProduct
        && (slice_profile_id != profile.id || slice_profile_digest != profile.digest)
    {
        return Err(
            "execution profile differs from the selected slice's admitted profile".to_owned(),
        );
    }
    Ok(slice)
}

fn parse_work_details(
    projection: &serde_json::Value,
    slice: &serde_json::Value,
) -> Result<WorkBindingDetails, String> {
    let identity = parse_work_identity(projection, slice)?;
    let prerequisites = parse_work_prerequisites(slice)?;
    let source_files = parse_work_source_files(slice)?;
    let obligations = parse_work_obligations(projection, &identity.obligation_ids)?;
    validate_work_digests(&identity, &source_files, &obligations)?;
    Ok(WorkBindingDetails {
        plan_sha256: identity.plan_sha256,
        slice_id: identity.slice_id,
        work_version: identity.work_version,
        change: identity.change,
        capability: identity.capability,
        task: identity.task,
        task_sha256: identity.task_sha256,
        mapping_sha256: identity.mapping_sha256,
        package_path: identity.package_path,
        readiness: identity.readiness,
        obligation_ids: identity.obligation_ids,
        obligations,
        prerequisites,
        source_files,
        slice_profile_id: identity.slice_profile_id,
        slice_profile_digest: identity.slice_profile_digest,
    })
}

fn parse_work_identity(
    projection: &serde_json::Value,
    slice: &serde_json::Value,
) -> Result<WorkIdentity, String> {
    let plan_sha256 = json_string(projection, "planSha256")?;
    let slice_id = json_string(slice, "id")?;
    let work_version = json_string(slice, "workVersion")?;
    let change = json_string(slice, "change")?;
    let capability = json_string(slice, "capability")?;
    let task = json_string(slice, "task")?;
    let task_sha256 = json_string(slice, "taskSha256")?;
    let mapping_sha256 = json_string(slice, "mappingSha256")?;
    let package_path = json_string(slice, "packagePath")?;
    let obligation_ids = json_string_array(slice, "obligationIds")?;
    let readiness = json_string(slice, "readiness")?.to_owned();
    let slice_profile_id = json_string(slice, "profileId")?.to_owned();
    let slice_profile_digest = json_string(slice, "profileSha256")?.to_owned();
    Ok(WorkIdentity {
        plan_sha256: plan_sha256.to_owned(),
        slice_id: slice_id.to_owned(),
        work_version: work_version.to_owned(),
        change: change.to_owned(),
        capability: capability.to_owned(),
        task: task.to_owned(),
        task_sha256: task_sha256.to_owned(),
        mapping_sha256: mapping_sha256.to_owned(),
        package_path: package_path.to_owned(),
        readiness,
        obligation_ids,
        slice_profile_id,
        slice_profile_digest,
    })
}

fn parse_work_prerequisites(slice: &serde_json::Value) -> Result<Vec<PrerequisiteBinding>, String> {
    let prerequisites = json_object_array(slice, "prerequisites")?
        .iter()
        .map(|entry| {
            let trusted_receipt = entry["trustedReceipt"].as_str().map(str::to_owned);
            let prerequisite = PrerequisiteBinding {
                change: json_string(entry, "change")?.to_owned(),
                task: json_string(entry, "task")?.to_owned(),
                expected_work_version: json_string(entry, "expectedWorkVersion")?.to_owned(),
                trusted_receipt,
                status: json_string(entry, "status")?.to_owned(),
            };
            if prerequisite.trusted_receipt.is_some()
                || prerequisite.status != "trusted-receipt-unavailable"
                || !super::source::is_hex_digest(&prerequisite.expected_work_version, 64)
            {
                return Err(
                    "repository projection contains a forged prerequisite receipt".to_owned(),
                );
            }
            Ok(prerequisite)
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(prerequisites)
}

fn parse_work_source_files(slice: &serde_json::Value) -> Result<Vec<WorkSourceBinding>, String> {
    let source_files = json_object_array(slice, "sourceFiles")?
        .iter()
        .map(|entry| {
            Ok(WorkSourceBinding {
                path: json_string(entry, "path")?.to_owned(),
                sha256: json_string(entry, "sha256")?.to_owned(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(source_files)
}

fn parse_work_obligations(
    projection: &serde_json::Value,
    obligation_ids: &[String],
) -> Result<Vec<ObligationBinding>, String> {
    let mut available = std::collections::BTreeMap::new();
    for obligation in json_object_array(projection, "baselineObligations")? {
        insert_obligation(&mut available, obligation)?;
    }
    for change_package in json_object_array(projection, "changes")? {
        for obligation in json_object_array(change_package, "obligations")? {
            insert_obligation(&mut available, obligation)?;
        }
    }
    let obligations = obligation_ids
        .iter()
        .map(|id| {
            available.get(id).cloned().ok_or_else(|| {
                format!("selected slice obligation {id} has no projected source identity")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(obligations)
}

fn validate_work_digests(
    identity: &WorkIdentity,
    source_files: &[WorkSourceBinding],
    obligations: &[ObligationBinding],
) -> Result<(), String> {
    if !super::source::is_hex_digest(&identity.plan_sha256, 64)
        || !super::source::is_hex_digest(&identity.task_sha256, 64)
        || !super::source::is_hex_digest(&identity.mapping_sha256, 64)
        || !super::source::is_hex_digest(&identity.slice_profile_digest, 64)
        || source_files.is_empty()
        || obligations.is_empty()
        || source_files
            .iter()
            .any(|entry| !super::source::is_hex_digest(&entry.sha256, 64))
        || obligations.iter().any(|entry| {
            !super::source::is_hex_digest(&entry.source_sha256, 64)
                || !super::source::is_hex_digest(&entry.identity_sha256, 64)
        })
    {
        return Err(
            "selected slice has incomplete or malformed source/task/spec/profile digests"
                .to_owned(),
        );
    }
    Ok(())
}

fn json_string<'a>(value: &'a serde_json::Value, name: &str) -> Result<&'a str, String> {
    value[name]
        .as_str()
        .ok_or_else(|| format!("projected work field {name} is not a string"))
}

fn json_string_array(value: &serde_json::Value, name: &str) -> Result<Vec<String>, String> {
    let values = value[name]
        .as_array()
        .ok_or_else(|| format!("projected work field {name} is not an array"))?;
    let mut output = values
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("projected work field {name} has a non-string element"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    output.sort();
    if output.is_empty() || output.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(format!(
            "projected work field {name} is empty or duplicated"
        ));
    }
    Ok(output)
}

fn json_object_array<'a>(
    value: &'a serde_json::Value,
    name: &str,
) -> Result<&'a [serde_json::Value], String> {
    value[name]
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("projected work field {name} is not an array"))
}

fn insert_obligation(
    output: &mut std::collections::BTreeMap<String, ObligationBinding>,
    value: &serde_json::Value,
) -> Result<(), String> {
    let binding = ObligationBinding {
        id: json_string(value, "id")?.to_owned(),
        kind: json_string(value, "kind")?.to_owned(),
        source_path: json_string(value, "sourcePath")?.to_owned(),
        source_sha256: json_string(value, "sourceSha256")?.to_owned(),
        identity_sha256: json_string(value, "identitySha256")?.to_owned(),
    };
    if output.insert(binding.id.clone(), binding).is_some() {
        return Err("projection contains a duplicate obligation identity".to_owned());
    }
    Ok(())
}

fn validate_git_candidate(
    root: &std::path::Path,
    inventory: &super::source::CandidateInventory,
) -> Result<(), String> {
    let commit = git_text(root, &["rev-parse", "HEAD"])?;
    let tree = git_text(root, &["rev-parse", "HEAD^{tree}"])?;
    if commit.trim() != inventory.candidate_commit || tree.trim() != inventory.candidate_tree {
        return Err(
            "candidate Git commit/tree differs from the pinned inventory identity".to_owned(),
        );
    }
    let base_revision = format!("{}^{{commit}}", inventory.base_commit);
    let base = git_text(root, &["rev-parse", &base_revision])?;
    if base.trim() != inventory.base_commit {
        return Err(
            "candidate base commit does not resolve to the pinned inventory identity".to_owned(),
        );
    }
    git_bytes(
        root,
        &[
            "merge-base",
            "--is-ancestor",
            &inventory.base_commit,
            &inventory.candidate_commit,
        ],
    )
    .map(|_| ())?;
    let status = git_bytes(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    if !status.is_empty() {
        return Err(
            "candidate Git tree is not clean; uncommitted or untracked source cannot be verified"
                .to_owned(),
        );
    }
    let tracked = git_bytes(root, &["ls-files", "-z"])?;
    let tracked = tracked
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| {
            std::str::from_utf8(path)
                .map(str::to_owned)
                .map_err(|_| "candidate Git index contains a non-UTF-8 path".to_owned())
        })
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    let observed = inventory
        .entries
        .iter()
        .map(|entry| match entry {
            super::source::InventoryEntry::File { path, .. }
            | super::source::InventoryEntry::Symlink { path, .. } => path.clone(),
        })
        .collect::<std::collections::BTreeSet<_>>();
    let intentionally_excluded = [
        "docs/implementation-state.json",
        "docs/implementation-progress.md",
    ]
    .into_iter()
    .collect::<std::collections::BTreeSet<_>>();
    if observed.iter().any(|path| !tracked.contains(path))
        || tracked
            .iter()
            .any(|path| !observed.contains(path) && !intentionally_excluded.contains(path.as_str()))
    {
        return Err("candidate source inventory differs from Git-tracked source files or omits a tracked file".to_owned());
    }
    Ok(())
}

fn git_text(root: &std::path::Path, args: &[&str]) -> Result<String, String> {
    let output = git_bytes(root, args)?;
    String::from_utf8(output).map_err(|_| "git returned non-UTF-8 identity output".to_owned())
}

fn git_bytes(root: &std::path::Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = std::process::Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("start git {}: {error}", args.join(" ")))?;
    let mut output = Vec::new();
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "git stdout pipe is unavailable".to_owned())?;
    let limit = u64::try_from(MAX_GIT_OUTPUT_BYTES)
        .map_err(|_| "git output limit is unsupported".to_owned())?
        .checked_add(1)
        .ok_or_else(|| "git output limit is unsupported".to_owned())?;
    let mut limited = stdout.take(limit);
    if let Err(error) = limited.read_to_end(&mut output) {
        let (_, termination) = terminate(&mut child);
        return Err(format!(
            "read git output: {error}; termination={termination}"
        ));
    }
    if output.len() > MAX_GIT_OUTPUT_BYTES {
        let (_, termination) = terminate(&mut child);
        return Err(format!(
            "git {} output exceeds its bound; termination={termination}",
            args.join(" ")
        ));
    }
    let status = child
        .wait()
        .map_err(|error| format!("wait for git: {error}"))?;
    if !status.success() {
        return Err(format!("git {} failed with {}", args.join(" "), status));
    }
    Ok(output)
}

struct GateExecution<'a> {
    candidate_root: &'a std::path::Path,
    run_directory: &'a std::path::Path,
    run_id: &'a str,
    cargo_target_dir: &'a std::path::Path,
    temporary_directory: &'a std::path::Path,
    cancellation_file: Option<&'a std::path::Path>,
}

#[allow(unknown_lints, ambient_clock)] // Gate execution records timestamps and enforces elapsed-time deadlines.
fn run_gate(
    gate: &super::profile::Gate,
    execution: GateExecution<'_>,
) -> Result<GateObservation, String> {
    let timing = GateTiming {
        started_at_unix_ms: unix_ms().ok(),
        start: std::time::Instant::now(),
    };
    let executable = gate
        .argv
        .first()
        .ok_or_else(|| format!("profile gate {} has no executable", gate.id))?;
    let mut command = std::process::Command::new(executable);
    command
        .args(&gate.argv[1..])
        .current_dir(execution.candidate_root)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .env("CARGO_TARGET_DIR", execution.cargo_target_dir)
        .env("TMPDIR", execution.temporary_directory)
        .env("TMP", execution.temporary_directory)
        .env("TEMP", execution.temporary_directory);
    let output_limit = usize::try_from(gate.max_output_bytes)
        .map_err(|_| format!("gate {} output limit exceeds addressable memory", gate.id))?;
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return spawn_error_observation(gate, execution, timing, error);
        }
    };
    run_spawned_gate(gate, execution, timing, output_limit, &mut child)
}

struct GateTiming {
    started_at_unix_ms: Option<u64>,
    start: std::time::Instant,
}

fn spawn_error_observation(
    gate: &super::profile::Gate,
    execution: GateExecution<'_>,
    timing: GateTiming,
    error: std::io::Error,
) -> Result<GateObservation, String> {
    let detail = format!("start {}: {error}", gate.argv.join(" "));
    let stdout = write_log(
        execution.run_directory,
        execution.run_id,
        &gate.id,
        "stdout",
        b"",
    )?;
    let stderr = write_log(
        execution.run_directory,
        execution.run_id,
        &gate.id,
        "stderr",
        detail.as_bytes(),
    )?;
    let elapsed_ms = elapsed_millis(timing.start);
    Ok(GateObservation {
        id: gate.id.clone(),
        argv: gate.argv.clone(),
        disposition: "spawn-error".to_owned(),
        started_at_unix_ms: timing.started_at_unix_ms,
        completed_at_unix_ms: timing
            .started_at_unix_ms
            .map(|started| started.saturating_add(elapsed_ms)),
        elapsed_ms: Some(elapsed_ms),
        exit_code: None,
        signal: None,
        termination: "not-started".to_owned(),
        stdout: Some(stdout),
        stderr: Some(stderr),
        detail: Some(detail),
    })
}

struct CaptureWorkers {
    receiver: std::sync::mpsc::Receiver<(&'static str, StreamCapture)>,
    output_exceeded: std::sync::Arc<std::sync::atomic::AtomicBool>,
    stdout: std::thread::JoinHandle<bool>,
    stderr: std::thread::JoinHandle<bool>,
}

fn start_capture_workers(
    gate: &super::profile::Gate,
    child: &mut std::process::Child,
    output_limit: usize,
) -> Result<CaptureWorkers, String> {
    let stdout = child.stdout.take().ok_or_else(|| {
        let termination = terminate(child);
        format!(
            "gate {} stdout pipe unavailable; termination={termination:?}",
            gate.id
        )
    })?;
    let stderr = child.stderr.take().ok_or_else(|| {
        let termination = terminate(child);
        format!(
            "gate {} stderr pipe unavailable; termination={termination:?}",
            gate.id
        )
    })?;
    let shared_bytes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let output_exceeded = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (sender, receiver) = std::sync::mpsc::sync_channel(2);
    let stdout_handle = start_capture(
        stdout,
        CaptureConfig {
            stream: "stdout",
            limit: output_limit,
            total: std::sync::Arc::clone(&shared_bytes),
            exceeded: std::sync::Arc::clone(&output_exceeded),
            sender: sender.clone(),
        },
    )
    .map_err(|error| {
        let termination = terminate(child);
        format!("start stdout capture: {error}; termination={termination:?}")
    })?;
    let stderr_handle = match start_capture(
        stderr,
        CaptureConfig {
            stream: "stderr",
            limit: output_limit,
            total: std::sync::Arc::clone(&shared_bytes),
            exceeded: std::sync::Arc::clone(&output_exceeded),
            sender,
        },
    ) {
        Ok(handle) => handle,
        Err(error) => {
            let termination = terminate(child);
            let join_error = stdout_handle.join().err().map(|_| "stdout worker panicked");
            return Err(format!(
                "start stderr capture: {error}; termination={termination:?}; join={join_error:?}"
            ));
        }
    };
    Ok(CaptureWorkers {
        receiver,
        output_exceeded,
        stdout: stdout_handle,
        stderr: stderr_handle,
    })
}

struct GateProcessResult {
    status: Option<std::process::ExitStatus>,
    disposition: String,
    termination: String,
    detail: Option<String>,
}

#[allow(unknown_lints, ambient_clock)] // Gate supervision enforces its configured elapsed-time deadline.
fn wait_for_gate(
    gate: &super::profile::Gate,
    child: &mut std::process::Child,
    start: std::time::Instant,
    cancellation_file: Option<&std::path::Path>,
    output_exceeded: &std::sync::atomic::AtomicBool,
) -> GateProcessResult {
    let deadline = std::time::Duration::from_millis(gate.timeout_ms);
    loop {
        let stop = match cancellation_requested(cancellation_file) {
            Ok(true) => Some((
                "cancelled",
                Some("operator cancellation marker observed".to_owned()),
            )),
            Ok(false) => None,
            Err(error) => Some((
                "runner-error:cancellation",
                Some(format!("read cancellation marker: {error}")),
            )),
        };
        if let Some((disposition, detail)) = stop {
            let (status, termination) = terminate(child);
            return GateProcessResult {
                status,
                disposition: disposition.to_owned(),
                termination,
                detail,
            };
        }
        if output_exceeded.load(std::sync::atomic::Ordering::Relaxed) {
            let (status, termination) = terminate(child);
            return GateProcessResult {
                status,
                disposition: "output-limit".to_owned(),
                termination,
                detail: Some("gate exceeded its combined stdout/stderr byte limit".to_owned()),
            };
        }
        if start.elapsed() >= deadline {
            let (status, termination) = terminate(child);
            return GateProcessResult {
                status,
                disposition: "timed-out".to_owned(),
                termination,
                detail: Some(format!("gate exceeded {} ms", gate.timeout_ms)),
            };
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let disposition = if status.success() { "passed" } else { "failed" };
                return GateProcessResult {
                    status: Some(status),
                    disposition: disposition.to_owned(),
                    termination: "natural-exit".to_owned(),
                    detail: None,
                };
            }
            Ok(None) => std::thread::sleep(POLL_INTERVAL),
            Err(error) => {
                let (status, termination) = terminate(child);
                return GateProcessResult {
                    status,
                    disposition: "process-error".to_owned(),
                    termination,
                    detail: Some(format!("wait for gate process: {error}")),
                };
            }
        }
    }
}

fn run_spawned_gate(
    gate: &super::profile::Gate,
    execution: GateExecution<'_>,
    timing: GateTiming,
    output_limit: usize,
    child: &mut std::process::Child,
) -> Result<GateObservation, String> {
    let workers = start_capture_workers(gate, child, output_limit)?;
    let mut process = wait_for_gate(
        gate,
        child,
        timing.start,
        execution.cancellation_file,
        &workers.output_exceeded,
    );
    let (stdout_result, stderr_result) =
        receive_captures(&workers.receiver, child, &mut process.termination);
    let has_stdout_worker_panicked = workers.stdout.is_finished() && workers.stdout.join().is_err();
    let has_stderr_worker_panicked = workers.stderr.is_finished() && workers.stderr.join().is_err();
    if has_stdout_worker_panicked || has_stderr_worker_panicked {
        process.disposition = "output-read-error".to_owned();
        process.detail = Some("gate output capture worker panicked".to_owned());
    }
    if stdout_result.error.is_some() || stderr_result.error.is_some() {
        process.disposition = "output-read-error".to_owned();
        process.detail = Some(format!(
            "stdout read error: {}; stderr read error: {}",
            stdout_result.error.as_deref().unwrap_or("none"),
            stderr_result.error.as_deref().unwrap_or("none")
        ));
    }
    let (stdout_log, stderr_log) =
        write_capture_logs(gate, execution, &stdout_result, &stderr_result)?;
    let exit_code = process
        .status
        .as_ref()
        .and_then(std::process::ExitStatus::code);
    let signal = process.status.as_ref().and_then(exit_signal);
    if process.disposition == "failed" && signal.is_some() {
        process.disposition = "failed-signal".to_owned();
    }
    if let Some(detail) = reported_unavailable(gate, exit_code, &stderr_result) {
        process.disposition = "unavailable-platform".to_owned();
        process.detail = Some(detail);
    }
    if process.disposition == "passed" && (stdout_result.truncated || stderr_result.truncated) {
        process.disposition = "output-limit".to_owned();
    }
    let elapsed_ms = elapsed_millis(timing.start);
    Ok(GateObservation {
        id: gate.id.clone(),
        argv: gate.argv.clone(),
        disposition: process.disposition,
        started_at_unix_ms: timing.started_at_unix_ms,
        completed_at_unix_ms: timing
            .started_at_unix_ms
            .map(|started| started.saturating_add(elapsed_ms)),
        elapsed_ms: Some(elapsed_ms),
        exit_code,
        signal,
        termination: process.termination,
        stdout: Some(stdout_log),
        stderr: Some(stderr_log),
        detail: process.detail,
    })
}

fn write_capture_logs(
    gate: &super::profile::Gate,
    execution: GateExecution<'_>,
    stdout: &StreamCapture,
    stderr: &StreamCapture,
) -> Result<(LogArtifact, LogArtifact), String> {
    let stdout_log = write_stream_log(
        execution.run_directory,
        execution.run_id,
        &gate.id,
        "stdout",
        stdout,
    )?;
    let stderr_log = write_stream_log(
        execution.run_directory,
        execution.run_id,
        &gate.id,
        "stderr",
        stderr,
    )?;
    Ok((stdout_log, stderr_log))
}

struct CaptureConfig {
    stream: &'static str,
    limit: usize,
    total: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    exceeded: std::sync::Arc<std::sync::atomic::AtomicBool>,
    sender: std::sync::mpsc::SyncSender<(&'static str, StreamCapture)>,
}

fn start_capture<R: Read + Send + 'static>(
    mut reader: R,
    config: CaptureConfig,
) -> Result<std::thread::JoinHandle<bool>, String> {
    let CaptureConfig {
        stream,
        limit,
        total,
        exceeded,
        sender,
    } = config;
    std::thread::Builder::new()
        .name(format!("mneme-verify-{stream}"))
        .spawn(move || {
            let mut bytes = Vec::with_capacity(limit);
            let mut observed_bytes = 0_u64;
            let mut is_truncated = false;
            let mut error = None;
            let mut buffer = [0_u8; 16 * 1024];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        observed_bytes = match observed_bytes.checked_add(count as u64) {
                            Some(value) => value,
                            None => {
                                error = Some("stream byte count overflow".to_owned());
                                exceeded.store(true, std::sync::atomic::Ordering::Relaxed);
                                break;
                            }
                        };
                        let previous = total.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
                        let accepted = limit.saturating_sub(previous).min(count);
                        bytes.extend_from_slice(&buffer[..accepted]);
                        if accepted < count {
                            is_truncated = true;
                            exceeded.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                    }
                    Err(read_error) => {
                        error = Some(read_error.to_string());
                        break;
                    }
                }
            }
            // The worker reports whether the receiver was still collecting captures.
            sender
                .send((
                    stream,
                    StreamCapture {
                        bytes,
                        observed_bytes,
                        truncated: is_truncated,
                        error,
                    },
                ))
                .is_ok()
        })
        .map_err(|error| error.to_string())
}

#[allow(unknown_lints, ambient_clock)] // This boundary enforces the bounded output-drain deadline.
fn receive_captures(
    receiver: &std::sync::mpsc::Receiver<(&'static str, StreamCapture)>,
    child: &mut std::process::Child,
    termination: &mut String,
) -> (StreamCapture, StreamCapture) {
    let deadline = std::time::Instant::now() + STREAM_JOIN_WAIT;
    let mut stdout = None;
    let mut stderr = None;
    while stdout.is_none() || stderr.is_none() {
        let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
            let result = terminate(child);
            *termination = format!("{}; output-stream-unresolved", result.1);
            break;
        };
        match receiver.recv_timeout(remaining) {
            Ok(("stdout", capture)) => stdout = Some(capture),
            Ok(("stderr", capture)) => stderr = Some(capture),
            Ok((_, _)) => {
                let result = terminate(child);
                *termination = format!("{}; output-stream-unknown", result.1);
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                let result = terminate(child);
                *termination = format!("{}; output-stream-unresolved", result.1);
                break;
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let unresolved = || StreamCapture {
        bytes: Vec::new(),
        observed_bytes: 0,
        truncated: false,
        error: Some("gate output stream did not close after worker termination".to_owned()),
    };
    (
        stdout.unwrap_or_else(unresolved),
        stderr.unwrap_or_else(unresolved),
    )
}

fn terminate(child: &mut std::process::Child) -> (Option<std::process::ExitStatus>, String) {
    #[cfg(unix)]
    let is_process_group_killed = {
        i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .is_some_and(|group| {
                rustix::process::kill_process_group(group, rustix::process::Signal::KILL).is_ok()
            })
    };
    #[cfg(not(unix))]
    let is_process_group_killed = false;
    let is_child_killed = child.kill().is_ok();
    let status = child.wait().ok();
    let termination = match (is_process_group_killed, is_child_killed, status.is_some()) {
        (true, _, true) => "process-group-killed-and-reaped",
        (_, true, true) => "leader-killed-and-reaped",
        (_, _, true) => "leader-reaped-group-unconfirmed",
        _ => "termination-unconfirmed",
    };
    (status, termination.to_owned())
}

fn write_log(
    run_directory: &std::path::Path,
    run_id: &str,
    gate_id: &str,
    stream: &str,
    bytes: &[u8],
) -> Result<LogArtifact, String> {
    let relative = format!("{run_id}/{gate_id}.{stream}.log");
    let path = run_directory.join(format!("{gate_id}.{stream}.log"));
    write_new_file(&path, bytes)?;
    let captured_bytes =
        u64::try_from(bytes.len()).map_err(|_| "log length is unsupported".to_owned())?;
    Ok(LogArtifact {
        path: relative,
        sha256: hash_bytes(bytes),
        captured_bytes,
        observed_bytes: captured_bytes,
        truncated: false,
    })
}

fn write_stream_log(
    run_directory: &std::path::Path,
    run_id: &str,
    gate_id: &str,
    stream: &str,
    capture: &StreamCapture,
) -> Result<LogArtifact, String> {
    let mut artifact = write_log(run_directory, run_id, gate_id, stream, &capture.bytes)?;
    artifact.observed_bytes = capture.observed_bytes;
    artifact.truncated = capture.truncated;
    Ok(artifact)
}

fn validate_gate_logs(
    artifact_dir: &std::path::Path,
    gate: &GateObservation,
    profile_gate: &super::profile::Gate,
) -> bool {
    let is_timing_consistent = match (
        gate.started_at_unix_ms,
        gate.completed_at_unix_ms,
        gate.elapsed_ms,
    ) {
        (Some(started), Some(completed), Some(elapsed)) => {
            completed >= started && completed.saturating_sub(started) == elapsed
        }
        (None, None, None) => true,
        _ => false,
    };
    if !is_timing_consistent {
        return false;
    }
    if gate.started_at_unix_ms.is_some()
        && (gate.completed_at_unix_ms.is_none()
            || gate.elapsed_ms.is_none()
            || gate.stdout.is_none()
            || gate.stderr.is_none())
    {
        return false;
    }
    if gate.started_at_unix_ms.is_none()
        && (gate.completed_at_unix_ms.is_some()
            || gate.elapsed_ms.is_some()
            || gate.exit_code.is_some()
            || gate.signal.is_some()
            || gate.stdout.is_some()
            || gate.stderr.is_some())
    {
        return false;
    }
    let max_each = profile_gate.max_output_bytes;
    let logs = [gate.stdout.as_ref(), gate.stderr.as_ref()];
    let is_log_set_valid = logs.into_iter().flatten().all(|log| {
        let Ok(path) = safe_artifact_path(artifact_dir, &log.path) else {
            return false;
        };
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            return false;
        };
        if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > max_each {
            return false;
        }
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        u64::try_from(bytes.len()).ok() == Some(log.captured_bytes)
            && hash_bytes(&bytes) == log.sha256
            && log.truncated == (log.captured_bytes < log.observed_bytes)
            && log.captured_bytes <= log.observed_bytes
    });
    let total_captured = logs
        .into_iter()
        .flatten()
        .try_fold(0_u64, |total, log| total.checked_add(log.captured_bytes));
    is_log_set_valid && total_captured.is_some_and(|total| total <= max_each)
}

fn not_run(gate: &super::profile::Gate, disposition: &str) -> GateObservation {
    GateObservation {
        id: gate.id.clone(),
        argv: gate.argv.clone(),
        disposition: disposition.to_owned(),
        started_at_unix_ms: None,
        completed_at_unix_ms: None,
        elapsed_ms: None,
        exit_code: None,
        signal: None,
        termination: "not-started".to_owned(),
        stdout: None,
        stderr: None,
        detail: None,
    }
}

fn not_run_with_detail(
    gate: &super::profile::Gate,
    disposition: &str,
    detail: &str,
) -> GateObservation {
    GateObservation {
        detail: Some(detail.to_owned()),
        ..not_run(gate, disposition)
    }
}

struct StatusConditions {
    has_source_drift: bool,
    is_cancelled: bool,
}

fn observation_status(gates: &[GateObservation], conditions: StatusConditions) -> &'static str {
    if conditions.has_source_drift
        || gates
            .iter()
            .any(|gate| gate.disposition.contains("source-drift"))
    {
        return "source-drift";
    }
    if gates.iter().any(|gate| {
        [
            "timed-out",
            "output-limit",
            "spawn-error",
            "process-error",
            "output-read-error",
            "runner-error",
        ]
        .iter()
        .any(|status| gate.disposition.starts_with(status))
            || gate.disposition.contains("unresolved")
            || gate.termination.contains("unconfirmed")
            || gate.termination.contains("unresolved")
            || gate.termination.contains("unknown")
            || (gate.disposition.starts_with("not-run")
                && !(conditions.is_cancelled && gate.disposition == "not-run-cancelled"))
    }) {
        return "infrastructure-failure";
    }
    if conditions.is_cancelled || gates.iter().any(|gate| gate.disposition == "cancelled") {
        return "cancelled";
    }
    if gates.iter().any(|gate| {
        !matches!(
            gate.disposition.as_str(),
            "passed" | "failed" | "failed-signal" | "unavailable-platform"
        )
    }) {
        return "infrastructure-failure";
    }
    if gates
        .iter()
        .any(|gate| matches!(gate.disposition.as_str(), "failed" | "failed-signal"))
    {
        return "failed";
    }
    if gates
        .iter()
        .any(|gate| gate.disposition == "unavailable-platform")
    {
        return "unavailable";
    }
    if !gates.is_empty()
        && gates.iter().all(|gate| {
            gate.disposition == "passed" && gate.exit_code == Some(0) && gate.signal.is_none()
        })
    {
        "passed"
    } else {
        "failed"
    }
}

struct PinnedInput<'a> {
    path: &'a std::path::Path,
    sha256: &'a str,
    max_bytes: u64,
    label: &'a str,
}

fn check_external_pins(inputs: [PinnedInput<'_>; 3]) -> Result<(), String> {
    for input in inputs {
        read_pinned_file(input.path, input.sha256, input.max_bytes, input.label)?;
    }
    Ok(())
}

fn read_pinned_file(
    path: &std::path::Path,
    expected_sha256: &str,
    max_bytes: u64,
    label: &str,
) -> Result<(Vec<u8>, String), String> {
    if !super::source::is_hex_digest(expected_sha256, 64) {
        return Err(format!(
            "{label} SHA-256 pin must be 64 lowercase hexadecimal digits"
        ));
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|error| format!("{label}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() || metadata.len() > max_bytes {
        return Err(format!(
            "{label} must be a bounded regular file, not a symbolic link"
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{label}: {error}"))?;
    if bytes.len() as u64 != metadata.len() || bytes.len() as u64 > max_bytes {
        return Err(format!("{label} changed or exceeded its byte limit"));
    }
    let digest = hash_bytes(&bytes);
    if digest != expected_sha256 {
        return Err(format!(
            "{label} digest differs from its caller-supplied immutable pin"
        ));
    }
    Ok((bytes, digest))
}

fn external_file(
    path: &std::path::Path,
    candidate_root: &std::path::Path,
    label: &str,
) -> Result<std::path::PathBuf, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| format!("{label}: {error}"))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(format!("{label} must be a regular non-symlink file"));
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("{label}: {error}"))?;
    if canonical.starts_with(candidate_root) {
        return Err(format!("{label} must be outside the candidate tree"));
    }
    Ok(canonical)
}

fn prepare_cancellation_path(
    path: &std::path::Path,
    candidate_root: &std::path::Path,
    artifact_dir: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let parent = parent
        .canonicalize()
        .map_err(|error| format!("cancellation marker directory: {error}"))?;
    if parent.starts_with(candidate_root) || parent.starts_with(artifact_dir) {
        return Err(
            "cancellation marker must be outside the candidate and artifact trees".to_owned(),
        );
    }
    let name = path
        .file_name()
        .ok_or_else(|| "cancellation marker path has no filename".to_owned())?;
    Ok(parent.join(name))
}

fn cancellation_requested(path: Option<&std::path::Path>) -> Result<bool, String> {
    let Some(path) = path else {
        return Ok(false);
    };
    match std::fs::symlink_metadata(path) {
        Ok(metadata)
            if metadata.file_type().is_symlink()
                || !metadata.is_file()
                || metadata.len() > 4096 =>
        {
            Err("cancellation marker must be a regular file no larger than 4096 bytes".to_owned())
        }
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

fn prepare_external_directory(
    path: &std::path::Path,
    candidate_root: &std::path::Path,
    label: &str,
) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(path).map_err(|error| format!("{label}: {error}"))?;
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("{label}: {error}"))?;
    if canonical.starts_with(candidate_root) {
        return Err(format!("{label} must be outside the candidate tree"));
    }
    Ok(canonical)
}

fn prepare_report_path(
    path: &std::path::Path,
    candidate_root: &std::path::Path,
) -> Result<std::path::PathBuf, String> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| format!("report directory: {error}"))?;
    let canonical_parent = parent
        .canonicalize()
        .map_err(|error| format!("report directory: {error}"))?;
    if canonical_parent.starts_with(candidate_root) {
        return Err("verification report must be outside the candidate tree".to_owned());
    }
    let name = path
        .file_name()
        .ok_or_else(|| "verification report path has no filename".to_owned())?;
    Ok(canonical_parent.join(name))
}

fn ensure_distinct_outputs(
    artifact_dir: &std::path::Path,
    report_path: &std::path::Path,
    inventory_path: &std::path::Path,
    profile_path: &std::path::Path,
) -> Result<(), String> {
    if report_path.starts_with(artifact_dir)
        || inventory_path.starts_with(artifact_dir)
        || profile_path.starts_with(artifact_dir)
        || inventory_path == profile_path
        || report_path == inventory_path
        || report_path == profile_path
    {
        return Err("report, artifact, inventory, and profile paths must not overlap".to_owned());
    }
    if report_path.exists() {
        return Err(
            "verification report already exists; refusing to overwrite evidence".to_owned(),
        );
    }
    Ok(())
}

fn safe_artifact_path(
    root: &std::path::Path,
    relative: &str,
) -> Result<std::path::PathBuf, String> {
    if relative.is_empty()
        || relative.len() > 4096
        || relative.contains('\\')
        || std::path::Path::new(relative).is_absolute()
    {
        return Err("invalid relative artifact path".to_owned());
    }
    let mut path = root.to_path_buf();
    for component in std::path::Path::new(relative).components() {
        let std::path::Component::Normal(part) = component else {
            return Err("artifact path contains an unsafe component".to_owned());
        };
        path.push(part);
    }
    let canonical = path
        .canonicalize()
        .map_err(|error| format!("artifact path: {error}"))?;
    if !canonical.starts_with(root) {
        return Err("artifact path escapes its root".to_owned());
    }
    Ok(canonical)
}

fn write_new_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("create evidence file {}: {error}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|error| format!("write evidence file {}: {error}", path.display()))
}

#[allow(unknown_lints, ambient_env)] // This effect boundary hashes only the allowlisted inherited environment for verification evidence.
fn environment_binding(
    cargo_target_dir: &std::path::Path,
    temporary_directory: &std::path::Path,
) -> EnvironmentBinding {
    const HASHED_ENV: &[&str] = &[
        "CARGO_HOME",
        "CARGO_BUILD_TARGET",
        "IN_NIX_SHELL",
        "LANG",
        "LC_ALL",
        "NIX_CONFIG",
        "NIX_PATH",
        "PATH",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
        "XDG_CACHE_HOME",
    ];
    let hashed_environment: Vec<(String, String)> = HASHED_ENV
        .iter()
        .filter_map(|name| {
            std::env::var(name)
                .ok()
                .map(|value| ((*name).to_owned(), hash_bytes(value.as_bytes())))
        })
        .collect();
    let mut hashed_environment = hashed_environment;
    for (name, value) in [
        ("CARGO_TARGET_DIR", cargo_target_dir),
        ("TMPDIR", temporary_directory),
        ("TMP", temporary_directory),
        ("TEMP", temporary_directory),
    ] {
        hashed_environment.push((
            name.to_owned(),
            hash_bytes(value.to_string_lossy().as_bytes()),
        ));
    }
    EnvironmentBinding {
        platform: std::env::consts::OS.to_owned(),
        architecture: std::env::consts::ARCH.to_owned(),
        inherited_environment_policy: "host environment inherited; only allowlisted variable hashes retained; secret values omitted".to_owned(),
        hashed_environment,
        cargo_target_dir_sha256: hash_bytes(cargo_target_dir.to_string_lossy().as_bytes()),
        temporary_directory_sha256: hash_bytes(temporary_directory.to_string_lossy().as_bytes()),
    }
}

fn run_id(now: u64) -> String {
    let sequence = RUN_SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{now}-{}-{sequence}", std::process::id())
}

#[allow(unknown_lints, ambient_clock)] // Verification reports require an explicit Unix wall-clock timestamp.
fn unix_ms() -> Result<u64, String> {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| "system clock is before the Unix epoch".to_owned())?;
    u64::try_from(elapsed.as_millis())
        .map_err(|_| "system clock value is outside the supported range".to_owned())
}

#[allow(unknown_lints, unchecked_narrowing)] // The explicit range comparison proves the cast fits.
fn duration_millis(duration: std::time::Duration) -> u64 {
    let millis = duration.as_millis();
    if millis > u128::from(u64::MAX) {
        u64::MAX
    } else {
        millis as u64
    }
}

#[allow(unknown_lints, ambient_clock)] // Monotonic elapsed time is required for verification evidence.
fn elapsed_millis(start: std::time::Instant) -> u64 {
    duration_millis(start.elapsed())
}

fn hash_bytes(bytes: &[u8]) -> String {
    super::source::hex(&sha2::Sha256::digest(bytes))
}

#[cfg(unix)]
fn exit_signal(status: &std::process::ExitStatus) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    status.signal()
}

#[cfg(not(unix))]
fn exit_signal(_status: &std::process::ExitStatus) -> Option<i32> {
    None
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    struct CandidateFixture {
        candidate: tempfile::TempDir,
        _external: tempfile::TempDir,
        inventory_path: std::path::PathBuf,
        inventory_sha256: String,
        profile_path: std::path::PathBuf,
        profile_sha256: String,
        projection_path: std::path::PathBuf,
        projection_sha256: String,
        slice_id: String,
        work_version: String,
        artifact_dir: std::path::PathBuf,
        report_path: std::path::PathBuf,
        inventory: crate::implementationcmd::source::CandidateInventory,
        profile: crate::implementationcmd::profile::VerificationContract,
        projection: serde_json::Value,
    }

    impl CandidateFixture {
        fn new(check_script: &str) -> Self {
            let candidate = tempfile::tempdir().expect("candidate fixture");
            let external = tempfile::tempdir().expect("external evidence fixture");
            let root = candidate.path();
            create_candidate_fixture(root, check_script);
            let (profile, projection, slice_id, work_version) = fixture_profile(root);
            let inventory = fixture_inventory(root);
            let evidence =
                write_fixture_evidence(external.path(), &inventory, &profile, &projection);

            Self {
                candidate,
                _external: external,
                inventory_sha256: evidence.inventory_sha256,
                profile_sha256: evidence.profile_sha256,
                projection_sha256: evidence.projection_sha256,
                inventory_path: evidence.inventory_path,
                profile_path: evidence.profile_path,
                projection_path: evidence.projection_path,
                slice_id,
                work_version,
                artifact_dir: evidence.artifact_dir,
                report_path: evidence.report_path,
                inventory,
                profile,
                projection,
            }
        }

        fn inputs(&self) -> super::VerificationInputs<'_> {
            super::VerificationInputs {
                candidate_root: self.candidate.path(),
                candidate_inventory_path: &self.inventory_path,
                candidate_inventory_sha256: &self.inventory_sha256,
                profile_path: &self.profile_path,
                profile_sha256: &self.profile_sha256,
                projection_path: &self.projection_path,
                projection_sha256: &self.projection_sha256,
                slice_id: &self.slice_id,
                work_version: &self.work_version,
                artifact_dir: &self.artifact_dir,
                report_path: &self.report_path,
            }
        }
    }

    struct FixtureEvidence {
        inventory_path: std::path::PathBuf,
        inventory_sha256: String,
        profile_path: std::path::PathBuf,
        profile_sha256: String,
        projection_path: std::path::PathBuf,
        projection_sha256: String,
        artifact_dir: std::path::PathBuf,
        report_path: std::path::PathBuf,
    }

    fn create_candidate_fixture(root: &std::path::Path, check_script: &str) {
        copy_profile_sources(root);
        write_fixture_package(root, check_script);
        write_fixture_specs(root);
        write_fixture_plan(root);
        commit_candidate_fixture(root);
    }

    fn copy_profile_sources(root: &std::path::Path) {
        let source_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for relative in [
            "Cargo.toml",
            "Cargo.lock",
            "docs/rats-integration.md",
            "flake.lock",
            "flake.nix",
            "package.json",
            "rust-toolchain.toml",
            "scripts/loop-state.mjs",
            "scripts/test-candidate-gates.mjs",
            "scripts/verify-core-dependency.mjs",
            "scripts/verify-installed-package.mjs",
            "scripts/verify-native-ui.mjs",
        ] {
            let bytes = std::fs::read(source_root.join(relative)).expect("profile source");
            write_fixture_file(root, relative, &bytes);
        }
    }

    fn write_fixture_package(root: &std::path::Path, check_script: &str) {
        let package = serde_json::json!({
            "name": "mneme-verification-fixture",
            "version": "1.0.0",
            "private": true,
            "scripts": { "check": check_script },
        });
        write_fixture_file(
            root,
            "package.json",
            &serde_json::to_vec(&package).expect("package JSON"),
        );
        write_fixture_file(root, "drift-target.txt", b"unchanged\n");
    }

    fn write_fixture_specs(root: &std::path::Path) {
        std::fs::create_dir_all(root.join("openspec/changes/archive")).expect("archive directory");
        let baseline = b"## Requirements\n\n### Requirement: Retained baseline\nThe baseline remains represented.\n\n#### Scenario: Baseline is visible\n- **WHEN** projection runs\n- **THEN** the baseline is retained\n";
        write_fixture_file(root, "openspec/specs/base-capability/spec.md", baseline);
        write_fixture_file(root, "openspec/specs/blocked-capability/spec.md", baseline);
        write_package(root, "base-change", None);
        write_package(root, "blocked-change", Some(("base-change", "1.1")));
    }

    fn write_fixture_plan(root: &std::path::Path) {
        let plan = serde_json::json!({
            "formatVersion": 1,
            "state": "active",
            "changes": [
                {
                    "id": "base-change",
                    "capability": "base-capability",
                    "kind": "tooling",
                    "phase": 1,
                    "dependencies": [],
                    "status": "in_progress",
                },
                {
                    "id": "blocked-change",
                    "capability": "blocked-capability",
                    "kind": "tooling",
                    "phase": 1,
                    "dependencies": ["base-change"],
                    "status": "planned",
                },
            ],
        });
        write_fixture_file(
            root,
            "docs/plan.json",
            &serde_json::to_vec(&plan).expect("plan JSON"),
        );
        write_fixture_file(
            root,
            "scripts/required-capabilities.mjs",
            b"export const expectedCapabilities = {\n  'base-change': 'base-capability',\n  'blocked-change': 'blocked-capability',\n};\n",
        );
        write_fixture_file(
            root,
            "docs/experiments.json",
            br#"{"formatVersion":1,"state":"proposal-only","completionScope":"optional","changes":[]}"#,
        );
    }

    fn commit_candidate_fixture(root: &std::path::Path) {
        git_output(root, &["init", "--quiet"]);
        git_output(root, &["add", "--all"]);
        git_output(
            root,
            &[
                "-c",
                "user.name=Mneme fixture",
                "-c",
                "user.email=mneme-fixture@example.invalid",
                "commit",
                "--quiet",
                "-m",
                "verification fixture",
            ],
        );
    }

    fn fixture_profile(
        root: &std::path::Path,
    ) -> (
        crate::implementationcmd::profile::VerificationContract,
        serde_json::Value,
        String,
        String,
    ) {
        let profile = crate::implementationcmd::profile::build(
            root,
            crate::implementationcmd::profile::VerificationMode::Slice,
        )
        .expect("slice profile");
        let (projection, is_valid) = crate::implementationcmd::projection::project(root);
        assert!(is_valid, "fixture projection must be valid: {projection}");
        let slice = projection["slices"]
            .as_array()
            .and_then(|slices| slices.iter().find(|slice| slice["change"] == "base-change"))
            .expect("ready fixture slice");
        let slice_id = slice["id"].as_str().expect("slice id").to_owned();
        let work_version = slice["workVersion"]
            .as_str()
            .expect("work version")
            .to_owned();
        (profile, projection, slice_id, work_version)
    }

    fn fixture_inventory(
        root: &std::path::Path,
    ) -> crate::implementationcmd::source::CandidateInventory {
        let (source_fingerprint, entries) =
            crate::implementationcmd::source::scan_candidate_root(root)
                .expect("candidate inventory scan");
        let candidate_commit = git_output(root, &["rev-parse", "HEAD"]).trim().to_owned();
        let candidate_tree = git_output(root, &["rev-parse", "HEAD^{tree}"])
            .trim()
            .to_owned();
        let inventory = crate::implementationcmd::source::CandidateInventory {
            schema: "mneme.candidate-source-inventory".to_owned(),
            version: 1,
            repository: "OnixResearch/mneme".to_owned(),
            base_commit: candidate_commit.clone(),
            candidate_commit,
            candidate_tree,
            capture_reference: "test-fixture:not-a-host-capture".to_owned(),
            fingerprint_algorithm: crate::implementationcmd::source::FINGERPRINT_ALGORITHM
                .to_owned(),
            source_fingerprint,
            entries,
        };
        inventory.validate().expect("candidate inventory");
        inventory
    }

    fn write_fixture_evidence(
        external: &std::path::Path,
        inventory: &crate::implementationcmd::source::CandidateInventory,
        profile: &crate::implementationcmd::profile::VerificationContract,
        projection: &serde_json::Value,
    ) -> FixtureEvidence {
        let inventory_bytes = serde_json::to_vec(inventory).expect("candidate inventory JSON");
        let profile_bytes = serde_json::to_vec_pretty(profile).expect("profile JSON");
        let mut projection_bytes =
            serde_json::to_vec_pretty(projection).expect("work projection JSON");
        projection_bytes.push(b'\n');
        let inventory_path = external.join("inventory.json");
        let profile_path = external.join("profile.json");
        let projection_path = external.join("projection.json");
        std::fs::write(&inventory_path, &inventory_bytes).expect("write inventory");
        std::fs::write(&profile_path, &profile_bytes).expect("write profile");
        std::fs::write(&projection_path, &projection_bytes).expect("write projection");
        let artifact_dir = external.join("artifacts");
        let report_path = external.join("report.json");
        std::fs::create_dir(&artifact_dir).expect("artifact directory");
        FixtureEvidence {
            inventory_path,
            inventory_sha256: super::hash_bytes(&inventory_bytes),
            profile_path,
            profile_sha256: super::hash_bytes(&profile_bytes),
            projection_path,
            projection_sha256: super::hash_bytes(&projection_bytes),
            artifact_dir,
            report_path,
        }
    }

    fn write_fixture_file(root: &std::path::Path, relative: &str, bytes: &[u8]) {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
        std::fs::write(path, bytes).expect("fixture file");
    }

    fn write_package(root: &std::path::Path, change: &str, prerequisite: Option<(&str, &str)>) {
        let package = format!("openspec/changes/{change}");
        let requirement =
            format!("change:{change}:spec:{change}-spec#requirement:Example behavior");
        let scenario = format!("{requirement}/scenario:Example use");
        let prerequisites = prerequisite
            .map(|(dependency, task)| {
                vec![serde_json::json!({ "change": dependency, "task": task })]
            })
            .unwrap_or_default();
        let mapping = serde_json::json!({
            "schema": "mneme.openspec-slice-map",
            "version": 1,
            "slices": [{
                "task": "1.1",
                "obligations": [requirement, scenario],
                "prerequisites": prerequisites,
                "verificationProfile": "slice",
            }],
        });
        write_fixture_file(
            root,
            &format!("{package}/.openspec.yaml"),
            b"schema: spec-driven\ncreated: 2026-11-13\n",
        );
        write_fixture_file(
            root,
            &format!("{package}/proposal.md"),
            b"## Why\n\nA bounded fixture.\n",
        );
        write_fixture_file(
            root,
            &format!("{package}/design.md"),
            b"## Design\n\nA bounded fixture.\n",
        );
        write_fixture_file(
            root,
            &format!("{package}/tasks.md"),
            b"- [ ] 1.1 Exercise the candidate boundary.\n",
        );
        write_fixture_file(
            root,
            &format!("{package}/specs/{change}-spec/spec.md"),
            b"## ADDED Requirements\n\n### Requirement: Example behavior\nThe example behavior is versioned.\n\n#### Scenario: Example use\n- **WHEN** work is discovered\n- **THEN** its source is bound\n",
        );
        write_fixture_file(
            root,
            &format!("{package}/implementation-slices.json"),
            &serde_json::to_vec(&mapping).expect("slice map JSON"),
        );
    }

    fn git_output(root: &std::path::Path, args: &[&str]) -> String {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .expect("git fixture command");
        assert!(
            output.status.success(),
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("git UTF-8 output")
    }

    fn gate(
        argv: &[&str],
        timeout_ms: u64,
        max_output_bytes: u64,
    ) -> crate::implementationcmd::profile::Gate {
        crate::implementationcmd::profile::Gate {
            id: "test-gate".to_owned(),
            argv: argv.iter().map(|part| (*part).to_owned()).collect(),
            timeout_ms,
            max_output_bytes,
        }
    }

    fn test_observation(disposition: &str, exit_code: Option<i32>) -> super::GateObservation {
        super::GateObservation {
            id: "test-gate".to_owned(),
            argv: vec!["test".to_owned()],
            disposition: disposition.to_owned(),
            started_at_unix_ms: Some(1),
            completed_at_unix_ms: Some(2),
            elapsed_ms: Some(1),
            exit_code,
            signal: None,
            termination: "natural-exit".to_owned(),
            stdout: None,
            stderr: None,
            detail: None,
        }
    }

    fn fixture_work(fixture: &CandidateFixture) -> super::WorkBinding {
        let projection_bytes = std::fs::read(&fixture.projection_path).expect("projection bytes");
        super::bind_work(super::WorkBindingRequest {
            root: fixture.candidate.path(),
            projection_bytes: &projection_bytes,
            projection_sha256: &fixture.projection_sha256,
            requested_slice_id: &fixture.slice_id,
            requested_work_version: &fixture.work_version,
            profile: &fixture.profile,
        })
        .expect("bind fixture work")
    }

    fn observation_with_real_gate(fixture: &CandidateFixture, run_id: &str) -> super::Observation {
        let run_directory = fixture.artifact_dir.join(run_id);
        let target_directory = run_directory.join("target");
        let temporary_directory = run_directory.join("tmp");
        std::fs::create_dir_all(&target_directory).expect("test target directory");
        std::fs::create_dir_all(&temporary_directory).expect("test temporary directory");
        let gate = fixture.profile.gates.first().expect("profile gate");
        let first = super::run_gate(
            gate,
            super::GateExecution {
                candidate_root: fixture.candidate.path(),
                run_directory: &run_directory,
                run_id,
                cargo_target_dir: &target_directory,
                temporary_directory: &temporary_directory,
                cancellation_file: None,
            },
        )
        .expect("run real profile gate");
        assert_eq!(first.disposition, "passed");
        let mut gates = Vec::with_capacity(fixture.profile.gates.len());
        gates.push(first);
        gates.extend(
            fixture
                .profile
                .gates
                .iter()
                .skip(1)
                .map(|gate| super::not_run(gate, "not-run-after-test-gate")),
        );
        let status = super::observation_status(
            &gates,
            super::StatusConditions {
                has_source_drift: false,
                is_cancelled: false,
            },
        )
        .to_owned();
        let work = fixture_work(fixture);
        let environment = super::environment_binding(&target_directory, &temporary_directory);
        super::Observation {
            schema: "mneme.local-verification-observation".to_owned(),
            version: 1,
            run_id: run_id.to_owned(),
            status,
            started_at_unix_ms: 1,
            completed_at_unix_ms: 2,
            elapsed_ms: 1,
            repository: fixture.inventory.repository.clone(),
            base_commit: fixture.inventory.base_commit.clone(),
            candidate_commit: fixture.inventory.candidate_commit.clone(),
            candidate_tree: fixture.inventory.candidate_tree.clone(),
            capture_reference: fixture.inventory.capture_reference.clone(),
            capture_authority: "caller-supplied-reference-not-verified-by-mneme".to_owned(),
            source_fingerprint: fixture.inventory.source_fingerprint.clone(),
            candidate_inventory_sha256: fixture.inventory_sha256.clone(),
            work,
            profile_id: fixture.profile.id.clone(),
            profile_digest: fixture.profile.digest.clone(),
            profile_file_sha256: fixture.profile_sha256.clone(),
            environment,
            gates,
            accepted: false,
            authority: "local-observation-only".to_owned(),
            acceptance_receipt: None,
        }
    }

    fn write_observation(fixture: &CandidateFixture, observation: &super::Observation) -> String {
        let mut report_bytes =
            serde_json::to_vec_pretty(observation).expect("verification observation JSON");
        report_bytes.push(b'\n');
        std::fs::write(&fixture.report_path, &report_bytes)
            .expect("write verification observation");
        super::hash_bytes(&report_bytes)
    }

    #[test]
    fn candidate_work_refuses_blocked_or_invalid_projection() {
        let fixture = CandidateFixture::new("/bin/sh -c 'printf fixture-check'");
        assert_eq!(fixture.projection["status"], "projected");
        let blocked = fixture.projection["slices"]
            .as_array()
            .and_then(|slices| {
                slices
                    .iter()
                    .find(|slice| slice["change"] == "blocked-change")
            })
            .expect("blocked prerequisite slice");
        let slice_id = blocked["id"].as_str().expect("blocked slice id");
        let work_version = blocked["workVersion"]
            .as_str()
            .expect("blocked work version");
        let projection_bytes = std::fs::read(&fixture.projection_path).expect("projection bytes");
        let error = super::bind_work(super::WorkBindingRequest {
            root: fixture.candidate.path(),
            projection_bytes: &projection_bytes,
            projection_sha256: &fixture.projection_sha256,
            requested_slice_id: slice_id,
            requested_work_version: work_version,
            profile: &fixture.profile,
        })
        .expect_err("blocked prerequisite must not be verifiable");
        assert!(error.contains("selected slice is blocked"), "{error}");

        std::fs::remove_file(
            fixture
                .candidate
                .path()
                .join("openspec/changes/blocked-change/implementation-slices.json"),
        )
        .expect("remove required task map");
        let error = super::bind_work(super::WorkBindingRequest {
            root: fixture.candidate.path(),
            projection_bytes: &projection_bytes,
            projection_sha256: &fixture.projection_sha256,
            requested_slice_id: &fixture.slice_id,
            requested_work_version: &fixture.work_version,
            profile: &fixture.profile,
        })
        .expect_err("invalid source projection must not be verifiable");
        assert!(
            error.starts_with("candidate work projection is invalid:"),
            "{error}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn verifier_executes_and_rechecks_real_logs_and_acceptance_boundary() {
        let fixture = CandidateFixture::new("/bin/sh -c 'printf fixture-check'");
        let run_id = "1700000000000-1";
        let observation = observation_with_real_gate(&fixture, run_id);
        assert_eq!(observation.status, "infrastructure-failure");
        let report_sha256 = write_observation(&fixture, &observation);
        let valid = super::check(fixture.inputs(), &report_sha256).expect("check valid report");
        assert_eq!(valid["integrity"], "valid");

        let output_path = fixture
            .artifact_dir
            .join(run_id)
            .join(format!("{}.stdout.log", fixture.profile.gates[0].id));
        let original_output = std::fs::read(&output_path).expect("read captured output");
        std::fs::write(&output_path, b"tampered log").expect("tamper captured output");
        let log_tampered =
            super::check(fixture.inputs(), &report_sha256).expect("check tampered log");
        assert_eq!(log_tampered["integrity"], "invalid");
        std::fs::write(&output_path, original_output).expect("restore captured output");

        let mut report: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&fixture.report_path).expect("report bytes"))
                .expect("report JSON");
        report["accepted"] = serde_json::json!(true);
        let mut report_bytes = serde_json::to_vec_pretty(&report).expect("tampered report JSON");
        report_bytes.push(b'\n');
        std::fs::write(&fixture.report_path, &report_bytes).expect("tamper acceptance flag");
        let tampered_sha256 = super::hash_bytes(&report_bytes);
        let acceptance_tampered =
            super::check(fixture.inputs(), &tampered_sha256).expect("check tampered acceptance");
        assert_eq!(acceptance_tampered["integrity"], "invalid");
        assert!(
            acceptance_tampered["errors"]
                .as_array()
                .expect("integrity errors")
                .iter()
                .any(|error| error
                    .as_str()
                    .is_some_and(|error| error.contains("authority boundary"))),
            "{acceptance_tampered}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn verifier_stops_after_candidate_source_drift_and_check_rejects_it() {
        let fixture = CandidateFixture::new("/bin/sh -c 'printf changed > drift-target.txt'");
        let output = super::execute(fixture.inputs(), None).expect("execute candidate profile");
        assert!(!output.passed);
        assert_eq!(output.summary["status"], "source-drift");
        assert_eq!(output.summary["accepted"], false);
        assert_eq!(output.summary["acceptanceReceipt"], serde_json::Value::Null);
        let report_sha256 = output.summary["reportSha256"]
            .as_str()
            .expect("report digest")
            .to_owned();
        let observation: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&fixture.report_path).expect("report bytes"))
                .expect("report JSON");
        assert_eq!(
            observation["gates"][0]["disposition"],
            "source-drift-after-gate"
        );
        assert_eq!(
            observation["gates"]
                .as_array()
                .expect("gate observations")
                .len(),
            fixture.profile.gates.len()
        );
        assert_eq!(observation["accepted"], false);
        assert_eq!(observation["acceptanceReceipt"], serde_json::Value::Null);
        let checked = super::check(fixture.inputs(), &report_sha256).expect("check drift report");
        assert_eq!(checked["integrity"], "invalid");
    }

    #[test]
    fn local_status_supports_partial_profiles_and_keeps_nonpass_states_distinct() {
        let passed = test_observation("passed", Some(0));
        assert_eq!(
            super::observation_status(
                std::slice::from_ref(&passed),
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: false,
                },
            ),
            "passed"
        );
        assert_eq!(
            super::observation_status(
                &[test_observation("failed", Some(101))],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: false,
                },
            ),
            "failed"
        );
        assert_eq!(
            super::observation_status(
                &[test_observation("unavailable-platform", None)],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: false,
                }
            ),
            "unavailable"
        );
        assert_eq!(
            super::observation_status(
                &[
                    test_observation("cancelled", None),
                    test_observation("not-run-cancelled", None)
                ],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: true,
                },
            ),
            "cancelled"
        );
        assert_eq!(
            super::observation_status(
                std::slice::from_ref(&passed),
                super::StatusConditions {
                    has_source_drift: true,
                    is_cancelled: true,
                },
            ),
            "source-drift"
        );
        assert_eq!(
            super::observation_status(
                &[],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: false,
                },
            ),
            "failed"
        );
    }

    #[test]
    fn a_partial_xvfb_toolchain_names_exactly_the_missing_tools() {
        let directory = tempfile::tempdir().expect("partial toolchain directory");
        let xvfb = directory.path().join("Xvfb");
        std::fs::write(&xvfb, "#!/bin/sh\n").expect("stub Xvfb");
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&xvfb, std::fs::Permissions::from_mode(0o755))
            .expect("executable stub");
        assert_eq!(
            super::missing_native_ui_tools(Some(directory.path().as_os_str())),
            vec!["xvfb-run", "xdotool"]
        );
    }

    #[test]
    fn only_the_reporting_gates_turn_exit_77_into_unavailable() {
        let stderr = super::StreamCapture {
            bytes: b"\nunavailable: nix is not on PATH\n".to_vec(),
            observed_bytes: 33,
            truncated: false,
            error: None,
        };
        let mut installed = gate(
            &["node", "scripts/verify-installed-package.mjs"],
            5_000,
            1024,
        );
        installed.id = "installed-package".to_owned();
        assert_eq!(
            super::reported_unavailable(&installed, Some(77), &stderr).as_deref(),
            Some("unavailable: nix is not on PATH")
        );
        assert_eq!(
            super::reported_unavailable(&installed, Some(1), &stderr),
            None
        );
        let mut tests = gate(&["cargo", "test"], 5_000, 1024);
        tests.id = "tests".to_owned();
        assert_eq!(
            super::reported_unavailable(&tests, Some(77), &stderr),
            None,
            "an ordinary gate's exit 77 stays a failure"
        );
    }

    #[test]
    fn missing_xvfb_toolchain_is_an_unavailable_native_ui_gate() {
        let search_path = std::ffi::OsStr::new("");
        assert_eq!(
            super::missing_native_ui_tools(Some(search_path)),
            vec!["Xvfb", "xvfb-run", "xdotool"]
        );
        let mut native_ui = gate(&["node", "scripts/verify-native-ui.mjs"], 5_000, 1024);
        native_ui.id = "native-ui".to_owned();
        let unavailable = super::unavailable_gate_detail_for_path(&native_ui, Some(search_path));
        if std::env::consts::OS == "linux" {
            assert_eq!(
                unavailable,
                Some("native UI gate requires Nix-provided Xvfb, xvfb-run, and xdotool on PATH")
            );
        } else {
            assert_eq!(
                unavailable,
                Some("native UI gate is only available on Linux/X11")
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_gate_exit_is_preserved_with_retrievable_logs() {
        let root = tempfile::tempdir().expect("candidate fixture");
        let artifact_root = tempfile::tempdir().expect("artifact root");
        let run_directory = artifact_root.path().join("run");
        std::fs::create_dir(&run_directory).expect("run artifact directory");
        let gate = gate(&["sh", "-c", "printf diagnostic; exit 101"], 5_000, 1024);
        let result = super::run_gate(
            &gate,
            super::GateExecution {
                candidate_root: root.path(),
                run_directory: &run_directory,
                run_id: "run",
                cargo_target_dir: &run_directory.join("target"),
                temporary_directory: &run_directory.join("tmp"),
                cancellation_file: None,
            },
        )
        .expect("run gate");
        assert_eq!(result.disposition, "failed");
        assert_eq!(result.exit_code, Some(101));
        assert!(super::validate_gate_logs(
            artifact_root.path(),
            &result,
            &gate
        ));
        assert_eq!(
            super::observation_status(
                &[result],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: false,
                },
            ),
            "failed"
        );
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_and_waits_for_the_gate_process_group() {
        let root = tempfile::tempdir().expect("candidate fixture");
        let artifact_root = tempfile::tempdir().expect("artifact root");
        let run_directory = artifact_root.path().join("run");
        std::fs::create_dir(&run_directory).expect("run artifact directory");
        let gate = gate(&["sh", "-c", "sleep 5"], 50, 1024);
        let result = super::run_gate(
            &gate,
            super::GateExecution {
                candidate_root: root.path(),
                run_directory: &run_directory,
                run_id: "run",
                cargo_target_dir: &run_directory.join("target"),
                temporary_directory: &run_directory.join("tmp"),
                cancellation_file: None,
            },
        )
        .expect("run gate");
        assert_eq!(result.disposition, "timed-out");
        assert_ne!(result.termination, "termination-unconfirmed");
        assert_eq!(
            super::observation_status(
                &[result],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: false,
                },
            ),
            "infrastructure-failure"
        );
    }

    #[cfg(unix)]
    #[test]
    fn operator_cancellation_stops_the_current_gate() {
        let root = tempfile::tempdir().expect("candidate fixture");
        let artifact_root = tempfile::tempdir().expect("artifact root");
        let run_directory = artifact_root.path().join("run");
        std::fs::create_dir(&run_directory).expect("run artifact directory");
        let cancellation = root.path().join("cancel");
        let cancellation_writer = cancellation.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            std::fs::write(cancellation_writer, b"").expect("write cancellation marker");
        });
        let gate = gate(&["sh", "-c", "sleep 5"], 5_000, 1024);
        let result = super::run_gate(
            &gate,
            super::GateExecution {
                candidate_root: root.path(),
                run_directory: &run_directory,
                run_id: "run",
                cargo_target_dir: &run_directory.join("target"),
                temporary_directory: &run_directory.join("tmp"),
                cancellation_file: Some(&cancellation),
            },
        )
        .expect("run gate");
        writer.join().expect("cancellation writer");
        assert_eq!(result.disposition, "cancelled");
        assert_eq!(
            super::observation_status(
                &[result],
                super::StatusConditions {
                    has_source_drift: false,
                    is_cancelled: true,
                },
            ),
            "cancelled"
        );
    }
}
