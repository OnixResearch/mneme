use super::*;

const GRAPH: &str = "ngraph-ir/0 ngraph-i64/0\nsubject extracted bc290982c9c15c8f7acf454e1ef1f083ada26a96e5622be63db4bdc9a5dcf98a closure -\nslot input i64\nslot input i64\n%0 = input 0\n%1 = input 1\n%2 = const i64 7\n%3 = i64.mul %0 %2\n%4 = const i64 3\n%5 = i64.mul %1 %4\n%6 = i64.add %3 %5\nout %6\n";

fn request() -> Request {
    Request {
        format: protocol::REQUEST_FORMAT.to_owned(),
        version: protocol::SCHEMA_VERSION,
        request_id: "test-request".to_owned(),
        program: protocol::ProgramBinding {
            profile: "inet-score-7x3-i64/1".to_owned(),
            source_file: "score.noble".to_owned(),
            source_sha256: check::hash_bytes(protocol::SCORE_SOURCE.as_bytes()),
            graph_file: "score.ngraph".to_owned(),
            graph_sha256: check::hash_bytes(GRAPH.as_bytes()),
            graph_id_blake3: "0".repeat(64),
            program_revision: "mneme-score-7x3/1".to_owned(),
        },
        backend: protocol::BackendBinding {
            noble_source_revision: versions::NOBLE_SOURCE_REVISION.to_owned(),
            binary_sha256: format!("sha256:{}", "1".repeat(64)),
            net_contract_revision: versions::NET_CONTRACT_REVISION.to_owned(),
            lowering_revision: versions::LOWERING_REVISION.to_owned(),
            rule_revision: versions::RULE_REVISION.to_owned(),
            representation_revision: versions::REPRESENTATION_REVISION.to_owned(),
            toolchain: "test toolchain".to_owned(),
            build_artifact_path: "/scratch/noble".to_owned(),
        },
        score_domain: protocol::ScoreDomain {
            revision: "score-7x-3y-safe-domain/1".to_owned(),
            minimum_feature: 0,
            maximum_feature: 1_000_000,
        },
        limits: protocol::Limits {
            maximum_rows: 8192,
            maximum_source_bytes: 1024,
            maximum_graph_bytes: 16_384,
            maximum_input_bytes: 16_777_216,
            maximum_output_bytes: 16_777_216,
            timeout_millis: 30_000,
            interaction_fuel: 2_097_152,
            maximum_binary_bytes: 536_870_912,
        },
    }
}

/// A request directory holding `source` and `graph` under the bound names.
fn assets(source: &str, graph: &str) -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("request directory");
    std::fs::write(directory.path().join("score.noble"), source).expect("source");
    std::fs::write(directory.path().join("score.ngraph"), graph).expect("graph");
    directory
}

#[test]
fn the_oracles_are_exact_at_every_i64_boundary() {
    assert_eq!(
        wrapping_oracle(i64::MAX, 1),
        (i64::MIN, i64::MAX - 1, i64::MAX)
    );
    assert_eq!(
        wrapping_oracle(i64::MIN, -1),
        (i64::MAX, i64::MIN + 1, i64::MIN)
    );
    assert_eq!(wrapping_oracle(i64::MAX, i64::MAX).2, 1);
    let edge = 1_i64 << 53;
    assert_eq!(wrapping_oracle(edge, edge + 1).0, (1_i64 << 54) + 1);
    let domain = request().score_domain;
    assert_eq!(
        score_oracle(protocol::ScoreFeatures { x: 3, y: 0 }, &domain),
        Ok(21)
    );
    assert_eq!(
        score_oracle(protocol::ScoreFeatures { x: 0, y: 7 }, &domain),
        Ok(21)
    );
    assert_eq!(
        score_oracle(
            protocol::ScoreFeatures {
                x: 1_000_000,
                y: 1_000_000
            },
            &domain
        ),
        Ok(10_000_000)
    );
    assert!(score_oracle(protocol::ScoreFeatures { x: -1, y: 0 }, &domain).is_err());
    assert!(
        score_oracle(protocol::ScoreFeatures { x: 0, y: 1_000_001 }, &domain).is_err(),
        "never clamped"
    );
}

#[test]
fn admission_accepts_only_the_frozen_source_and_its_bound_graph() {
    let directory = assets(protocol::SCORE_SOURCE, GRAPH);
    assert!(check::admit(&request(), directory.path()).is_ok());
    let swapped_source = assets("swap 3 * swap 7 * +\n", GRAPH);
    assert!(check::admit(&request(), swapped_source.path()).is_err());
    let swapped_graph = assets(
        protocol::SCORE_SOURCE,
        &GRAPH.replace("const i64 7", "const i64 8"),
    );
    assert!(check::admit(&request(), swapped_graph.path()).is_err());
    let mut other_program = request();
    other_program.program.source_sha256 = check::hash_bytes(b"swap 3 * swap 7 * +\n");
    assert!(
        check::validate_request(&other_program).is_err(),
        "a request may not name a source other than the frozen score"
    );
}

#[test]
fn graph_admission_refuses_operations_and_shapes_outside_the_profile() {
    assert!(check::graph_summary(GRAPH.as_bytes()).is_ok());
    for refused in [
        GRAPH.replace("i64.add", "i64.eq"),
        GRAPH.replace("%3 = i64.mul %0 %2", "%3 = i64.mul %0 %4"),
        GRAPH.replace("%2 = const", "%7 = const"),
        GRAPH
            .replace("slot input i64\nslot input i64\n", "slot input i64\n")
            .replace("%1 = input 1", "%1 = input 0"),
        GRAPH.replace("ngraph-i64/0", "ngraph-i64/1"),
    ] {
        assert!(
            check::graph_summary(refused.as_bytes()).is_err(),
            "admitted {refused:?}"
        );
    }
}

fn invocation(outcome: Outcome, exit_code: i32, lines: &str) -> process::Invocation {
    process::Invocation {
        outcome,
        stdout: lines.as_bytes().to_vec(),
        exit_code: Some(exit_code),
    }
}

fn header(backend: Option<&str>) -> serde_json::Value {
    let mut header = serde_json::json!({
        "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
        "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
        "graph": "graph-id", "snapshot": null
    });
    if let Some(backend) = backend {
        header["backend"] = serde_json::json!(backend);
    }
    header
}

fn net_report(outputs: &[&str], row_order: &[usize]) -> String {
    let mut text = format!("{}\n", header(Some("net")));
    for &index in row_order {
        let row = serde_json::json!({
            "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
            "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
            "vector": index, "backend": "net", "outputs": [outputs[index]],
            "interactions": 9, "peak_live_agents": 2, "final_wires": 0, "retained_bytes": 64
        });
        text.push_str(&format!("{row}\n"));
    }
    text
}

fn parse_net(lines: &str, rows: usize) -> Result<noble::Evaluation, noble::Failure> {
    noble::parse_evaluation(
        &invocation(Outcome::Complete, 0, lines),
        noble::Evaluator::Net,
        &noble::Expected {
            rows,
            graph_id: "graph-id",
        },
    )
}

#[test]
fn a_net_readback_must_hold_every_row_once_in_order() {
    let complete = parse_net(&net_report(&["i64:21", "i64:22"], &[0, 1]), 2).expect("complete");
    assert_eq!(complete.scores, vec![21, 22]);
    assert_eq!(complete.interactions, vec![9, 9]);
    let full_width = parse_net(
        &net_report(
            &["i64:9223372036854775807", "i64:-9223372036854775808"],
            &[0, 1],
        ),
        2,
    )
    .expect("full width");
    assert_eq!(full_width.scores, vec![i64::MAX, i64::MIN]);
    for (broken, rows) in [
        (net_report(&["i64:21", "i64:22"], &[0]), 2),
        (net_report(&["i64:21", "i64:22"], &[1, 0]), 2),
        (net_report(&["i64:21", "i64:22"], &[0, 0]), 2),
        (net_report(&["i64:21", "i64:22"], &[0, 1]), 1),
        (net_report(&["21", "i64:22"], &[0, 1]), 2),
        (
            net_report(&["i64:21", "i64:22"], &[0, 1]).replace("graph-id", "other"),
            2,
        ),
        (
            net_report(&["i64:21", "i64:22"], &[0, 1]).replace("\"net\"", "\"packed\""),
            2,
        ),
    ] {
        let parsed = parse_net(&broken, rows);
        assert_eq!(
            parsed.err().map(|failure| failure.outcome),
            Some(Outcome::Invalid),
            "{broken}"
        );
    }
}

#[test]
fn a_packed_readback_must_not_carry_net_fields() {
    let row = serde_json::json!({
        "schema": "noble-ngraph-report/v1", "command": "eval", "stage": "evaluation",
        "outcome": "normal", "code": null, "site": null, "guest_requests": 0,
        "vector": 0, "outputs": ["i64:21"]
    });
    let expected = noble::Expected {
        rows: 1,
        graph_id: "graph-id",
    };
    let packed = format!("{}\n{row}\n", header(None));
    let parsed = noble::parse_evaluation(
        &invocation(Outcome::Complete, 0, &packed),
        noble::Evaluator::Packed,
        &expected,
    );
    assert_eq!(
        parsed.map(|evaluation| evaluation.scores).ok(),
        Some(vec![21])
    );
    let mislabelled = noble::parse_evaluation(
        &invocation(Outcome::Complete, 0, &packed),
        noble::Evaluator::Net,
        &expected,
    );
    assert!(
        mislabelled.is_err(),
        "a packed readback is not a net result"
    );
}

#[test]
fn noble_exit_codes_and_failure_codes_classify_distinctly() {
    assert_eq!(process::classify_exit_code(Some(0)), Outcome::Complete);
    assert_eq!(process::classify_exit_code(Some(1)), Outcome::Invalid);
    assert_eq!(process::classify_exit_code(Some(2)), Outcome::Refused);
    assert_eq!(process::classify_exit_code(Some(4)), Outcome::Unsupported);
    assert_eq!(process::classify_exit_code(Some(5)), Outcome::Exhausted);
    assert_eq!(process::classify_exit_code(Some(3)), Outcome::Unknown);
    assert_eq!(process::classify_exit_code(None), Outcome::Unknown);
    let line = |code: &str| {
        format!(
            "{}\n",
            serde_json::json!({"outcome": "reject", "code": code})
        )
    };
    assert_eq!(
        noble::failure_code(line("E-NET-INTERNAL-INVALID").as_bytes()).as_deref(),
        Some("E-NET-INTERNAL-INVALID")
    );
    assert_eq!(noble::failure_code(b"not json\n"), None);
    let refused =
        |code: &str| noble::failure_of(&invocation(Outcome::Refused, 2, &line(code))).outcome;
    assert_eq!(refused("E-NET-INTERNAL-INVALID"), Outcome::Invalid);
    assert_eq!(refused("E-NET-REFUSED"), Outcome::Invalid);
    assert_eq!(refused("E-VECTOR-SHAPE"), Outcome::Refused);
}

#[test]
fn vectors_are_canonical_decimal_rows_within_their_limit() {
    let text = noble::vectors_text(&[(i64::MIN, i64::MAX), (0, 7)], 1024).expect("vectors");
    assert_eq!(
        text,
        "noble-ngraph-vectors/0\ntypes i64 i64\nv -9223372036854775808 9223372036854775807\nv 0 7\n"
    );
    assert!(noble::vectors_text(&[(0, 7)], 10).is_err());
}

#[test]
fn a_deadline_stops_the_whole_process_group_promptly() {
    let directory = tempfile::tempdir().expect("home");
    let mut limits = request().limits;
    limits.timeout_millis = 100;
    let started = std::time::Instant::now();
    let invocation = process::invoke(&process::Call {
        executable: std::path::Path::new("/bin/sh"),
        // Builtins only: the cleared environment finds no external `sleep`.
        arguments: &[
            "-c".into(),
            "(while :; do :; done) & while :; do :; done".into(),
        ],
        home: directory.path(),
        limits: &limits,
        cancelled: None,
    });
    assert_eq!(invocation.outcome, Outcome::Timeout);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(10),
        "a background child holding the output pipe must not block the call"
    );
}
