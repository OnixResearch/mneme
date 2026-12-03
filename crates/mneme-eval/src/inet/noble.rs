//! Noble's `ngraph` commands and the strict reading of their JSON reports.

const REPORT_SCHEMA: &str = "noble-ngraph-report/v1";
const GRAPH_PROFILE: &str = "ngraph-i64/0";
const VECTOR_HEADER: &str = "noble-ngraph-vectors/0\ntypes i64 i64\n";
const VECTOR_LINE_BYTES: usize = 48;

/// Which of Noble's evaluators runs a graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Evaluator {
    /// The default compiled, packed graph evaluator.
    Packed,
    /// The revision-3 interaction-net reducer (`--net`).
    Net,
}

/// The Noble executable, the private directory it runs with, and its limits.
pub(super) struct Runner<'a> {
    pub(super) binary: &'a std::path::Path,
    pub(super) home: &'a std::path::Path,
    pub(super) limits: &'a super::protocol::Limits,
}

/// A failed Noble step: its outcome class and the process exit code.
#[derive(Debug)]
pub(super) struct Failure {
    pub(super) outcome: super::Outcome,
    pub(super) exit_code: Option<i32>,
}

/// An extracted graph: its bytes, Noble's identity and extraction statistics.
pub(super) struct GraphArtifact {
    pub(super) bytes: Vec<u8>,
    pub(super) id: String,
    pub(super) extraction: super::measure::GraphExtraction,
}

/// The rows' scores in input order, and the net's interactions per row.
pub(super) struct Evaluation {
    pub(super) scores: Vec<i64>,
    pub(super) interactions: Vec<u64>,
}

/// What a complete evaluation must contain: one row per input, of one graph.
pub(super) struct Expected<'a> {
    pub(super) rows: usize,
    pub(super) graph_id: &'a str,
}

#[derive(serde::Deserialize)]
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

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    graph: String,
    snapshot: Option<String>,
    backend: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    schema: String,
    command: String,
    stage: String,
    outcome: String,
    code: Option<String>,
    site: Option<String>,
    guest_requests: u64,
    vector: usize,
    backend: Option<String>,
    outputs: Vec<String>,
    interactions: Option<u64>,
    peak_live_agents: Option<u64>,
    final_wires: Option<u64>,
    retained_bytes: Option<u64>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum ReportLine {
    Header(Header),
    Row(Row),
}

/// Run Noble's source extraction, check its single report and read the
/// generated graph. `expected_graph` binds the identity when it is known.
pub(super) fn extract(
    runner: &Runner<'_>,
    (source, graph): (&std::path::Path, &std::path::Path),
    expected_graph: Option<&str>,
) -> Result<GraphArtifact, Failure> {
    let arguments = [
        "ngraph".into(),
        "extract".into(),
        source.as_os_str().to_owned(),
        "--inputs".into(),
        "i64,i64".into(),
        "--out".into(),
        graph.as_os_str().to_owned(),
        "--profile".into(),
        GRAPH_PROFILE.into(),
    ];
    let invocation = call(runner, &arguments, None);
    if invocation.outcome != super::Outcome::Complete {
        return Err(failure_of(&invocation));
    }
    let mut reports =
        parse_lines::<ExtractionReport>(&invocation.stdout).map_err(|_| invalid(&invocation))?;
    let (Some(report), None) = (reports.pop(), reports.pop()) else {
        return Err(invalid(&invocation));
    };
    let (id, extraction) =
        checked_extraction(report, expected_graph).ok_or_else(|| invalid(&invocation))?;
    let bytes = super::check::read_bounded(graph, runner.limits.maximum_graph_bytes).map_err(
        |failure| Failure {
            outcome: match failure {
                super::check::ReadFailure::TooLarge => super::Outcome::Exhausted,
                super::check::ReadFailure::Unreadable(_) => super::Outcome::Invalid,
            },
            exit_code: invocation.exit_code,
        },
    )?;
    Ok(GraphArtifact {
        bytes,
        id,
        extraction,
    })
}

/// The graph identity and statistics of a normal two-input, one-output
/// `ngraph-i64/0` extraction, or `None` for any other report.
fn checked_extraction(
    report: ExtractionReport,
    expected_graph: Option<&str>,
) -> Option<(String, super::measure::GraphExtraction)> {
    let is_expected = is_normal_extraction(&report)
        && has_frozen_extraction_profile(&report)
        && is_bound(&report, expected_graph);
    if !is_expected || report.subject.trim().is_empty() {
        return None;
    }
    Some(project_extraction(report))
}

/// Whether the report's graph identity matches the expected identity, or is
/// merely non-empty when no identity is bound.
fn is_bound(report: &ExtractionReport, expected_graph: Option<&str>) -> bool {
    expected_graph.map_or(!report.graph.trim().is_empty(), |expected| {
        report.graph == expected
    })
}

/// Whether the report is a normal, non-error extraction.
fn is_normal_extraction(report: &ExtractionReport) -> bool {
    report.schema == REPORT_SCHEMA
        && report.command == "extract"
        && report.stage == "extraction"
        && report.outcome == "normal"
        && report.code.is_none()
        && report.site.is_none()
        && report.guest_requests == 0
}

/// Whether the extraction declares exactly the frozen two-input, one-output
/// `ngraph-i64/0` profile.
fn has_frozen_extraction_profile(report: &ExtractionReport) -> bool {
    report.profile == GRAPH_PROFILE
        && report.inputs == ["i64", "i64"]
        && report.outputs == ["i64"]
        && report.params == 0
}

/// The checked graph identity and extraction statistics.
fn project_extraction(report: ExtractionReport) -> (String, super::measure::GraphExtraction) {
    (
        report.graph,
        super::measure::GraphExtraction {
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
    )
}

/// Evaluate `graph` over the rows in `vectors` with one of Noble's evaluators
/// in a fresh process, returning only a complete, checked readback.
pub(super) fn evaluate(
    runner: &Runner<'_>,
    evaluator: Evaluator,
    (graph, vectors): (&std::path::Path, &std::path::Path),
    expected: &Expected<'_>,
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Evaluation, Failure> {
    let mut arguments = vec![
        "ngraph".into(),
        "eval".into(),
        graph.as_os_str().to_owned(),
        vectors.as_os_str().to_owned(),
    ];
    if evaluator == Evaluator::Net {
        arguments.push("--net".into());
    }
    arguments.extend([
        "--fuel".into(),
        runner.limits.interaction_fuel.to_string().into(),
    ]);
    let invocation = call(runner, &arguments, cancelled);
    if invocation.outcome != super::Outcome::Complete {
        return Err(failure_of(&invocation));
    }
    parse_evaluation(&invocation, evaluator, expected)
}

fn call(
    runner: &Runner<'_>,
    arguments: &[std::ffi::OsString],
    cancelled: Option<&std::sync::atomic::AtomicBool>,
) -> super::process::Invocation {
    super::process::invoke(&super::process::Call {
        executable: runner.binary,
        arguments,
        home: runner.home,
        limits: runner.limits,
        cancelled,
    })
}

/// The failure a non-complete call reports. Noble exits 2 for every reject,
/// so its failure line's code separates a net that refused or broke an
/// invariant (an invalid computation) from a refused input.
pub(super) fn failure_of(invocation: &super::process::Invocation) -> Failure {
    let outcome = if invocation.outcome == super::Outcome::Refused {
        match failure_code(&invocation.stdout).as_deref() {
            Some("E-NET-REFUSED" | "E-NET-INTERNAL-INVALID") => super::Outcome::Invalid,
            Some(_) | None => super::Outcome::Refused,
        }
    } else {
        invocation.outcome
    };
    Failure {
        outcome,
        exit_code: invocation.exit_code,
    }
}

/// The `code` of the first report line that carries one.
pub(super) fn failure_code(stdout: &[u8]) -> Option<String> {
    std::str::from_utf8(stdout).ok()?.lines().find_map(|line| {
        serde_json::from_str::<serde_json::Value>(line)
            .ok()?
            .get("code")?
            .as_str()
            .map(str::to_owned)
    })
}

fn invalid(invocation: &super::process::Invocation) -> Failure {
    Failure {
        outcome: super::Outcome::Invalid,
        exit_code: invocation.exit_code,
    }
}

/// Read a complete evaluation: one normal header for the expected graph and
/// backend, then exactly one normal row per input, in input order.
pub(super) fn parse_evaluation(
    invocation: &super::process::Invocation,
    evaluator: Evaluator,
    expected: &Expected<'_>,
) -> Result<Evaluation, Failure> {
    let lines = parse_lines::<ReportLine>(&invocation.stdout).map_err(|_| invalid(invocation))?;
    if lines.len() != expected.rows.saturating_add(1) {
        return Err(invalid(invocation));
    }
    let mut lines = lines.into_iter();
    let Some(ReportLine::Header(header)) = lines.next() else {
        return Err(invalid(invocation));
    };
    if !is_expected_header(&header, evaluator, expected.graph_id) {
        return Err(invalid(invocation));
    }
    let mut scores = Vec::with_capacity(expected.rows);
    let mut interactions = Vec::with_capacity(expected.rows);
    for (index, line) in lines.enumerate() {
        let ReportLine::Row(row) = line else {
            return Err(invalid(invocation));
        };
        let (score, row_interactions) =
            checked_row(&row, evaluator, index).ok_or_else(|| invalid(invocation))?;
        scores.push(score);
        interactions.extend(row_interactions);
    }
    Ok(Evaluation {
        scores,
        interactions,
    })
}

fn is_expected_header(header: &Header, evaluator: Evaluator, graph_id: &str) -> bool {
    let backend = match evaluator {
        Evaluator::Packed => None,
        Evaluator::Net => Some("net"),
    };
    header.schema == REPORT_SCHEMA
        && header.command == "eval"
        && header.stage == "evaluation"
        && header.outcome == "normal"
        && header.code.is_none()
        && header.site.is_none()
        && header.guest_requests == 0
        && header.graph == graph_id
        && header.snapshot.is_none()
        && header.backend.as_deref() == backend
}

/// One row's exact I64 score, and for the net its interactions, or `None`
/// for a row that is not the normal, complete row at `index`.
fn checked_row(row: &Row, evaluator: Evaluator, index: usize) -> Option<(i64, Option<u64>)> {
    let is_normal = row.schema == REPORT_SCHEMA
        && row.command == "eval"
        && row.stage == "evaluation"
        && row.outcome == "normal"
        && row.code.is_none()
        && row.site.is_none()
        && row.guest_requests == 0
        && row.vector == index;
    let has_backend_fields = match evaluator {
        Evaluator::Packed => {
            row.backend.is_none()
                && row.interactions.is_none()
                && row.peak_live_agents.is_none()
                && row.final_wires.is_none()
                && row.retained_bytes.is_none()
        }
        Evaluator::Net => {
            row.backend.as_deref() == Some("net")
                && row.interactions.is_some()
                && row.peak_live_agents.is_some_and(|agents| agents > 0)
                && row.final_wires.is_some()
                && row.retained_bytes.is_some_and(|bytes| bytes > 0)
        }
    };
    let [output] = row.outputs.as_slice() else {
        return None;
    };
    let score = output.strip_prefix("i64:")?.parse::<i64>().ok()?;
    (is_normal && has_backend_fields).then_some((score, row.interactions))
}

/// Serialize rows as Noble's versioned vector file, within `maximum` bytes.
pub(super) fn vectors_text(rows: &[(i64, i64)], maximum: usize) -> Result<String, String> {
    let mut text = String::with_capacity(
        rows.len()
            .saturating_mul(VECTOR_LINE_BYTES)
            .saturating_add(VECTOR_HEADER.len()),
    );
    text.push_str(VECTOR_HEADER);
    for (x, y) in rows {
        text.push_str(&format!("v {x} {y}\n"));
        if text.len() > maximum {
            return Err("vector serialization exceeds its declared byte limit".to_owned());
        }
    }
    Ok(text)
}

fn parse_lines<T: for<'de> serde::Deserialize<'de>>(stdout: &[u8]) -> Result<Vec<T>, String> {
    let text = std::str::from_utf8(stdout).map_err(|_| "Noble output is not UTF-8".to_owned())?;
    if text.is_empty() {
        return Err("Noble output is empty".to_owned());
    }
    text.split_terminator('\n')
        .map(|line| {
            serde_json::from_str(line)
                .map_err(|error| format!("invalid Noble report line: {error}"))
        })
        .collect()
}
