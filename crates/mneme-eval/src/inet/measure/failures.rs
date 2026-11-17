//! Failure probes: each exercises one boundary and must report its own
//! distinct outcome, never a complete result.

/// A probe of the Noble process boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ProcessProbe {
    /// The executable does not exist.
    Unavailable,
    /// One unit of interaction fuel.
    Fuel,
    /// A one-millisecond process deadline.
    Deadline,
    /// The call is cancelled before it starts.
    Cancelled,
    /// A one-byte output cap.
    OutputCap,
}

pub(super) const PROCESS_PROBES: [ProcessProbe; 5] = [
    ProcessProbe::Unavailable,
    ProcessProbe::Fuel,
    ProcessProbe::Deadline,
    ProcessProbe::Cancelled,
    ProcessProbe::OutputCap,
];

impl ProcessProbe {
    fn name(self) -> &'static str {
        match self {
            ProcessProbe::Unavailable => "unavailable-executable",
            ProcessProbe::Fuel => "one-interaction-fuel",
            ProcessProbe::Deadline => "one-millisecond-deadline",
            ProcessProbe::Cancelled => "pre-cancelled-process",
            ProcessProbe::OutputCap => "output-cap",
        }
    }
}

/// Run the net evaluator on `workload` with one boundary broken.
pub(super) fn process_probe(
    probe: ProcessProbe,
    runner: &super::super::noble::Runner<'_>,
    setup: &super::Setup,
    workload: &super::Workload,
) -> super::FailureSample {
    let started = super::super::clock::start();
    let mut limits = runner.limits.clone();
    match probe {
        ProcessProbe::Fuel => limits.interaction_fuel = 1,
        ProcessProbe::Deadline => limits.timeout_millis = 1,
        ProcessProbe::OutputCap => limits.maximum_output_bytes = 1,
        ProcessProbe::Unavailable | ProcessProbe::Cancelled => {}
    }
    let missing = setup.scratch.path().join("no-such-noble");
    let cancelled = std::sync::atomic::AtomicBool::new(probe == ProcessProbe::Cancelled);
    let probe_runner = super::super::noble::Runner {
        binary: if probe == ProcessProbe::Unavailable {
            &missing
        } else {
            runner.binary
        },
        home: runner.home,
        limits: &limits,
    };
    let result = super::super::noble::evaluate(
        &probe_runner,
        super::super::noble::Evaluator::Net,
        (&setup.graph_path, &workload.vector_path),
        &super::super::noble::Expected {
            rows: workload.rows.len(),
            graph_id: &setup.graph_id,
        },
        Some(&cancelled),
    );
    let elapsed_micros = super::super::clock::micros_since(started);
    let (outcome, exit_code) = match result {
        Ok(_) => (super::super::Outcome::Complete, None),
        Err(failure) => (failure.outcome, failure.exit_code),
    };
    super::FailureSample {
        probe: probe.name().to_owned(),
        boundary: "noble-process".to_owned(),
        outcome,
        exit_code,
        elapsed_micros,
    }
}

/// The adapter's own checks before any process starts: a feature outside the
/// score's domain, and a graph with an operation outside the admitted profile.
pub(super) fn admission_probes(
    setup: &super::Setup,
    request: &super::super::Request,
) -> [super::FailureSample; 2] {
    let started = super::super::clock::start();
    let domain_outcome = match super::admit_rows(&[(-1, 0)], &request.score_domain) {
        Ok(_) => super::super::Outcome::Complete,
        Err(_) => super::super::Outcome::Refused,
    };
    let domain_micros = super::super::clock::micros_since(started);
    let started = super::super::clock::start();
    let unsupported = String::from_utf8_lossy(&setup.graph_bytes).replace("i64.add", "i64.eq");
    let operation_outcome = match super::super::check::graph_summary(unsupported.as_bytes()) {
        Ok(_) => super::super::Outcome::Complete,
        Err(_) => super::super::Outcome::Unsupported,
    };
    [
        super::FailureSample {
            probe: "out-of-domain-feature".to_owned(),
            boundary: "host-admission".to_owned(),
            outcome: domain_outcome,
            exit_code: None,
            elapsed_micros: domain_micros,
        },
        super::FailureSample {
            probe: "unsupported-operation".to_owned(),
            boundary: "host-admission".to_owned(),
            outcome: operation_outcome,
            exit_code: None,
            elapsed_micros: super::super::clock::micros_since(started),
        },
    ]
}
