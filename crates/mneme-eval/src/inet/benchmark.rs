use serde::Deserialize;

const NOBLE_REPORT_SCHEMA: &str = "noble-ngraph-report/v1";
const RUN_REPORT_FORMAT: &str = "mneme.inet-result";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtractionReport {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    graph: String,
    profile: String,
    subject: String,
    closure: Vec<u64>,
    inputs: Vec<String>,
    params: u64,
    outputs: Vec<String>,
    live_nodes: u64,
    layers: u64,
    facts: u64,
    param_layout: String,
    work_units: u64,
    expanded_nodes: u64,
    pruned_nodes: u64,
    inline_depth: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NetHeader {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    graph: String,
    snapshot: Option<String>,
    backend: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NetRow {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    vector: usize,
    backend: String,
    outputs: Vec<String>,
    interactions: u64,
    peak_live_agents: u64,
    final_wires: Option<u64>,
    retained_bytes: u64,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum NetReportLine {
    Header(NetHeader),
    Row(NetRow),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackedHeader {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    graph: String,
    snapshot: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PackedRow {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    vector: usize,
    outputs: Vec<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PackedReportLine {
    Header(PackedHeader),
    Row(PackedRow),
}

/// Retained aggregate comparison; input feature values and candidate IDs stay out.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementReport {
    /// Report format discriminator.
    pub format: String,
    /// Report schema version.
    pub version: u32,
    /// Full request digest.
    pub request_sha256: String,
    /// Exact Noble source and executable identities.
    pub noble_source_revision: String,
    /// Exact executable digest.
    pub noble_binary_sha256: String,
    /// Recorded compiler/toolchain identity.
    pub toolchain: String,
    /// Exact staged Noble artifact path reported by the build.
    pub build_artifact_path: String,
    /// Selected fixed numeric program profile.
    pub program_profile: String,
    /// Selected graph-to-net contract.
    pub net_contract_revision: String,
    /// Selected lowering, rule, and representation revisions.
    pub lowering_revision: String,
    /// Selected arithmetic/fanout/erasure rule revision.
    pub rule_revision: String,
    /// Selected net representation revision.
    pub representation_revision: String,
    /// Exact checked graph identity.
    pub graph_sha256: String,
    /// Noble graph digest.
    pub graph_id_blake3: String,
    /// Time to verify source extraction and request graph identity.
    pub graph_extraction_micros: u64,
    /// What Noble reported about that extraction.
    pub graph_extraction: GraphExtraction,
    /// Binary copy into a private disposable directory.
    pub binary_staging_micros: u64,
    /// Source and graph artifact copies into that directory.
    pub artifact_staging_micros: u64,
    /// Shared full-width control vector generation and file creation.
    pub control_input_preparation_micros: u64,
    /// Three frozen synthetic workload sizes with paired arm observations.
    pub workloads: Vec<WorkloadReport>,
    /// Failure probe outcomes retained without partial scores.
    pub failures: Vec<FailureSample>,
    /// Full-width wrapping, operand-order, and input-fanout controls.
    pub controls: Vec<ControlResult>,
    /// Cost/host metrics that were not instrumented.
    pub unavailable_metrics: Vec<String>,
}

/// One identical ordered input batch and all measured arms.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkloadReport {
    /// Synthetic row count.
    pub rows: usize,
    /// Digest of ordered input vectors.
    pub input_sha256: String,
    /// Shared synthetic row generation and vector-file creation cost.
    pub input_preparation_micros: u64,
    /// Per-arm first and repeated process measurements.
    pub samples: Vec<MeasurementSample>,
    /// Median repeated fresh-process time for each arm.
    pub summaries: Vec<ArmSummary>,
}

/// One measured attempt over the same ordered vectors.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementSample {
    /// One-based repetition.
    pub repetition: usize,
    /// `direct-rust`, `noble-packed`, or `noble-net`.
    pub arm: String,
    /// First process invocation or a repeated fresh-process invocation.
    pub phase: String,
    /// Terminal result.
    pub outcome: super::Outcome,
    /// Request-through-readback wall time in microseconds.
    pub elapsed_micros: u64,
    /// Whether every output exactly matched the independent direct-Rust oracle.
    pub exact_match: Option<bool>,
    /// Digest of exact ordered output values, when complete.
    pub output_sha256: Option<String>,
}

/// Summary of repeated measurements for one arm.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmSummary {
    /// Measurement arm.
    pub arm: String,
    /// First process invocation time, kept separate from repeated samples.
    pub first_process_micros: Option<u64>,
    /// Median of successful repeated fresh-process measurements.
    pub repeated_process_median_micros: Option<u64>,
    /// Number of successful repeated fresh-process observations.
    pub repeated_successes: usize,
}

/// Bounded failure probe outcome and elapsed time.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureSample {
    /// Probe name, e.g. unavailable, exhausted, timeout, cancellation.
    pub probe: String,
    /// Explicit outcome returned by the adapter process boundary.
    pub outcome: super::Outcome,
    /// Time through the observed terminal outcome.
    pub elapsed_micros: u64,
}

/// One full-width control graph compared with the independent wrapping oracle.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlResult {
    /// Control program identifier.
    pub name: String,
    /// Exact source program identity.
    pub source_sha256: String,
    /// Exact extracted control graph identity.
    pub graph_sha256: Option<String>,
    /// Noble's graph identity when extraction completed.
    pub graph_id_blake3: Option<String>,
    /// Ordered input-file identity.
    pub input_sha256: String,
    /// Exact output identity when a complete row set was returned.
    pub output_sha256: Option<String>,
    /// Independently computed wrapping-oracle output identity.
    pub expected_output_sha256: String,
    /// Terminal process or comparison outcome.
    pub outcome: super::Outcome,
    /// Complete output equality against the independent oracle.
    pub exact_match: Option<bool>,
    /// Per-control extraction, net run and checked readback time.
    pub elapsed_micros: u64,
}

struct GraphArtifact {
    bytes: Vec<u8>,
    id: String,
    extraction: GraphExtraction,
    exit_code: Option<i32>,
}

/// What Noble reported about extracting the scoring graph from its source.
#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphExtraction {
    /// The extracted subject.
    pub subject: String,
    /// The extraction closure Noble reported.
    pub closure: Vec<u64>,
    /// Live graph nodes.
    pub live_nodes: u64,
    /// Graph layers.
    pub layers: u64,
    /// Facts consulted.
    pub facts: u64,
    /// Parameter layout.
    pub param_layout: String,
    /// Extraction work units.
    pub work_units: u64,
    /// Nodes expanded during extraction.
    pub expanded_nodes: u64,
    /// Nodes pruned during extraction.
    pub pruned_nodes: u64,
    /// Inlining depth reached.
    pub inline_depth: u64,
}

pub(super) struct Evaluation {
    pub(super) scores: Vec<i64>,
    pub(super) interactions: Vec<u64>,
    diagnostic: Option<String>,
    exit_code: Option<i32>,
}

/// Execute the consumer profile with an independently checked graph and a
/// current-authority recheck before any result is returned.
pub(super) fn execute(
    request: &super::Request,
    directory: &std::path::Path,
    noble_binary: &std::path::Path,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> super::Report {
    let started = std::time::Instant::now();
    let context = match prepare_run(
        request,
        directory,
        noble_binary,
        authority,
        cancelled,
        started,
    ) {
        Ok(context) => context,
        Err(report) => return *report,
    };
    let evaluation = match run_bound_net(&context, request, cancelled) {
        Ok(evaluation) => evaluation,
        Err(failure) => {
            return failure_or_fallback(
                request,
                context.request_sha.clone(),
                context.binary_sha.clone(),
                failure,
                started,
                authority,
                cancelled,
            );
        }
    };
    release_scores(&context, request, evaluation, authority, cancelled, started)
}

struct RunContext {
    request_sha: String,
    binary_sha: String,
    execution_binary: std::path::PathBuf,
    source_path: std::path::PathBuf,
    generated_graph: std::path::PathBuf,
    vector_path: std::path::PathBuf,
    expected_graph: Vec<u8>,
    _scratch: tempfile::TempDir,
}

fn prepare_run(
    request: &super::Request,
    directory: &std::path::Path,
    noble_binary: &std::path::Path,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    started: std::time::Instant,
) -> Result<RunContext, Box<super::Report>> {
    let (request_sha, source_bytes, expected_graph) =
        prepare_admission(request, directory, authority, cancelled, started)?;
    let (binary, binary_sha) = match pin_binary(request, noble_binary) {
        Ok(binary) => binary,
        Err(failure) => {
            return Err(Box::new(failure_or_fallback(
                request,
                request_sha,
                String::new(),
                failure,
                started,
                authority,
                cancelled,
            )));
        }
    };
    require_pinned_artifact(request, &request_sha, &binary, &binary_sha, started)?;
    let (scratch, execution_binary, source_path) =
        match stage_run_context(request, &binary, &binary_sha, &source_bytes) {
            Ok(context) => context,
            Err(failure) => {
                return Err(Box::new(failure_or_fallback(
                    request,
                    request_sha,
                    binary_sha,
                    failure,
                    started,
                    authority,
                    cancelled,
                )));
            }
        };
    Ok(RunContext {
        request_sha,
        binary_sha,
        execution_binary,
        source_path,
        generated_graph: scratch.path().join("score.ngraph"),
        vector_path: scratch.path().join("rows.vectors"),
        expected_graph,
        _scratch: scratch,
    })
}

fn stage_run_context(
    request: &super::Request,
    binary: &std::path::Path,
    binary_sha: &str,
    source_bytes: &[u8],
) -> Result<(tempfile::TempDir, std::path::PathBuf, std::path::PathBuf), Failure> {
    let scratch = tempfile::tempdir().map_err(unavailable_failure)?;
    let (execution_binary, source_path) =
        stage_run_files(request, binary, binary_sha, source_bytes, scratch.path())?;
    Ok((scratch, execution_binary, source_path))
}

fn stage_run_files(
    request: &super::Request,
    binary: &std::path::Path,
    binary_sha: &str,
    source_bytes: &[u8],
    scratch: &std::path::Path,
) -> Result<(std::path::PathBuf, std::path::PathBuf), Failure> {
    let execution_binary = scratch.join("noble");
    stage_binary(request, binary, &execution_binary, binary_sha)?;
    let source_path = scratch.join("score.noble");
    std::fs::write(&source_path, source_bytes).map_err(unavailable_failure)?;
    Ok((execution_binary, source_path))
}

fn prepare_admission(
    request: &super::Request,
    directory: &std::path::Path,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    started: std::time::Instant,
) -> Result<(String, Vec<u8>, Vec<u8>), Box<super::Report>> {
    let request_sha = match super::check::validate_request(request)
        .and_then(|()| encode_request_digest(request))
    {
        Ok(digest) => digest,
        Err(detail) => {
            return Err(Box::new(rejected_report(
                request,
                super::Outcome::Refused,
                Some(detail),
                started,
            )));
        }
    };
    if cancelled.is_some_and(|token| token.load(std::sync::atomic::Ordering::Acquire)) {
        return Err(Box::new(empty_report(
            request,
            request_sha,
            super::Outcome::Cancelled,
            started,
        )));
    }
    match authority.current(&request.snapshot) {
        Ok(current) if current == request.snapshot => {}
        Ok(_) => {
            return Err(Box::new(empty_report(
                request,
                request_sha,
                super::Outcome::Refused,
                started,
            )));
        }
        Err(detail) => {
            return Err(Box::new(rejected_report_with_digest(
                request,
                request_sha,
                super::Outcome::Refused,
                Some(detail),
                started,
            )));
        }
    }
    let admitted = match super::check::admit(request, directory) {
        Ok(admitted) => admitted,
        Err(detail) => {
            let outcome = admission_outcome(&detail);
            return Err(Box::new(failure_or_fallback(
                request,
                request_sha,
                String::new(),
                Failure {
                    outcome,
                    diagnostic: Some(super::check::hash_bytes(detail.as_bytes())),
                    exit_code: None,
                },
                started,
                authority,
                cancelled,
            )));
        }
    };
    Ok((request_sha, admitted.source_bytes, admitted.graph_bytes))
}

fn pin_binary(
    request: &super::Request,
    noble_binary: &std::path::Path,
) -> Result<(std::path::PathBuf, String), Failure> {
    let binary = noble_binary.canonicalize().map_err(unavailable_failure)?;
    if !binary.is_file() {
        return Err(unavailable_failure_text(
            "pinned Noble executable is not a file",
        ));
    }
    let binary_sha = super::check::file_digest(&binary, request.limits.maximum_binary_bytes)
        .map_err(|detail| failure_from_detail(&detail))?;
    Ok((binary, binary_sha))
}

fn require_pinned_artifact(
    request: &super::Request,
    request_sha: &str,
    binary_path: &std::path::Path,
    binary_sha: &str,
    started: std::time::Instant,
) -> Result<(), Box<super::Report>> {
    let path_matches = binary_path.to_str() == Some(request.backend.build_artifact_path.as_str());
    if path_matches && binary_sha == request.backend.binary_sha256 {
        return Ok(());
    }
    Err(Box::new(report_for_request(
        request,
        (request_sha.to_owned(), binary_sha.to_owned()),
        RunOutcome {
            outcome: super::Outcome::Invalid,
            results: Vec::new(),
            net_outcome: None,
            exit_code: None,
            failure: Some(if path_matches {
                "Noble executable digest differs from the request binding".to_owned()
            } else {
                "Noble executable path differs from the request binding".to_owned()
            }),
            actual_backend: None,
        },
        started,
    )))
}

fn stage_binary(
    request: &super::Request,
    binary: &std::path::Path,
    staged: &std::path::Path,
    expected_sha: &str,
) -> Result<(), Failure> {
    std::fs::copy(binary, staged).map_err(unavailable_failure)?;
    let staged_sha = super::check::file_digest(staged, request.limits.maximum_binary_bytes)
        .map_err(|detail| failure_from_detail(&detail))?;
    if staged_sha != expected_sha {
        return Err(Failure {
            outcome: super::Outcome::Invalid,
            diagnostic: None,
            exit_code: None,
        });
    }
    Ok(())
}

fn run_bound_net(
    context: &RunContext,
    request: &super::Request,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Evaluation, Failure> {
    let extracted = extract_graph(
        &context.execution_binary,
        request,
        &context.source_path,
        &context.generated_graph,
        cancelled,
    )?;
    if extracted.id != request.program.graph_id_blake3
        || super::check::hash_bytes(&extracted.bytes) != request.program.graph_sha256
        || extracted.bytes != context.expected_graph
    {
        return Err(Failure {
            outcome: super::Outcome::Invalid,
            diagnostic: Some("Noble-generated graph differs from the request binding".to_owned()),
            exit_code: extracted.exit_code,
        });
    }
    if let Some(outcome) =
        verify_binary_still_pinned(&context.execution_binary, request, &context.binary_sha)
    {
        return Err(Failure {
            outcome,
            diagnostic: None,
            exit_code: extracted.exit_code,
        });
    }
    run_bound_evaluation(context, request, &extracted.id, cancelled)
}

fn run_bound_evaluation(
    context: &RunContext,
    request: &super::Request,
    graph_id: &str,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Evaluation, Failure> {
    let vectors = vectors_text(&request.candidates, request.limits.maximum_input_bytes).map_err(
        |detail| Failure {
            outcome: super::Outcome::Exhausted,
            diagnostic: Some(detail),
            exit_code: None,
        },
    )?;
    std::fs::write(&context.vector_path, vectors).map_err(unavailable_failure)?;
    let evaluation = evaluate_net(
        &context.execution_binary,
        request,
        &context.generated_graph,
        &context.vector_path,
        graph_id,
        cancelled,
    )?;
    if let Some(outcome) =
        verify_binary_still_pinned(&context.execution_binary, request, &context.binary_sha)
    {
        return Err(Failure {
            outcome,
            diagnostic: evaluation.diagnostic,
            exit_code: evaluation.exit_code,
        });
    }
    Ok(evaluation)
}

fn release_scores(
    context: &RunContext,
    request: &super::Request,
    evaluation: Evaluation,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    started: std::time::Instant,
) -> super::Report {
    let scores = match validate_scores(request, &evaluation.scores) {
        Ok(scores) => scores,
        Err(detail) => {
            return report_for_request(
                request,
                (context.request_sha.clone(), context.binary_sha.clone()),
                RunOutcome {
                    outcome: super::Outcome::Invalid,
                    results: Vec::new(),
                    net_outcome: Some(super::Outcome::Complete),
                    exit_code: evaluation.exit_code,
                    failure: Some(detail),
                    actual_backend: None,
                },
                started,
            );
        }
    };
    let current = match verify_release_authority(
        context,
        request,
        &evaluation,
        authority,
        cancelled,
        started,
    ) {
        Ok(current) => current,
        Err(report) => return *report,
    };
    complete_report(context, request, &scores, evaluation, current, started)
}

fn verify_release_authority(
    context: &RunContext,
    request: &super::Request,
    evaluation: &Evaluation,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
    started: std::time::Instant,
) -> Result<super::SnapshotBinding, Box<super::Report>> {
    if cancelled.is_some_and(|token| token.load(std::sync::atomic::Ordering::Acquire)) {
        return Err(Box::new(report_for_request(
            request,
            (context.request_sha.clone(), context.binary_sha.clone()),
            RunOutcome {
                outcome: super::Outcome::Cancelled,
                results: Vec::new(),
                net_outcome: Some(super::Outcome::Complete),
                exit_code: evaluation.exit_code,
                failure: evaluation.diagnostic.clone(),
                actual_backend: None,
            },
            started,
        )));
    }
    let current = match authority.current(&request.snapshot) {
        Ok(current) if current == request.snapshot => current,
        _ => {
            return Err(Box::new(report_for_request(
                request,
                (context.request_sha.clone(), context.binary_sha.clone()),
                RunOutcome {
                    outcome: super::Outcome::Refused,
                    results: Vec::new(),
                    net_outcome: Some(super::Outcome::Complete),
                    exit_code: evaluation.exit_code,
                    failure: Some(
                        "access, revision, eligibility or forget barrier changed before release"
                            .to_owned(),
                    ),
                    actual_backend: None,
                },
                started,
            )));
        }
    };
    if let Some(outcome) =
        verify_binary_still_pinned(&context.execution_binary, request, &context.binary_sha)
    {
        return Err(Box::new(report_for_request(
            request,
            (context.request_sha.clone(), context.binary_sha.clone()),
            RunOutcome {
                outcome,
                results: Vec::new(),
                net_outcome: Some(super::Outcome::Complete),
                exit_code: evaluation.exit_code,
                failure: evaluation.diagnostic.clone(),
                actual_backend: None,
            },
            started,
        )));
    }
    Ok(current)
}

fn complete_report(
    context: &RunContext,
    request: &super::Request,
    scores: &[i64],
    evaluation: Evaluation,
    current: super::SnapshotBinding,
    started: std::time::Instant,
) -> super::Report {
    let mut report = report_for_request(
        request,
        (context.request_sha.clone(), context.binary_sha.clone()),
        RunOutcome {
            outcome: super::Outcome::Complete,
            results: rank_results(request, scores, &context.request_sha),
            net_outcome: Some(super::Outcome::Complete),
            exit_code: evaluation.exit_code,
            failure: None,
            actual_backend: Some("noble-net-i64/3".to_owned()),
        },
        started,
    );
    report.authority_check = authority_label(&current);
    report.interactions = evaluation.interactions;
    report.elapsed_micros = elapsed(started);
    report.unavailable_metrics = vec![
        "process-peak-rss".to_owned(),
        "host-page-cache-state".to_owned(),
        "wall-clock-breakdown-by-Noble-phase".to_owned(),
    ];
    report
}

pub(super) fn measure(
    request: &super::Request,
    directory: &std::path::Path,
    noble_binary: &std::path::Path,
    repetitions: usize,
) -> Result<MeasurementReport, String> {
    if !(2..=10).contains(&repetitions) {
        return Err("measurement repetitions must be in 2..=10".to_owned());
    }
    let context = prepare_measurement(request, directory, noble_binary)?;
    let mut workloads = Vec::with_capacity(3);
    for rows in [4usize, 256, 8192] {
        workloads.push(measure_workload(&context, request, rows, repetitions)?);
    }
    let (graph_extraction_micros, graph_extraction) = verify_measure_graph(&context, request)?;
    let (controls, control_input_preparation_micros) =
        run_full_width_controls(request, &context.execution_binary, context.scratch.path())?;
    let failures = measure_failure_probes(&context, request)?;
    if let Some(outcome) =
        verify_binary_still_pinned(&context.execution_binary, request, &context.binary_sha)
    {
        return Err(format!(
            "staged Noble binary changed during measurement: {outcome:?}"
        ));
    }
    Ok(MeasurementReport {
        format: "mneme.inet-measurement".to_owned(),
        version: super::SCHEMA_VERSION,
        request_sha256: context.request_sha,
        noble_source_revision: request.backend.noble_source_revision.clone(),
        noble_binary_sha256: context.binary_sha,
        toolchain: request.backend.toolchain.clone(),
        build_artifact_path: request.backend.build_artifact_path.clone(),
        program_profile: request.program.profile.clone(),
        net_contract_revision: request.backend.net_contract_revision.clone(),
        lowering_revision: request.backend.lowering_revision.clone(),
        rule_revision: request.backend.rule_revision.clone(),
        representation_revision: request.backend.representation_revision.clone(),
        graph_sha256: request.program.graph_sha256.clone(),
        graph_id_blake3: request.program.graph_id_blake3.clone(),
        graph_extraction_micros,
        graph_extraction,
        binary_staging_micros: context.binary_staging_micros,
        artifact_staging_micros: context.artifact_staging_micros,
        control_input_preparation_micros,
        workloads,
        failures,
        controls,
        unavailable_metrics: vec![
            "OS-page-cache-cold-state".to_owned(),
            "peak-process-RSS".to_owned(),
            "per-Noble-check-lower-reduce-readback-timing".to_owned(),
            "per-attempt-temporary-directory-removal-time".to_owned(),
            "Compiler-Lab-LLVM-path".to_owned(),
        ],
    })
}

struct MeasurementContext {
    request_sha: String,
    binary_sha: String,
    binary_staging_micros: u64,
    artifact_staging_micros: u64,
    execution_binary: std::path::PathBuf,
    graph_path: std::path::PathBuf,
    source_path: std::path::PathBuf,
    generated_graph_path: std::path::PathBuf,
    graph_bytes: Vec<u8>,
    scratch: tempfile::TempDir,
}

fn prepare_measurement(
    request: &super::Request,
    directory: &std::path::Path,
    noble_binary: &std::path::Path,
) -> Result<MeasurementContext, String> {
    super::check::validate_request(request)?;
    let request_sha = encode_request_digest(request)?;
    let admitted = super::check::admit(request, directory)?;
    let binary = noble_binary
        .canonicalize()
        .map_err(|error| format!("cannot resolve pinned Noble executable: {error}"))?;
    if !binary.is_file() {
        return Err("pinned Noble executable is not a regular file".to_owned());
    }
    if binary.to_str() != Some(request.backend.build_artifact_path.as_str()) {
        return Err("Noble executable path differs from request binding".to_owned());
    }
    let binary_sha = super::check::file_digest(&binary, request.limits.maximum_binary_bytes)?;
    if binary_sha != request.backend.binary_sha256 {
        return Err("Noble executable digest differs from request binding".to_owned());
    }
    let scratch = tempfile::tempdir()
        .map_err(|error| format!("cannot create measurement scratch: {error}"))?;
    let staging_started = std::time::Instant::now();
    let execution_binary = scratch.path().join("noble");
    std::fs::copy(&binary, &execution_binary)
        .map_err(|error| format!("cannot stage Noble executable: {error}"))?;
    if super::check::file_digest(&execution_binary, request.limits.maximum_binary_bytes)?
        != binary_sha
    {
        return Err("staged Noble executable differs from the pinned binary".to_owned());
    }
    let binary_staging_micros = elapsed(staging_started);
    let artifact_staging_started = std::time::Instant::now();
    let graph_path = scratch.path().join("score.ngraph");
    std::fs::write(&graph_path, &admitted.graph_bytes)
        .map_err(|error| format!("cannot stage graph artifact: {error}"))?;
    let source_path = scratch.path().join("score.noble");
    std::fs::write(&source_path, &admitted.source_bytes)
        .map_err(|error| format!("cannot stage source artifact: {error}"))?;
    let artifact_staging_micros = elapsed(artifact_staging_started);
    Ok(MeasurementContext {
        request_sha,
        binary_sha,
        binary_staging_micros,
        artifact_staging_micros,
        execution_binary,
        graph_path,
        source_path,
        generated_graph_path: scratch.path().join("verified-score.ngraph"),
        graph_bytes: admitted.graph_bytes,
        scratch,
    })
}

struct PreparedWorkload {
    request: super::Request,
    rows: usize,
    input_sha256: String,
    input_preparation_micros: u64,
    workload_sha: String,
    vector_path: std::path::PathBuf,
    oracle: Vec<i64>,
}

fn measure_workload(
    context: &MeasurementContext,
    request: &super::Request,
    rows: usize,
    repetitions: usize,
) -> Result<WorkloadReport, String> {
    if rows > request.limits.maximum_rows {
        return Err(format!(
            "request row limit does not admit frozen {rows}-row measurement"
        ));
    }
    let prepared = prepare_workload(context, request, rows)?;
    let samples = measure_workload_samples(context, &prepared, repetitions);
    Ok(WorkloadReport {
        rows: prepared.rows,
        input_sha256: prepared.input_sha256,
        input_preparation_micros: prepared.input_preparation_micros,
        summaries: summarize_arms(&samples),
        samples,
    })
}

fn prepare_workload(
    context: &MeasurementContext,
    request: &super::Request,
    rows: usize,
) -> Result<PreparedWorkload, String> {
    let preparation_started = std::time::Instant::now();
    let mut workload_request = request.clone();
    workload_request.candidates = generated_candidates(&request.snapshot, rows);
    workload_request.top_k = request.top_k.min(rows);
    let vector_text = vectors_text(
        &workload_request.candidates,
        request.limits.maximum_input_bytes,
    )?;
    let input_sha256 = super::check::hash_bytes(vector_text.as_bytes());
    let vector_path = context.scratch.path().join(format!("rows-{rows}.vectors"));
    std::fs::write(&vector_path, &vector_text)
        .map_err(|error| format!("cannot write measurement vectors: {error}"))?;
    let input_preparation_micros = elapsed(preparation_started);
    let workload_sha =
        super::check::hash_bytes(format!("{}\0{input_sha256}", context.request_sha).as_bytes());
    let oracle = mathematical_scores(&workload_request)?;
    Ok(PreparedWorkload {
        request: workload_request,
        rows,
        input_sha256,
        input_preparation_micros,
        workload_sha,
        vector_path,
        oracle,
    })
}

fn measure_workload_samples(
    context: &MeasurementContext,
    workload: &PreparedWorkload,
    repetitions: usize,
) -> Vec<MeasurementSample> {
    let mut samples = Vec::with_capacity(repetitions.saturating_mul(3));
    for repetition in 0..repetitions {
        for arm_index in 0..3 {
            let arm = ["direct-rust", "noble-packed", "noble-net"][(arm_index + repetition) % 3];
            let started = std::time::Instant::now();
            let outcome = measure_arm(context, workload, arm);
            samples.push(MeasurementSample {
                repetition: repetition + 1,
                arm: arm.to_owned(),
                phase: if repetition == 0 {
                    "first-process".to_owned()
                } else {
                    "repeated-fresh-process".to_owned()
                },
                outcome: outcome.0,
                elapsed_micros: elapsed(started),
                exact_match: outcome.1,
                output_sha256: outcome.2,
            });
        }
    }
    samples
}

fn measure_arm(
    context: &MeasurementContext,
    workload: &PreparedWorkload,
    arm: &str,
) -> (super::Outcome, Option<bool>, Option<String>) {
    if arm == "direct-rust" {
        return direct_scores(&workload.request).map_or(
            (super::Outcome::Invalid, None, None),
            |scores| {
                sample_result(
                    &workload.request,
                    &workload.workload_sha,
                    &workload.oracle,
                    &scores,
                )
            },
        );
    }
    let evaluation = if arm == "noble-packed" {
        evaluate_packed(
            &context.execution_binary,
            &workload.request,
            &context.graph_path,
            &workload.vector_path,
            &workload.request.program.graph_id_blake3,
            None,
        )
    } else {
        evaluate_net(
            &context.execution_binary,
            &workload.request,
            &context.graph_path,
            &workload.vector_path,
            &workload.request.program.graph_id_blake3,
            None,
        )
    };
    evaluation.map_or_else(
        |failure| (failure.outcome, None, None),
        |result| {
            sample_result(
                &workload.request,
                &workload.workload_sha,
                &workload.oracle,
                &result.scores,
            )
        },
    )
}

fn verify_measure_graph(
    context: &MeasurementContext,
    request: &super::Request,
) -> Result<(u64, GraphExtraction), String> {
    let started = std::time::Instant::now();
    let extracted = extract_graph(
        &context.execution_binary,
        request,
        &context.source_path,
        &context.generated_graph_path,
        None,
    )
    .map_err(|failure| {
        format!(
            "pinned Noble source extraction failed: {:?}",
            failure.outcome
        )
    })?;
    if extracted.id != request.program.graph_id_blake3
        || extracted.bytes != context.graph_bytes
        || super::check::hash_bytes(&extracted.bytes) != request.program.graph_sha256
    {
        return Err("source extraction did not reproduce the bound graph artifact".to_owned());
    }
    Ok((elapsed(started), extracted.extraction))
}

fn measure_failure_probes(
    context: &MeasurementContext,
    request: &super::Request,
) -> Result<Vec<FailureSample>, String> {
    let mut failure_request = request.clone();
    failure_request.candidates = generated_candidates(&request.snapshot, 8192);
    failure_request.top_k = request.top_k.min(8192);
    if failure_request.limits.maximum_rows < 8192 {
        return Err("request row limit does not admit the frozen failure workload".to_owned());
    }
    Ok(failure_probes(
        &failure_request,
        &context.execution_binary,
        &context.graph_path,
        &context.scratch.path().join("rows-8192.vectors"),
        &request.program.graph_id_blake3,
    ))
}

struct ControlSpec {
    name: &'static str,
    source: &'static str,
    operation: usize,
}

struct ControlFixture {
    rows: [(i64, i64); 4],
    candidates: Vec<super::CandidateInput>,
    vector_path: std::path::PathBuf,
    input_sha256: String,
    preparation_micros: u64,
}

fn run_full_width_controls(
    request: &super::Request,
    binary: &std::path::Path,
    scratch: &std::path::Path,
) -> Result<(Vec<ControlResult>, u64), String> {
    let fixture = prepare_control_fixture(request, scratch)?;
    let specifications = [
        ControlSpec {
            name: "wrapping-add",
            source: "swap +\n",
            operation: 0,
        },
        ControlSpec {
            name: "source-y-minus-x",
            source: "swap -\n",
            operation: 1,
        },
        ControlSpec {
            name: "wrapping-multiply",
            source: "swap *\n",
            operation: 2,
        },
        ControlSpec {
            name: "fanout-wrapping-composition",
            source: "dup * swap 3 * + 7 -\n",
            operation: 3,
        },
    ];
    let controls = specifications
        .iter()
        .map(|specification| measure_control(request, binary, scratch, &fixture, specification))
        .collect();
    Ok((controls, fixture.preparation_micros))
}

fn prepare_control_fixture(
    request: &super::Request,
    scratch: &std::path::Path,
) -> Result<ControlFixture, String> {
    let started = std::time::Instant::now();
    let rows = [(i64::MAX, i64::MIN), (i64::MIN, i64::MAX), (-1, 2), (3, 0)];
    let candidates = control_candidates(&request.snapshot, &rows);
    let vector_text = vectors_text(&candidates, request.limits.maximum_input_bytes)?;
    let vector_path = scratch.join("full-width.vectors");
    std::fs::write(&vector_path, &vector_text)
        .map_err(|error| format!("cannot write full-width control vectors: {error}"))?;
    Ok(ControlFixture {
        rows,
        candidates,
        vector_path,
        input_sha256: super::check::hash_bytes(vector_text.as_bytes()),
        preparation_micros: elapsed(started),
    })
}

fn measure_control(
    request: &super::Request,
    binary: &std::path::Path,
    scratch: &std::path::Path,
    fixture: &ControlFixture,
    specification: &ControlSpec,
) -> ControlResult {
    let started = std::time::Instant::now();
    let expected = expected_control_scores(&fixture.rows, specification.operation);
    let source_path = scratch.join(format!("control-{}.noble", specification.operation));
    let graph_path = scratch.join(format!("control-{}.ngraph", specification.operation));
    if std::fs::write(&source_path, specification.source).is_err() {
        return control_result(
            specification,
            fixture,
            None,
            None,
            &expected,
            super::Outcome::Unavailable,
            started,
        );
    }
    let extracted = match extract_control_graph(binary, request, &source_path, &graph_path) {
        Ok(extracted) => extracted,
        Err(failure) => {
            return control_result(
                specification,
                fixture,
                None,
                None,
                &expected,
                failure.outcome,
                started,
            );
        }
    };
    let mut control_request = request.clone();
    control_request.candidates.clone_from(&fixture.candidates);
    control_request.top_k = fixture.rows.len();
    let evaluation = match evaluate_net(
        binary,
        &control_request,
        &graph_path,
        &fixture.vector_path,
        &extracted.id,
        None,
    ) {
        Ok(evaluation) => evaluation,
        Err(failure) => {
            return control_result(
                specification,
                fixture,
                Some(&extracted),
                None,
                &expected,
                failure.outcome,
                started,
            );
        }
    };
    let outcome = if evaluation.scores == expected {
        super::Outcome::Complete
    } else {
        super::Outcome::Invalid
    };
    control_result(
        specification,
        fixture,
        Some(&extracted),
        Some(&evaluation),
        &expected,
        outcome,
        started,
    )
}

fn control_result(
    specification: &ControlSpec,
    fixture: &ControlFixture,
    graph: Option<&GraphArtifact>,
    evaluation: Option<&Evaluation>,
    expected: &[i64],
    outcome: super::Outcome,
    started: std::time::Instant,
) -> ControlResult {
    let exact_match = evaluation.map(|result| result.scores == expected);
    ControlResult {
        name: specification.name.to_owned(),
        source_sha256: super::check::hash_bytes(specification.source.as_bytes()),
        graph_sha256: graph.map(|artifact| super::check::hash_bytes(&artifact.bytes)),
        graph_id_blake3: graph.map(|artifact| artifact.id.clone()),
        input_sha256: fixture.input_sha256.clone(),
        output_sha256: evaluation.map(|result| hash_scores(&result.scores)),
        expected_output_sha256: hash_scores(expected),
        outcome,
        exact_match,
        elapsed_micros: elapsed(started),
    }
}

fn expected_control_scores(rows: &[(i64, i64)], operation: usize) -> Vec<i64> {
    rows.iter()
        .map(|(x, y)| match operation {
            0 => super::wrapping_oracle(*x, *y).0,
            1 => super::wrapping_oracle(*y, *x).1,
            2 => super::wrapping_oracle(*x, *y).2,
            _ => y
                .wrapping_mul(*y)
                .wrapping_add(x.wrapping_mul(3))
                .wrapping_sub(7),
        })
        .collect()
}

fn control_candidates(
    snapshot: &super::SnapshotBinding,
    rows: &[(i64, i64)],
) -> Vec<super::CandidateInput> {
    rows.iter()
        .enumerate()
        .map(|(index, (x, y))| {
            let id = format!("full-width-{index}");
            super::CandidateInput {
                candidate_id: id.clone(),
                source_revision_ids: vec![format!("control-source:{id}")],
                support_ids: vec![format!("control-support:{id}")],
                snapshot_revision: snapshot.revision.clone(),
                scope: snapshot.scope.clone(),
                input_index: index,
                output_index: 0,
                x: *x,
                y: *y,
            }
        })
        .collect()
}

fn extract_control_graph(
    binary: &std::path::Path,
    request: &super::Request,
    source: &std::path::Path,
    graph: &std::path::Path,
) -> Result<GraphArtifact, Failure> {
    let artifact = run_extraction(binary, request, (source, graph), None, None)?;
    let summary = super::check::graph_summary(&artifact.bytes).map_err(|detail| Failure {
        outcome: admission_outcome(&detail),
        diagnostic: Some(super::check::hash_bytes(detail.as_bytes())),
        exit_code: artifact.exit_code,
    })?;
    if summary.inputs != 2 || summary.input_nodes != 2 || summary.outputs != 1 {
        return Err(Failure {
            outcome: super::Outcome::Invalid,
            diagnostic: None,
            exit_code: artifact.exit_code,
        });
    }
    Ok(artifact)
}

fn hash_scores(scores: &[i64]) -> String {
    let mut bytes = Vec::with_capacity(scores.len().saturating_mul(8));
    for score in scores {
        bytes.extend_from_slice(&score.to_le_bytes());
    }
    super::check::hash_bytes(&bytes)
}

fn generated_candidates(
    snapshot: &super::SnapshotBinding,
    rows: usize,
) -> Vec<super::CandidateInput> {
    (0..rows)
        .map(|index| {
            let (x, y) = match index {
                0 => (0, 0),
                1 => (3, 0),
                2 => (0, 7),
                3 => (1_000_000, 1_000_000),
                _ => (
                    i64::try_from((index.saturating_mul(104_729).saturating_add(17)) % 1_000_001)
                        .unwrap_or(0),
                    i64::try_from((index.saturating_mul(130_363).saturating_add(53)) % 1_000_001)
                        .unwrap_or(0),
                ),
            };
            let candidate_id = format!("bench-{index:05}");
            super::CandidateInput {
                candidate_id: candidate_id.clone(),
                source_revision_ids: vec![format!("source:{candidate_id}")],
                support_ids: vec![format!("support:{candidate_id}")],
                snapshot_revision: snapshot.revision.clone(),
                scope: snapshot.scope.clone(),
                input_index: index,
                output_index: 0,
                x,
                y,
            }
        })
        .collect()
}

pub(super) fn mathematical_scores(request: &super::Request) -> Result<Vec<i64>, String> {
    request
        .candidates
        .iter()
        .map(|candidate| {
            if candidate.x < request.ranking.minimum_feature
                || candidate.x > request.ranking.maximum_feature
                || candidate.y < request.ranking.minimum_feature
                || candidate.y > request.ranking.maximum_feature
            {
                return Err(
                    "feature is outside the independent mathematical oracle domain".to_owned(),
                );
            }
            let score = i128::from(candidate.x) * 7 + i128::from(candidate.y) * 3;
            i64::try_from(score).map_err(|_| "mathematical score is outside I64".to_owned())
        })
        .collect()
}

fn direct_scores(request: &super::Request) -> Result<Vec<i64>, String> {
    request
        .candidates
        .iter()
        .map(|candidate| super::check::ranking_score(candidate.x, candidate.y, &request.ranking))
        .collect()
}

fn sample_result(
    request: &super::Request,
    workload_sha: &str,
    oracle: &[i64],
    actual: &[i64],
) -> (super::Outcome, Option<bool>, Option<String>) {
    let ranked = rank_results(request, actual, workload_sha);
    let output_sha256 = serde_json::to_vec(&ranked)
        .ok()
        .map(|bytes| super::check::hash_bytes(&bytes));
    let exact_match = actual == oracle;
    (
        if exact_match && output_sha256.is_some() {
            super::Outcome::Complete
        } else {
            super::Outcome::Invalid
        },
        Some(exact_match),
        output_sha256,
    )
}

fn summarize_arms(samples: &[MeasurementSample]) -> Vec<ArmSummary> {
    ["direct-rust", "noble-packed", "noble-net"]
        .into_iter()
        .map(|arm| {
            let mut observations: Vec<u64> = samples
                .iter()
                .filter(|sample| {
                    sample.arm == arm
                        && sample.phase == "repeated-fresh-process"
                        && sample.outcome == super::Outcome::Complete
                        && sample.exact_match == Some(true)
                })
                .map(|sample| sample.elapsed_micros)
                .collect();
            observations.sort_unstable();
            let repeated_process_median_micros = match observations.len() {
                0 => None,
                length if length % 2 == 1 => Some(observations[length / 2]),
                length => {
                    Some(observations[length / 2 - 1].saturating_add(observations[length / 2]) / 2)
                }
            };
            let first_process_micros = samples
                .iter()
                .find(|sample| sample.arm == arm && sample.phase == "first-process")
                .map(|sample| sample.elapsed_micros);
            ArmSummary {
                arm: arm.to_owned(),
                first_process_micros,
                repeated_process_median_micros,
                repeated_successes: observations.len(),
            }
        })
        .collect()
}

fn evaluate_packed(
    binary: &std::path::Path,
    request: &super::Request,
    graph: &std::path::Path,
    vectors: &std::path::Path,
    graph_id: &str,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Evaluation, Failure> {
    let args = vec![
        "ngraph".into(),
        "eval".into(),
        graph.as_os_str().to_owned(),
        vectors.as_os_str().to_owned(),
        "--fuel".into(),
        request.limits.interaction_fuel.to_string().into(),
    ];
    let invocation = super::process::invoke(binary, &args, &request.limits, cancelled);
    if invocation.outcome != super::Outcome::Complete {
        return Err(Failure {
            outcome: invocation.outcome,
            diagnostic: invocation.diagnostic_sha256,
            exit_code: invocation.exit_code,
        });
    }
    parse_packed_output(&invocation, request.candidates.len(), graph_id)
}

fn parse_packed_output(
    invocation: &super::process::Invocation,
    expected_rows: usize,
    expected_graph: &str,
) -> Result<Evaluation, Failure> {
    let reports = parse_lines::<PackedReportLine>(&invocation.stdout)
        .map_err(|_| invalid_failure(invocation))?;
    if reports.len() != expected_rows + 1 {
        return Err(invalid_failure(invocation));
    }
    let mut iter = reports.into_iter();
    let Some(PackedReportLine::Header(header)) = iter.next() else {
        return Err(invalid_failure(invocation));
    };
    if header.schema != NOBLE_REPORT_SCHEMA
        || header.command != "eval"
        || header.stage != "evaluation"
        || header.outcome != "normal"
        || header.code.is_some()
        || header.site.is_some()
        || header.guest_requests != 0
        || header.graph != expected_graph
        || header.snapshot.is_some()
    {
        return Err(invalid_failure(invocation));
    }
    let mut scores = Vec::with_capacity(expected_rows);
    for (index, value) in iter.enumerate() {
        let PackedReportLine::Row(row) = value else {
            return Err(invalid_failure(invocation));
        };
        if row.schema != NOBLE_REPORT_SCHEMA
            || row.command != "eval"
            || row.stage != "evaluation"
            || row.outcome != "normal"
            || row.code.is_some()
            || row.site.is_some()
            || row.guest_requests != 0
            || row.vector != index
            || row.outputs.len() != 1
        {
            return Err(invalid_failure(invocation));
        }
        let score = row.outputs[0]
            .strip_prefix("i64:")
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or_else(|| invalid_failure(invocation))?;
        scores.push(score);
    }
    Ok(Evaluation {
        scores,
        interactions: Vec::new(),
        diagnostic: invocation.diagnostic_sha256.clone(),
        exit_code: invocation.exit_code,
    })
}

#[derive(Clone, Copy)]
enum FailureProbe {
    Fuel,
    Timeout,
    Cancelled,
    OutputCap,
}

fn failure_probes(
    request: &super::Request,
    binary: &std::path::Path,
    graph: &std::path::Path,
    vectors: &std::path::Path,
    graph_id: &str,
) -> Vec<FailureSample> {
    vec![
        unavailable_probe(request, binary),
        net_failure_probe(
            request,
            binary,
            graph,
            vectors,
            graph_id,
            FailureProbe::Fuel,
        ),
        net_failure_probe(
            request,
            binary,
            graph,
            vectors,
            graph_id,
            FailureProbe::Timeout,
        ),
        net_failure_probe(
            request,
            binary,
            graph,
            vectors,
            graph_id,
            FailureProbe::Cancelled,
        ),
        net_failure_probe(
            request,
            binary,
            graph,
            vectors,
            graph_id,
            FailureProbe::OutputCap,
        ),
        out_of_domain_probe(request),
        unsupported_operation_probe(),
    ]
}

fn unavailable_probe(request: &super::Request, binary: &std::path::Path) -> FailureSample {
    let started = std::time::Instant::now();
    let missing = binary.with_file_name("mneme-no-such-noble-executable");
    let outcome = super::process::invoke(&missing, &[], &request.limits, None).outcome;
    FailureSample {
        probe: "unavailable-executable".to_owned(),
        outcome,
        elapsed_micros: elapsed(started),
    }
}

fn net_failure_probe(
    request: &super::Request,
    binary: &std::path::Path,
    graph: &std::path::Path,
    vectors: &std::path::Path,
    graph_id: &str,
    probe: FailureProbe,
) -> FailureSample {
    let started = std::time::Instant::now();
    let mut adjusted = request.clone();
    let cancellation = match probe {
        FailureProbe::Fuel => {
            adjusted.limits.interaction_fuel = 1;
            None
        }
        FailureProbe::Timeout => {
            adjusted.limits.timeout_millis = 1;
            None
        }
        FailureProbe::Cancelled => Some(std::sync::atomic::AtomicBool::new(true)),
        FailureProbe::OutputCap => {
            adjusted.limits.maximum_output_bytes = 1;
            None
        }
    };
    let outcome = run_probe_evaluation(
        &adjusted,
        binary,
        graph,
        vectors,
        graph_id,
        cancellation.as_ref(),
    );
    FailureSample {
        probe: probe_name(probe).to_owned(),
        outcome,
        elapsed_micros: elapsed(started),
    }
}

fn run_probe_evaluation(
    request: &super::Request,
    binary: &std::path::Path,
    graph: &std::path::Path,
    vectors: &std::path::Path,
    graph_id: &str,
    cancellation: Option<&std::sync::atomic::AtomicBool>,
) -> super::Outcome {
    evaluate_net(binary, request, graph, vectors, graph_id, cancellation)
        .map_or_else(|failure| failure.outcome, |_| super::Outcome::Complete)
}

fn probe_name(probe: FailureProbe) -> &'static str {
    match probe {
        FailureProbe::Fuel => "one-interaction-fuel",
        FailureProbe::Timeout => "one-millisecond-deadline",
        FailureProbe::Cancelled => "pre-cancelled-process",
        FailureProbe::OutputCap => "output-cap",
    }
}

fn out_of_domain_probe(request: &super::Request) -> FailureSample {
    let started = std::time::Instant::now();
    let mut adjusted = request.clone();
    if let Some(candidate) = adjusted.candidates.first_mut() {
        candidate.x = -1;
    }
    let outcome = if super::check::validate_request(&adjusted).is_err() {
        super::Outcome::Refused
    } else {
        super::Outcome::Complete
    };
    FailureSample {
        probe: "out-of-domain-feature".to_owned(),
        outcome,
        elapsed_micros: elapsed(started),
    }
}

fn unsupported_operation_probe() -> FailureSample {
    let started = std::time::Instant::now();
    let graph = GRAPH_SENTINEL.replace("i64.add", "i64.eq");
    let outcome = if super::check::graph_summary(graph.as_bytes()).is_err() {
        super::Outcome::Unsupported
    } else {
        super::Outcome::Complete
    };
    FailureSample {
        probe: "unsupported-operation".to_owned(),
        outcome,
        elapsed_micros: elapsed(started),
    }
}

const GRAPH_SENTINEL: &str = "ngraph-ir/0 ngraph-i64/0\nsubject extracted 1 closure 2\nslot input i64\nslot input i64\n%0 = input 0\n%1 = input 1\n%2 = const i64 1\n%3 = i64.add %0 %2\n%4 = i64.mul %3 %1\nout %4\n";

pub(super) struct Failure {
    pub(super) outcome: super::Outcome,
    diagnostic: Option<String>,
    exit_code: Option<i32>,
}

fn unavailable_failure(error: impl std::fmt::Display) -> Failure {
    unavailable_failure_text(&error.to_string())
}

fn unavailable_failure_text(detail: &str) -> Failure {
    failure_from_detail(detail)
}

fn failure_from_detail(detail: &str) -> Failure {
    Failure {
        outcome: if detail.contains("exceeds its declared byte limit") {
            super::Outcome::Exhausted
        } else {
            super::Outcome::Unavailable
        },
        diagnostic: Some(super::check::hash_bytes(detail.as_bytes())),
        exit_code: None,
    }
}

fn extract_graph(
    binary: &std::path::Path,
    request: &super::Request,
    source: &std::path::Path,
    graph: &std::path::Path,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<GraphArtifact, Failure> {
    run_extraction(
        binary,
        request,
        (source, graph),
        Some(&request.program.graph_id_blake3),
        cancelled,
    )
}

/// Run Noble's source extraction, check its single report and read the
/// generated graph. `expected_graph` binds the graph identity when the caller
/// knows it; otherwise any nonempty identity is accepted.
fn run_extraction(
    binary: &std::path::Path,
    request: &super::Request,
    (source, graph): (&std::path::Path, &std::path::Path),
    expected_graph: Option<&str>,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<GraphArtifact, Failure> {
    let args = vec![
        "ngraph".into(),
        "extract".into(),
        source.as_os_str().to_owned(),
        "--inputs".into(),
        "i64,i64".into(),
        "--out".into(),
        graph.as_os_str().to_owned(),
        "--profile".into(),
        "ngraph-i64/0".into(),
    ];
    let invocation = super::process::invoke(binary, &args, &request.limits, cancelled);
    if invocation.outcome != super::Outcome::Complete {
        return Err(invocation_failure(&invocation));
    }
    let mut reports = parse_lines::<ExtractionReport>(&invocation.stdout)
        .map_err(|_| invalid_failure(&invocation))?;
    let (Some(report), None) = (reports.pop(), reports.pop()) else {
        return Err(invalid_failure(&invocation));
    };
    let (id, extraction) =
        checked_extraction(report, expected_graph).ok_or_else(|| invalid_failure(&invocation))?;
    let bytes = super::check::read_generated_graph(graph, request.limits.maximum_graph_bytes)
        .map_err(|detail| Failure {
            outcome: admission_outcome(&detail),
            diagnostic: Some(super::check::hash_bytes(detail.as_bytes())),
            exit_code: invocation.exit_code,
        })?;
    Ok(GraphArtifact {
        bytes,
        id,
        extraction,
        exit_code: invocation.exit_code,
    })
}

fn invocation_failure(invocation: &super::process::Invocation) -> Failure {
    Failure {
        outcome: invocation.outcome,
        diagnostic: invocation.diagnostic_sha256.clone(),
        exit_code: invocation.exit_code,
    }
}

/// The graph identity and statistics of a normal two-input, one-output
/// `ngraph-i64/0` extraction, or `None` for any other report.
fn checked_extraction(
    report: ExtractionReport,
    expected_graph: Option<&str>,
) -> Option<(String, GraphExtraction)> {
    let is_normal = report.schema == NOBLE_REPORT_SCHEMA
        && report.command == "extract"
        && report.stage == "extraction"
        && report.outcome == "normal"
        && report.code.is_none()
        && report.site.is_none()
        && report.guest_requests == 0;
    let has_profile = report.profile == "ngraph-i64/0"
        && report.inputs == ["i64", "i64"]
        && report.outputs == ["i64"]
        && report.params == 0;
    let is_bound = expected_graph.map_or(!report.graph.trim().is_empty(), |expected| {
        report.graph == expected
    });
    if !(is_normal && has_profile && is_bound) || report.subject.trim().is_empty() {
        return None;
    }
    Some((
        report.graph,
        GraphExtraction {
            subject: report.subject,
            closure: report.closure,
            live_nodes: report.live_nodes,
            layers: report.layers,
            facts: report.facts,
            param_layout: report.param_layout,
            work_units: report.work_units,
            expanded_nodes: report.expanded_nodes,
            pruned_nodes: report.pruned_nodes,
            inline_depth: report.inline_depth,
        },
    ))
}

fn evaluate_net(
    binary: &std::path::Path,
    request: &super::Request,
    graph: &std::path::Path,
    vectors: &std::path::Path,
    graph_id: &str,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Evaluation, Failure> {
    let args = vec![
        "ngraph".into(),
        "eval".into(),
        graph.as_os_str().to_owned(),
        vectors.as_os_str().to_owned(),
        "--net".into(),
        "--fuel".into(),
        request.limits.interaction_fuel.to_string().into(),
    ];
    let invocation = super::process::invoke(binary, &args, &request.limits, cancelled);
    if invocation.outcome != super::Outcome::Complete {
        return Err(Failure {
            outcome: invocation.outcome,
            diagnostic: invocation.diagnostic_sha256,
            exit_code: invocation.exit_code,
        });
    }
    parse_net_output(&invocation, request.candidates.len(), graph_id)
}

pub(super) fn parse_net_output(
    invocation: &super::process::Invocation,
    expected_rows: usize,
    expected_graph: &str,
) -> Result<Evaluation, Failure> {
    let reports = parse_lines::<NetReportLine>(&invocation.stdout).map_err(|_| Failure {
        outcome: super::Outcome::Invalid,
        diagnostic: invocation.diagnostic_sha256.clone(),
        exit_code: invocation.exit_code,
    })?;
    if reports.len() != expected_rows + 1 {
        return Err(Failure {
            outcome: super::Outcome::Invalid,
            diagnostic: invocation.diagnostic_sha256.clone(),
            exit_code: invocation.exit_code,
        });
    }
    let mut iter = reports.into_iter();
    let Some(NetReportLine::Header(header)) = iter.next() else {
        return Err(invalid_failure(invocation));
    };
    if header.schema != NOBLE_REPORT_SCHEMA
        || header.command != "eval"
        || header.stage != "evaluation"
        || header.outcome != "normal"
        || header.code.is_some()
        || header.site.is_some()
        || header.guest_requests != 0
        || header.graph != expected_graph
        || header.snapshot.is_some()
        || header.backend != "net"
    {
        return Err(invalid_failure(invocation));
    }
    let mut scores = Vec::with_capacity(expected_rows);
    let mut interactions = Vec::with_capacity(expected_rows);
    for (index, value) in iter.enumerate() {
        let NetReportLine::Row(row) = value else {
            return Err(invalid_failure(invocation));
        };
        if row.schema != NOBLE_REPORT_SCHEMA
            || row.command != "eval"
            || row.stage != "evaluation"
            || row.outcome != "normal"
            || row.code.is_some()
            || row.site.is_some()
            || row.guest_requests != 0
            || row.vector != index
            || row.backend != "net"
            || row.outputs.len() != 1
            || row.peak_live_agents == 0
            || row.final_wires.is_none()
            || row.retained_bytes == 0
        {
            return Err(invalid_failure(invocation));
        }
        let score = row.outputs[0]
            .strip_prefix("i64:")
            .and_then(|value| value.parse::<i64>().ok())
            .ok_or_else(|| invalid_failure(invocation))?;
        scores.push(score);
        interactions.push(row.interactions);
    }
    Ok(Evaluation {
        scores,
        interactions,
        diagnostic: invocation.diagnostic_sha256.clone(),
        exit_code: invocation.exit_code,
    })
}

pub(super) fn validate_scores(
    request: &super::Request,
    actual: &[i64],
) -> Result<Vec<i64>, String> {
    if actual.len() != request.candidates.len() {
        return Err("Noble returned an incomplete or excessive output row count".to_owned());
    }
    request
        .candidates
        .iter()
        .zip(actual)
        .enumerate()
        .map(|(index, (candidate, output))| {
            let expected = super::check::ranking_score(candidate.x, candidate.y, &request.ranking)?;
            if expected != *output {
                return Err(format!(
                    "Noble output differs from the independent host score at row {index}"
                ));
            }
            Ok(*output)
        })
        .collect()
}

pub(super) fn rank_results(
    request: &super::Request,
    scores: &[i64],
    request_sha: &str,
) -> Vec<super::ScoredCandidate> {
    let mut order: Vec<usize> = (0..request.candidates.len()).collect();
    order.sort_by(|left, right| {
        scores[*right].cmp(&scores[*left]).then_with(|| {
            request.candidates[*left]
                .candidate_id
                .cmp(&request.candidates[*right].candidate_id)
        })
    });
    order
        .into_iter()
        .take(request.top_k)
        .enumerate()
        .map(|(rank, index)| {
            let candidate = &request.candidates[index];
            super::ScoredCandidate {
                candidate_id: candidate.candidate_id.clone(),
                source_revision_ids: candidate.source_revision_ids.clone(),
                support_ids: candidate.support_ids.clone(),
                input_index: candidate.input_index,
                output_index: candidate.output_index,
                score: scores[index],
                rank: rank + 1,
                net_invocation_identity: Some(net_identity(request_sha, candidate)),
            }
        })
        .collect()
}

fn net_identity(request_sha: &str, candidate: &super::CandidateInput) -> String {
    let descriptor = format!(
        "{}\0{}\0{}\0{}\0{}\0{}\0{}",
        request_sha,
        super::NET_CONTRACT_REVISION,
        super::LOWERING_REVISION,
        super::RULE_REVISION,
        super::REPRESENTATION_REVISION,
        candidate.input_index,
        candidate.x.to_string() + "," + &candidate.y.to_string()
    );
    super::check::hash_bytes(descriptor.as_bytes())
}

fn vectors_text(candidates: &[super::CandidateInput], maximum: usize) -> Result<String, String> {
    let mut text = String::with_capacity(candidates.len().saturating_mul(32).saturating_add(64));
    text.push_str("noble-ngraph-vectors/0\ntypes i64 i64\n");
    for candidate in candidates {
        text.push_str("v ");
        text.push_str(&candidate.x.to_string());
        text.push(' ');
        text.push_str(&candidate.y.to_string());
        text.push('\n');
        if text.len() > maximum {
            return Err("vector serialization exceeds declared byte limit".to_owned());
        }
    }
    Ok(text)
}

fn parse_lines<T: for<'de> Deserialize<'de>>(stdout: &[u8]) -> Result<Vec<T>, String> {
    let text = std::str::from_utf8(stdout).map_err(|_| "Noble output is not UTF-8".to_owned())?;
    if text.is_empty() {
        return Err("Noble output is empty".to_owned());
    }
    text.split_terminator('\n')
        .map(|line| {
            if line.is_empty() {
                return Err("Noble output contains a blank report line".to_owned());
            }
            serde_json::from_str(line)
                .map_err(|error| format!("invalid Noble report line: {error}"))
        })
        .collect()
}

pub(super) fn encode_request_digest(request: &super::Request) -> Result<String, String> {
    serde_json::to_vec(request)
        .map(|bytes| super::check::hash_bytes(&bytes))
        .map_err(|error| format!("cannot encode request for identity: {error}"))
}

fn fallback_eligible(request: &super::Request, outcome: super::Outcome) -> bool {
    request.allow_rust_fallback
        && matches!(
            outcome,
            super::Outcome::Unavailable
                | super::Outcome::Exhausted
                | super::Outcome::Timeout
                | super::Outcome::Unsupported
        )
}

fn failure_or_fallback(
    request: &super::Request,
    request_sha: String,
    binary_sha: String,
    failure: Failure,
    started: std::time::Instant,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> super::Report {
    if fallback_eligible(request, failure.outcome) {
        fallback_report(
            request,
            request_sha,
            binary_sha,
            failure,
            started,
            authority,
            cancelled,
        )
    } else {
        let outcome = failure.outcome;
        report_for_request(
            request,
            (request_sha, binary_sha),
            RunOutcome {
                outcome,
                results: Vec::new(),
                net_outcome: Some(outcome),
                exit_code: failure.exit_code,
                failure: failure.diagnostic,
                actual_backend: None,
            },
            started,
        )
    }
}

fn fallback_report(
    request: &super::Request,
    request_sha: String,
    binary_sha: String,
    failure: Failure,
    started: std::time::Instant,
    authority: &dyn super::SnapshotAuthority,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> super::Report {
    if cancelled.is_some_and(|token| token.load(std::sync::atomic::Ordering::Acquire)) {
        return report_for_request(
            request,
            (request_sha, binary_sha),
            RunOutcome {
                outcome: super::Outcome::Cancelled,
                results: Vec::new(),
                net_outcome: Some(failure.outcome),
                exit_code: failure.exit_code,
                failure: failure.diagnostic,
                actual_backend: None,
            },
            started,
        );
    }
    match authority.current(&request.snapshot) {
        Ok(current) if current == request.snapshot => {
            if cancelled.is_some_and(|token| token.load(std::sync::atomic::Ordering::Acquire)) {
                return report_for_request(
                    request,
                    (request_sha, binary_sha),
                    RunOutcome {
                        outcome: super::Outcome::Cancelled,
                        results: Vec::new(),
                        net_outcome: Some(failure.outcome),
                        exit_code: failure.exit_code,
                        failure: failure.diagnostic,
                        actual_backend: None,
                    },
                    started,
                );
            }
            let mut report = rust_fallback(
                request,
                request_sha,
                binary_sha,
                failure.outcome,
                failure.diagnostic,
                started,
            );
            report.authority_check = authority_label(&current);
            report.process_exit_code = failure.exit_code;
            report
        }
        _ => report_for_request(
            request,
            (request_sha, binary_sha),
            RunOutcome {
                outcome: super::Outcome::Refused,
                results: Vec::new(),
                net_outcome: Some(failure.outcome),
                exit_code: failure.exit_code,
                failure: failure.diagnostic,
                actual_backend: None,
            },
            started,
        ),
    }
}

fn rust_fallback(
    request: &super::Request,
    request_sha: String,
    binary_sha: String,
    net_outcome: super::Outcome,
    diagnostic: Option<String>,
    started: std::time::Instant,
) -> super::Report {
    let scores: Result<Vec<i64>, String> = request
        .candidates
        .iter()
        .map(|candidate| super::check::ranking_score(candidate.x, candidate.y, &request.ranking))
        .collect();
    match scores {
        Ok(scores) => {
            let results = rank_results(request, &scores, &request_sha)
                .into_iter()
                .map(|mut result| {
                    result.net_invocation_identity = None;
                    result
                })
                .collect();
            report_for_request(
                request,
                (request_sha, binary_sha),
                RunOutcome {
                    outcome: super::Outcome::Complete,
                    results,
                    net_outcome: Some(net_outcome),
                    exit_code: None,
                    failure: diagnostic,
                    actual_backend: Some("rust-fallback".to_owned()),
                },
                started,
            )
        }
        Err(_) => report_for_request(
            request,
            (request_sha, binary_sha),
            RunOutcome {
                outcome: super::Outcome::Invalid,
                results: Vec::new(),
                net_outcome: Some(net_outcome),
                exit_code: None,
                failure: diagnostic,
                actual_backend: None,
            },
            started,
        ),
    }
}

fn verify_binary_still_pinned(
    binary: &std::path::Path,
    request: &super::Request,
    digest: &str,
) -> Option<super::Outcome> {
    match super::check::file_digest(binary, request.limits.maximum_binary_bytes) {
        Ok(current) if current == digest && current == request.backend.binary_sha256 => None,
        Ok(_) => Some(super::Outcome::Invalid),
        Err(detail) if detail.contains("exceeds its declared byte limit") => {
            Some(super::Outcome::Exhausted)
        }
        Err(_) => Some(super::Outcome::Unavailable),
    }
}

fn rejected_report(
    request: &super::Request,
    outcome: super::Outcome,
    detail: Option<String>,
    started: std::time::Instant,
) -> super::Report {
    let request_sha = encode_request_digest(request).unwrap_or_else(|_| String::new());
    rejected_report_with_digest(request, request_sha, outcome, detail, started)
}

fn rejected_report_with_digest(
    request: &super::Request,
    request_sha: String,
    outcome: super::Outcome,
    detail: Option<String>,
    started: std::time::Instant,
) -> super::Report {
    let mut report = empty_report_with_digest(request, request_sha, outcome, started);
    report.failure_detail_sha256 = detail.map(failure_digest);
    report
}

fn empty_report(
    request: &super::Request,
    request_sha: String,
    outcome: super::Outcome,
    started: std::time::Instant,
) -> super::Report {
    empty_report_with_digest(request, request_sha, outcome, started)
}

fn empty_report_with_digest(
    request: &super::Request,
    request_sha: String,
    outcome: super::Outcome,
    started: std::time::Instant,
) -> super::Report {
    report_for_request(
        request,
        (request_sha, String::new()),
        RunOutcome {
            outcome,
            results: Vec::new(),
            net_outcome: None,
            exit_code: None,
            failure: None,
            actual_backend: None,
        },
        started,
    )
}

/// What one run report records beyond the request's own bindings.
struct RunOutcome {
    outcome: super::Outcome,
    results: Vec<super::ScoredCandidate>,
    net_outcome: Option<super::Outcome>,
    exit_code: Option<i32>,
    failure: Option<String>,
    actual_backend: Option<String>,
}

fn report_for_request(
    request: &super::Request,
    (request_sha256, binary_sha256): (String, String),
    run: RunOutcome,
    started: std::time::Instant,
) -> super::Report {
    let RunOutcome {
        outcome,
        results,
        net_outcome,
        exit_code,
        failure,
        actual_backend,
    } = run;
    super::Report {
        format: RUN_REPORT_FORMAT.to_owned(),
        version: super::SCHEMA_VERSION,
        request_sha256,
        request_id: request.request_id.clone(),
        outcome,
        net_outcome,
        actual_backend,
        noble_source_revision: request.backend.noble_source_revision.clone(),
        noble_binary_sha256: binary_sha256,
        authority_check: "not-rechecked".to_owned(),
        graph_sha256: request.program.graph_sha256.clone(),
        graph_id_blake3: request.program.graph_id_blake3.clone(),
        net_contract_revision: request.backend.net_contract_revision.clone(),
        rule_revision: request.backend.rule_revision.clone(),
        retrieval_coverage: request.retrieval_coverage.clone(),
        results,
        interactions: Vec::new(),
        elapsed_micros: elapsed(started),
        failure_detail_sha256: failure.map(failure_digest),
        process_exit_code: exit_code,
        unavailable_metrics: vec![
            "process-peak-rss".to_owned(),
            "host-page-cache-state".to_owned(),
        ],
    }
}

fn authority_label(snapshot: &super::SnapshotBinding) -> String {
    format!(
        "current-match:access={},eligibility={},barrier={}",
        snapshot.access_generation, snapshot.eligibility_generation, snapshot.barrier_generation
    )
}

fn elapsed(started: std::time::Instant) -> u64 {
    u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn invalid_failure(invocation: &super::process::Invocation) -> Failure {
    Failure {
        outcome: super::Outcome::Invalid,
        diagnostic: invocation.diagnostic_sha256.clone(),
        exit_code: invocation.exit_code,
    }
}

fn failure_digest(detail: String) -> String {
    if detail
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        detail
    } else {
        super::check::hash_bytes(detail.as_bytes())
    }
}

fn admission_outcome(detail: &str) -> super::Outcome {
    if detail.contains("unsupported") || detail.contains("not the selected ngraph") {
        super::Outcome::Unsupported
    } else if detail.contains("digest differs") || detail.contains("identity") {
        super::Outcome::Invalid
    } else if detail.contains("exceeds its declared byte limit") {
        super::Outcome::Exhausted
    } else if detail.contains("cannot open") || detail.contains("cannot resolve") {
        super::Outcome::Unavailable
    } else {
        super::Outcome::Refused
    }
}
