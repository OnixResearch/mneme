//! Full-width controls: small programs whose results wrap, run through both
//! Noble evaluators and checked against the exact modulo-2^64 oracle.

/// The largest integer every double can still tell from its successor.
const PRECISION_EDGE: i64 = 1 << 53;

/// One control program and its exact expected result.
struct Control {
    name: &'static str,
    source: &'static str,
    expected: fn(i64, i64) -> i64,
}

/// Noble's stack holds `x` then `y`, so `swap` puts `y` first.
const CONTROLS: [Control; 4] = [
    Control {
        name: "wrapping-add",
        source: "swap +\n",
        expected: sum,
    },
    Control {
        name: "source-y-minus-x",
        source: "swap -\n",
        expected: y_minus_x,
    },
    Control {
        name: "wrapping-multiply",
        source: "swap *\n",
        expected: product,
    },
    Control {
        name: "fanout-wrapping-composition",
        source: "dup * swap 3 * + 7 -\n",
        expected: fanout,
    },
];

/// Rows whose sum, difference and product each overflow somewhere, plus the
/// pair a floating-point transport would merge.
const ROWS: [(i64, i64); 9] = [
    (i64::MAX, i64::MIN),
    (i64::MIN, i64::MAX),
    (-1, 2),
    (3, 0),
    (i64::MAX, 1),
    (i64::MIN, -1),
    (i64::MAX, i64::MAX),
    (1, i64::MIN),
    (PRECISION_EDGE, PRECISION_EDGE + 1),
];

fn sum(x: i64, y: i64) -> i64 {
    super::super::wrapping_oracle(y, x).0
}

fn y_minus_x(x: i64, y: i64) -> i64 {
    super::super::wrapping_oracle(y, x).1
}

fn product(x: i64, y: i64) -> i64 {
    super::super::wrapping_oracle(y, x).2
}

/// `y*y + 3*x - 7`, computed exactly and then reduced modulo 2^64.
fn fanout(x: i64, y: i64) -> i64 {
    super::super::low_bits(i128::from(y) * i128::from(y) + 3 * i128::from(x) - 7)
}

/// Run every control on both Noble evaluators.
pub(super) fn run(
    scratch: &std::path::Path,
    runner: &super::super::noble::Runner<'_>,
) -> Result<Vec<super::ControlResult>, String> {
    let text = super::super::noble::vectors_text(&ROWS, runner.limits.maximum_input_bytes)?;
    let vectors = scratch.join("controls.vectors");
    std::fs::write(&vectors, &text)
        .map_err(|error| format!("cannot write the control vectors: {error}"))?;
    let input_sha256 = super::super::check::hash_bytes(text.as_bytes());
    let mut results = Vec::with_capacity(CONTROLS.len() * 2);
    for (index, control) in CONTROLS.iter().enumerate() {
        let source = scratch.join(format!("control-{index}.noble"));
        std::fs::write(&source, control.source)
            .map_err(|error| format!("cannot write a control source: {error}"))?;
        let graph = extracted_graph(
            runner,
            &source,
            &scratch.join(format!("control-{index}.ngraph")),
        );
        for arm in [super::Arm::NoblePacked, super::Arm::NobleNet] {
            results.push(evaluate_control(
                runner,
                control,
                arm,
                &graph,
                (&vectors, &input_sha256),
            ));
        }
    }
    Ok(results)
}

/// The control's graph, admitted by the same rules as the score's, or the
/// outcome that stopped it.
fn extracted_graph(
    runner: &super::super::noble::Runner<'_>,
    source: &std::path::Path,
    graph: &std::path::Path,
) -> Result<(super::super::noble::GraphArtifact, std::path::PathBuf), super::super::Outcome> {
    let artifact = super::super::noble::extract(runner, (source, graph), None)
        .map_err(|failure| failure.outcome)?;
    let summary = super::super::check::graph_summary(&artifact.bytes)
        .map_err(|_| super::super::Outcome::Unsupported)?;
    if summary.inputs != 2 || summary.input_nodes != 2 || summary.outputs != 1 {
        return Err(super::super::Outcome::Unsupported);
    }
    Ok((artifact, graph.to_path_buf()))
}

fn evaluate_control(
    runner: &super::super::noble::Runner<'_>,
    control: &Control,
    arm: super::Arm,
    graph: &Result<(super::super::noble::GraphArtifact, std::path::PathBuf), super::super::Outcome>,
    (vectors, input_sha256): (&std::path::Path, &str),
) -> super::ControlResult {
    let expected: Vec<i64> = ROWS
        .iter()
        .map(|&(x, y)| (control.expected)(x, y))
        .collect();
    let started = super::super::clock::start();
    let evaluated = match (graph, arm.evaluator()) {
        (Ok((artifact, path)), Some(evaluator)) => super::super::noble::evaluate(
            runner,
            evaluator,
            (path, vectors),
            &super::super::noble::Expected {
                rows: ROWS.len(),
                graph_id: &artifact.id,
            },
            None,
        )
        .map(|evaluation| evaluation.scores)
        .map_err(|failure| failure.outcome),
        (Ok(_), None) => Err(super::super::Outcome::Unsupported),
        (Err(outcome), _) => Err(*outcome),
    };
    let elapsed_micros = super::super::clock::micros_since(started);
    let exact_match = evaluated.as_ref().ok().map(|scores| *scores == expected);
    super::ControlResult {
        name: control.name.to_owned(),
        arm: arm.id().to_owned(),
        source_sha256: super::super::check::hash_bytes(control.source.as_bytes()),
        graph_sha256: graph
            .as_ref()
            .ok()
            .map(|(artifact, _)| super::super::check::hash_bytes(&artifact.bytes)),
        graph_id_blake3: graph.as_ref().ok().map(|(artifact, _)| artifact.id.clone()),
        input_sha256: input_sha256.to_owned(),
        output_sha256: evaluated
            .as_ref()
            .ok()
            .map(|scores| super::hash_scores(scores)),
        expected_output_sha256: super::hash_scores(&expected),
        outcome: match (&evaluated, exact_match) {
            (Ok(_), Some(true)) => super::super::Outcome::Complete,
            (Ok(_), Some(false) | None) => super::super::Outcome::Invalid,
            (Err(outcome), _) => *outcome,
        },
        exact_match,
        elapsed_micros,
    }
}
