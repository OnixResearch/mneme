//! The measurement: identical synthetic rows through direct Rust, Noble's
//! packed evaluator and Noble's net, full-width controls and failure probes.
//!
//! Every arm is timed from its start until its scores exist; comparison with
//! the oracle and hashing happen after the clock stops. Noble arms start a
//! fresh process per attempt, so each includes process start, graph loading,
//! evaluation and readback.

const MEASUREMENT_FORMAT: &str = "mneme.inet-measurement";
const WORKLOAD_ROWS: [usize; 3] = [4, 256, 8192];
const REPETITIONS: std::ops::RangeInclusive<u32> = 2..=10;
const X_WEIGHT: i64 = 7;
const Y_WEIGHT: i64 = 3;
/// Multipliers of the deterministic row generator: distinct odd primes so the
/// features spread over the domain without repeating.
const X_STEP: u64 = 7919;
const Y_STEP: u64 = 104_729;
/// Rows in the workload the failure probes run on.
const PROBE_ROWS: usize = 8192;

mod failures;
mod wrapping;

/// One measured arm.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Arm {
    DirectRust,
    NoblePacked,
    NobleNet,
}

const ARMS: [Arm; 3] = [Arm::DirectRust, Arm::NoblePacked, Arm::NobleNet];

impl Arm {
    fn id(self) -> &'static str {
        match self {
            Arm::DirectRust => "direct-rust",
            Arm::NoblePacked => "noble-packed",
            Arm::NobleNet => "noble-net",
        }
    }

    fn evaluator(self) -> Option<super::noble::Evaluator> {
        match self {
            Arm::DirectRust => None,
            Arm::NoblePacked => Some(super::noble::Evaluator::Packed),
            Arm::NobleNet => Some(super::noble::Evaluator::Net),
        }
    }

    /// The direct arm runs in this process; the Noble arms start one.
    fn phase(self, repetition: u32) -> &'static str {
        match (self.evaluator().is_some(), repetition) {
            (false, 1) => "first-call",
            (false, _) => "repeated-call",
            (true, 1) => "first-process",
            (true, _) => "repeated-process",
        }
    }
}

/// The complete retained measurement.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementReport {
    /// Report format discriminator.
    pub format: String,
    /// Report schema version.
    pub version: u32,
    /// SHA-256 of the complete serialized request.
    pub request_sha256: String,
    /// Whether this harness was an optimized (`release`) or `debug` build.
    pub harness_build: String,
    /// Noble source revision.
    pub noble_source_revision: String,
    /// SHA-256 of the executable, checked before and after the run.
    pub noble_binary_sha256: String,
    /// The executable's canonical path, run in place.
    pub noble_binary_path: String,
    /// Toolchain the executable was built with.
    pub toolchain: String,
    /// Fixed numeric program profile.
    pub program_profile: String,
    /// Graph-to-net contract, lowering, rule and representation revisions.
    pub net_contract_revision: String,
    /// Lowering revision.
    pub lowering_revision: String,
    /// Rule revision.
    pub rule_revision: String,
    /// Representation revision.
    pub representation_revision: String,
    /// SHA-256 of the checked graph.
    pub graph_sha256: String,
    /// Noble's identity for the graph.
    pub graph_id_blake3: String,
    /// Time to re-extract the graph from source and compare it.
    pub graph_extraction_micros: u64,
    /// What Noble reported about that extraction.
    pub graph_extraction: GraphExtraction,
    /// The three workload sizes with every attempt of every arm.
    pub workloads: Vec<WorkloadReport>,
    /// Full-width wrapping, operand-order and fan-out controls on both Noble
    /// evaluators.
    pub controls: Vec<ControlResult>,
    /// Failure probes and the boundary each exercises.
    pub failures: Vec<FailureSample>,
    /// Whether the run's private scratch directory was removed.
    pub scratch_cleanup: String,
    /// Costs and comparisons this measurement does not observe.
    pub unavailable_metrics: Vec<String>,
}

/// What Noble reported about extracting the scoring graph from its source.
#[derive(Clone, Debug, serde::Serialize)]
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

/// One identical ordered batch and every attempt of every arm on it.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkloadReport {
    /// Row count.
    pub rows: usize,
    /// SHA-256 of the vector file every Noble arm read.
    pub input_sha256: String,
    /// Row generation, admission and vector-file writing.
    pub input_preparation_micros: u64,
    /// Every attempt, in execution order.
    pub samples: Vec<MeasurementSample>,
    /// Per-arm first and repeated costs, with failures counted.
    pub summaries: Vec<ArmSummary>,
}

/// One attempt of one arm.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementSample {
    /// One-based repetition.
    pub repetition: u32,
    /// Arm identifier.
    pub arm: String,
    /// `first-call`/`repeated-call` in process, `first-process`/
    /// `repeated-process` for a fresh Noble process.
    pub phase: String,
    /// The attempt's outcome.
    pub outcome: super::Outcome,
    /// Time until the scores existed (or the attempt failed).
    pub elapsed_micros: u64,
    /// Whether every score equalled the independent oracle.
    pub exact_match: Option<bool>,
    /// SHA-256 of the scores, little-endian.
    pub output_sha256: Option<String>,
    /// Interactions the net reported over all rows; net arm only.
    pub net_interactions: Option<u64>,
}

/// One arm's costs on one workload.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmSummary {
    /// Arm identifier.
    pub arm: String,
    /// Outcome of the first attempt.
    pub first_outcome: super::Outcome,
    /// Elapsed time of the first attempt, whatever its outcome.
    pub first_micros: u64,
    /// Repeated attempts made.
    pub repeated_attempts: u32,
    /// Repeated attempts that were complete and exact.
    pub repeated_successes: u32,
    /// Median of the successful repeated attempts.
    pub repeated_median_micros: Option<u64>,
}

/// One control program on one Noble evaluator.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlResult {
    /// Control name.
    pub name: String,
    /// Evaluator arm.
    pub arm: String,
    /// SHA-256 of the control's source.
    pub source_sha256: String,
    /// SHA-256 of its extracted graph.
    pub graph_sha256: Option<String>,
    /// Noble's identity for that graph.
    pub graph_id_blake3: Option<String>,
    /// SHA-256 of the control vector file.
    pub input_sha256: String,
    /// SHA-256 of the evaluated scores.
    pub output_sha256: Option<String>,
    /// SHA-256 of the oracle's scores.
    pub expected_output_sha256: String,
    /// The control's outcome.
    pub outcome: super::Outcome,
    /// Whether every score equalled the oracle.
    pub exact_match: Option<bool>,
    /// Extraction plus evaluation time.
    pub elapsed_micros: u64,
}

/// One failure probe.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FailureSample {
    /// Probe name.
    pub probe: String,
    /// `noble-process` for a real Noble call, `host-admission` for a check
    /// this adapter makes before any process starts.
    pub boundary: String,
    /// The outcome observed.
    pub outcome: super::Outcome,
    /// Noble's exit code, when a process ran and exited.
    pub exit_code: Option<i32>,
    /// Time the probe took.
    pub elapsed_micros: u64,
}

/// Everything prepared once for the run.
struct Setup {
    request_sha256: String,
    graph_id: String,
    binary: std::path::PathBuf,
    binary_sha256: String,
    source_path: std::path::PathBuf,
    graph_path: std::path::PathBuf,
    graph_bytes: Vec<u8>,
    home: std::path::PathBuf,
    scratch: tempfile::TempDir,
}

pub(super) fn run(
    request: &super::Request,
    directory: &std::path::Path,
    noble_binary: &std::path::Path,
    repetitions: u32,
) -> Result<MeasurementReport, String> {
    if !REPETITIONS.contains(&repetitions) {
        return Err("measurement repetitions must be in 2..=10".to_owned());
    }
    let setup = prepare(request, directory, noble_binary)?;
    let runner = super::noble::Runner {
        binary: &setup.binary,
        home: &setup.home,
        limits: &request.limits,
    };
    let (graph_extraction_micros, graph_extraction) = verify_extraction(&setup, &runner, request)?;
    let workloads = WORKLOAD_ROWS
        .into_iter()
        .map(|rows| run_workload(&setup, &runner, request, rows, repetitions))
        .collect::<Result<Vec<_>, _>>()?;
    let controls = wrapping::run(setup.scratch.path(), &runner)?;
    let failures = run_probes(&setup, &runner, request)?;
    if binary_digest(&setup.binary, request)? != setup.binary_sha256 {
        return Err("the Noble executable changed during the measurement".to_owned());
    }
    let measured = Measured {
        graph_extraction_micros,
        graph_extraction,
        workloads,
        controls,
        failures,
    };
    Ok(report(request, setup, measured))
}

struct Measured {
    graph_extraction_micros: u64,
    graph_extraction: GraphExtraction,
    workloads: Vec<WorkloadReport>,
    controls: Vec<ControlResult>,
    failures: Vec<FailureSample>,
}

fn report(request: &super::Request, setup: Setup, measured: Measured) -> MeasurementReport {
    debug_assert_eq!(measured.workloads.len(), WORKLOAD_ROWS.len());
    debug_assert!(
        measured
            .workloads
            .iter()
            .all(|workload| !workload.samples.is_empty())
    );
    let binary_path = setup.binary.display().to_string();
    let scratch_cleanup = match setup.scratch.close() {
        Ok(()) => "removed".to_owned(),
        Err(error) => format!("failed: {error}"),
    };
    MeasurementReport {
        format: MEASUREMENT_FORMAT.to_owned(),
        version: super::protocol::SCHEMA_VERSION,
        request_sha256: setup.request_sha256,
        harness_build: if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
        .to_owned(),
        noble_source_revision: request.backend.noble_source_revision.clone(),
        noble_binary_sha256: setup.binary_sha256,
        noble_binary_path: binary_path,
        toolchain: request.backend.toolchain.clone(),
        program_profile: request.program.profile.clone(),
        net_contract_revision: request.backend.net_contract_revision.clone(),
        lowering_revision: request.backend.lowering_revision.clone(),
        rule_revision: request.backend.rule_revision.clone(),
        representation_revision: request.backend.representation_revision.clone(),
        graph_sha256: request.program.graph_sha256.clone(),
        graph_id_blake3: request.program.graph_id_blake3.clone(),
        graph_extraction_micros: measured.graph_extraction_micros,
        graph_extraction: measured.graph_extraction,
        workloads: measured.workloads,
        controls: measured.controls,
        failures: measured.failures,
        scratch_cleanup,
        unavailable_metrics: [
            "OS-page-cache-cold-state",
            "peak-process-RSS",
            "per-Noble-check-lower-reduce-readback-timing",
            "Compiler-Lab-LLVM-path",
            "real-Mneme-workloads",
        ]
        .map(str::to_owned)
        .to_vec(),
    }
}

/// Validate and admit the request, pin the executable by path and then
/// digest, and create the private scratch directory and Noble's home in it.
fn prepare(
    request: &super::Request,
    directory: &std::path::Path,
    noble_binary: &std::path::Path,
) -> Result<Setup, String> {
    let request_sha256 = serde_json::to_vec(request)
        .map(|bytes| super::check::hash_bytes(&bytes))
        .map_err(|error| format!("cannot encode the request for its identity: {error}"))?;
    let admitted = super::check::admit(request, directory)?;
    let binary = noble_binary
        .canonicalize()
        .map_err(|error| format!("cannot resolve the Noble executable: {error}"))?;
    if binary.to_str() != Some(request.backend.build_artifact_path.as_str()) {
        return Err("the Noble executable path differs from the request binding".to_owned());
    }
    let binary_sha256 = binary_digest(&binary, request)?;
    if binary_sha256 != request.backend.binary_sha256 {
        return Err("the Noble executable digest differs from the request binding".to_owned());
    }
    let scratch = tempfile::Builder::new()
        .prefix("mneme-inet-")
        .tempdir()
        .map_err(|error| format!("cannot create the measurement scratch directory: {error}"))?;
    let home = scratch.path().join("home");
    let source_path = scratch.path().join("score.noble");
    let graph_path = scratch.path().join("score.ngraph");
    std::fs::create_dir(&home)
        .and_then(|()| std::fs::write(&source_path, &admitted.source_bytes))
        .and_then(|()| std::fs::write(&graph_path, &admitted.graph_bytes))
        .map_err(|error| format!("cannot stage the measurement inputs: {error}"))?;
    Ok(Setup {
        request_sha256,
        graph_id: request.program.graph_id_blake3.clone(),
        binary,
        binary_sha256,
        source_path,
        graph_path,
        graph_bytes: admitted.graph_bytes,
        home,
        scratch,
    })
}

fn binary_digest(binary: &std::path::Path, request: &super::Request) -> Result<String, String> {
    super::check::read_bounded(binary, request.limits.maximum_binary_bytes)
        .map(|bytes| super::check::hash_bytes(&bytes))
        .map_err(|failure| match failure {
            super::check::ReadFailure::TooLarge => {
                "the Noble executable exceeds its declared byte limit".to_owned()
            }
            super::check::ReadFailure::Unreadable(detail) => {
                format!("cannot read the Noble executable: {detail}")
            }
        })
}

/// Re-extract the graph from the frozen source with the pinned executable
/// and require exactly the bound graph.
fn verify_extraction(
    setup: &Setup,
    runner: &super::noble::Runner<'_>,
    request: &super::Request,
) -> Result<(u64, GraphExtraction), String> {
    let started = super::clock::start();
    let generated = setup.scratch.path().join("extracted.ngraph");
    let extracted = super::noble::extract(
        runner,
        (&setup.source_path, &generated),
        Some(&request.program.graph_id_blake3),
    )
    .map_err(|failure| format!("pinned Noble source extraction failed: {failure:?}"))?;
    let elapsed = super::clock::micros_since(started);
    if extracted.bytes != setup.graph_bytes
        || super::check::hash_bytes(&extracted.bytes) != request.program.graph_sha256
    {
        return Err("source extraction did not reproduce the bound graph".to_owned());
    }
    Ok((elapsed, extracted.extraction))
}

/// A prepared workload: its rows, oracle scores and vector file.
struct Workload {
    rows: Vec<(i64, i64)>,
    oracle: Vec<i64>,
    vector_path: std::path::PathBuf,
    input_sha256: String,
}

fn run_workload(
    setup: &Setup,
    runner: &super::noble::Runner<'_>,
    request: &super::Request,
    rows: usize,
    repetitions: u32,
) -> Result<WorkloadReport, String> {
    if rows > request.limits.maximum_rows {
        return Err(format!(
            "the row limit does not admit the {rows}-row workload"
        ));
    }
    let started = super::clock::start();
    let workload = prepare_workload(setup, request, rows)?;
    let input_preparation_micros = super::clock::micros_since(started);
    let attempts = usize::try_from(repetitions)
        .map_err(|_| "repetitions exceed this host's address space".to_owned())?;
    let mut samples = Vec::with_capacity(ARMS.len().saturating_mul(attempts));
    // Rotate the arm order each repetition so no arm always runs first.
    let mut order = ARMS;
    for repetition in 1..=repetitions {
        order.rotate_left(1);
        for arm in order {
            samples.push(time_arm(arm, repetition, runner, setup, &workload));
        }
    }
    Ok(WorkloadReport {
        rows,
        input_sha256: workload.input_sha256,
        input_preparation_micros,
        summaries: Vec::from(ARMS.map(|arm| summarize(arm, &samples))),
        samples,
    })
}

fn prepare_workload(
    setup: &Setup,
    request: &super::Request,
    rows: usize,
) -> Result<Workload, String> {
    let rows = generated_rows(rows, &request.score_domain);
    let oracle = admit_rows(&rows, &request.score_domain)?;
    let text = super::noble::vectors_text(&rows, request.limits.maximum_input_bytes)?;
    let vector_path = setup
        .scratch
        .path()
        .join(format!("rows-{}.vectors", rows.len()));
    std::fs::write(&vector_path, &text)
        .map_err(|error| format!("cannot write the workload vectors: {error}"))?;
    Ok(Workload {
        rows,
        oracle,
        vector_path,
        input_sha256: super::check::hash_bytes(text.as_bytes()),
    })
}

/// Deterministic rows spread over the score domain.
fn generated_rows(count: usize, domain: &super::protocol::ScoreDomain) -> Vec<(i64, i64)> {
    debug_assert!(domain.minimum_feature <= domain.maximum_feature);
    let Some(span) = std::num::NonZeroU64::new(
        domain
            .maximum_feature
            .abs_diff(domain.minimum_feature)
            .saturating_add(1),
    ) else {
        return Vec::new();
    };
    let rows: Vec<(i64, i64)> = (0_u64..)
        .take(count)
        .map(|index| {
            let x = index.wrapping_mul(X_STEP) % span;
            let y = index.wrapping_mul(Y_STEP).wrapping_add(1) % span;
            (
                domain.minimum_feature.saturating_add_unsigned(x),
                domain.minimum_feature.saturating_add_unsigned(y),
            )
        })
        .collect();
    debug_assert_eq!(rows.len(), count);
    rows
}

/// The host's admission of rows: the oracle score of each, refusing any row
/// outside the safe domain before any arm runs.
pub(super) fn admit_rows(
    rows: &[(i64, i64)],
    domain: &super::protocol::ScoreDomain,
) -> Result<Vec<i64>, String> {
    rows.iter()
        .map(|&(x, y)| super::score_oracle(super::protocol::ScoreFeatures { x, y }, domain))
        .collect()
}

/// The direct Rust arm: the score with checked arithmetic.
fn direct_scores(rows: &[(i64, i64)]) -> Option<Vec<i64>> {
    rows.iter()
        .map(|&(x, y)| {
            x.checked_mul(X_WEIGHT)?
                .checked_add(y.checked_mul(Y_WEIGHT)?)
        })
        .collect()
}

fn time_arm(
    arm: Arm,
    repetition: u32,
    runner: &super::noble::Runner<'_>,
    setup: &Setup,
    workload: &Workload,
) -> MeasurementSample {
    let started = super::clock::start();
    let evaluated = match arm.evaluator() {
        None => direct_scores(&workload.rows)
            .map(|scores| (scores, None))
            .ok_or(super::Outcome::Invalid),
        Some(evaluator) => super::noble::evaluate(
            runner,
            evaluator,
            (&setup.graph_path, &workload.vector_path),
            &super::noble::Expected {
                rows: workload.rows.len(),
                graph_id: &setup.graph_id,
            },
            None,
        )
        .map(|evaluation| {
            let total = (evaluator == super::noble::Evaluator::Net).then(|| {
                evaluation
                    .interactions
                    .iter()
                    .fold(0_u64, |sum, row| sum.saturating_add(*row))
            });
            (evaluation.scores, total)
        })
        .map_err(|failure| failure.outcome),
    };
    let elapsed_micros = super::clock::micros_since(started);
    let net_interactions = evaluated.as_ref().ok().and_then(|(_, total)| *total);
    let (outcome, exact_match, output_sha256) = match evaluated.map(|(scores, _)| scores) {
        Ok(scores) => {
            let is_exact = scores == workload.oracle;
            let outcome = if is_exact {
                super::Outcome::Complete
            } else {
                super::Outcome::Invalid
            };
            (outcome, Some(is_exact), Some(hash_scores(&scores)))
        }
        Err(outcome) => (outcome, None, None),
    };
    MeasurementSample {
        repetition,
        arm: arm.id().to_owned(),
        phase: arm.phase(repetition).to_owned(),
        outcome,
        elapsed_micros,
        exact_match,
        output_sha256,
        net_interactions,
    }
}

fn summarize(arm: Arm, samples: &[MeasurementSample]) -> ArmSummary {
    let mine = samples.iter().filter(|sample| sample.arm == arm.id());
    let first = mine.clone().find(|sample| sample.repetition == 1);
    let repeated: Vec<&MeasurementSample> = mine.filter(|sample| sample.repetition > 1).collect();
    let mut successes: Vec<u64> = repeated
        .iter()
        .filter(|sample| sample.outcome == super::Outcome::Complete)
        .map(|sample| sample.elapsed_micros)
        .collect();
    successes.sort_unstable();
    ArmSummary {
        arm: arm.id().to_owned(),
        first_outcome: first.map_or(super::Outcome::Unknown, |sample| sample.outcome),
        first_micros: first.map_or(0, |sample| sample.elapsed_micros),
        repeated_attempts: count(repeated.len()),
        repeated_successes: count(successes.len()),
        repeated_median_micros: median(&successes),
    }
}

/// A count of at most `REPETITIONS` attempts, saturating.
fn count(length: usize) -> u32 {
    (0..length).fold(0_u32, |total, _| total.saturating_add(1))
}

fn median(sorted: &[u64]) -> Option<u64> {
    let middle = sorted.len() / 2;
    match sorted.len() {
        0 => None,
        length if length % 2 == 1 => sorted.get(middle).copied(),
        _ => Some(sorted.get(middle - 1)?.midpoint(*sorted.get(middle)?)),
    }
}

pub(super) fn hash_scores(scores: &[i64]) -> String {
    let bytes: Vec<u8> = scores
        .iter()
        .flat_map(|score| score.to_le_bytes())
        .collect();
    super::check::hash_bytes(&bytes)
}

/// Process-boundary probes on the largest workload's vectors, then the two
/// host-admission probes.
fn run_probes(
    setup: &Setup,
    runner: &super::noble::Runner<'_>,
    request: &super::Request,
) -> Result<Vec<FailureSample>, String> {
    let workload = prepare_workload(setup, request, PROBE_ROWS)?;
    let mut samples: Vec<FailureSample> = failures::PROCESS_PROBES
        .into_iter()
        .map(|probe| failures::process_probe(probe, runner, setup, &workload))
        .collect();
    samples.extend(failures::admission_probes(setup, request));
    Ok(samples)
}
