//! Subprocess tests for the installed `mneme` binary.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn repository() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(relative: &str) -> PathBuf {
    repository().join("fixtures/evaluation").join(relative)
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .current_dir(repository())
        .output()
        .expect("command runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn transport_encode_decode_and_check_roundtrip() {
    // A record support file is a complete transport document.
    let document = fixture("typed-records/transport.json")
        .parent()
        .expect("parent")
        .join("records")
        .join("entity.json");
    let encoded = run(&["transport", "encode", document.to_str().expect("utf8 path")]);
    assert!(encoded.status.success(), "{}", stderr(&encoded));
    let hex = stdout(&encoded);
    let hex = hex.trim();
    assert!(!hex.is_empty());
    assert!(hex.bytes().all(|byte| byte.is_ascii_hexdigit()));

    let decoded = run(&["transport", "decode", "--hex", hex]);
    assert!(decoded.status.success(), "{}", stderr(&decoded));
    let decoded_json: serde_json::Value =
        serde_json::from_str(&stdout(&decoded)).expect("decoded JSON document");
    let expected: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&document).expect("fixture document"))
            .expect("fixture JSON");
    assert_eq!(
        decoded_json.get("value"),
        expected.get("value"),
        "transport decode must return the original tagged value"
    );

    let checked = run(&["transport", "check", document.to_str().expect("utf8 path")]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert!(stdout(&checked).contains("canonical"));
}

#[test]
fn record_validate_accepts_valid_and_rejects_unsupported_version() {
    let valid = fixture("typed-records/records/entity.json");
    let output = run(&["record", "validate", valid.to_str().expect("utf8 path")]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("valid entity"));
    assert!(stdout(&output).contains("schema=1"));
    assert!(stdout(&output).contains("scope=project:cedar"));

    let invalid = fixture("typed-records/records/entity-schema-version-2.json");
    let output = run(&["record", "validate", invalid.to_str().expect("utf8 path")]);
    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains("unsupported-schema-version"));
    assert!(stderr(&output).contains("$[0].schema-version"));
}

#[test]
fn record_digest_reports_explicit_metadata_and_lifecycle() {
    let assertion = fixture("typed-records/records/assertion-proposed.json");
    let output = run(&["record", "digest", assertion.to_str().expect("utf8 path")]);
    assert!(output.status.success(), "{}", stderr(&output));
    let digest: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("digest JSON");
    let record = &digest["records"][0];
    assert_eq!(record["kind"], "assertion");
    assert_eq!(record["lifecycle"], "proposed");
    assert_eq!(record["fullDigest"]["algorithm"], "sha256");
    assert_eq!(
        record["fullDigest"]["profile"],
        "preserves-canonical-binary-v1"
    );
    assert_eq!(record["fullDigest"]["boundary"], "full-record");
    assert_eq!(
        record["payloadDigest"]["boundary"], "payload",
        "payload and full-record boundaries stay distinct"
    );
}

#[test]
fn eval_reports_typed_records_and_refuses_to_claim_completion() {
    let report = repository().join("target/acceptance/cli-test-report.json");
    let output = run(&[
        "eval",
        "run",
        "--fixtures",
        "fixtures/evaluation",
        "--required",
        "acceptance/required-capabilities.json",
        "--report",
        report.to_str().expect("utf8 path"),
        "--generated-at",
        "2026-11-10T00:00:00Z",
        "--allow-incomplete",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let rendered = stdout(&output);
    assert!(rendered.contains("typed-records (add-preserves-record-model): passed"));
    assert!(rendered.contains("result: incomplete"));
    let report_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).expect("machine report"))
            .expect("report JSON");
    assert_eq!(report_json["format"], "mneme.evaluation-report");
    assert_eq!(report_json["satisfied"], false);
    let typed = report_json["capabilities"]
        .as_array()
        .expect("capabilities")
        .iter()
        .find(|capability| capability["capability"] == "typed-records")
        .expect("typed-records capability");
    assert_eq!(typed["status"], "passed");
    let totals = &report_json["totals"];
    assert_eq!(totals["failed"], 0);
    assert!(totals["passed"].as_u64().unwrap_or(0) >= 1);

    // Strict mode must not pretend the full plan is complete.
    let strict = run(&[
        "eval",
        "run",
        "--fixtures",
        "fixtures/evaluation",
        "--required",
        "acceptance/required-capabilities.json",
        "--report",
        report.to_str().expect("utf8 path"),
    ]);
    assert_eq!(strict.status.code(), Some(1), "{}", stderr(&strict));
    assert!(stdout(&strict).contains("result: incomplete"));
}

#[test]
fn eval_lists_the_registered_suites() {
    let output = run(&["eval", "list"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let suites = stdout(&output);
    for suite in [
        "typed-records/transport",
        "typed-records/schema",
        "typed-records/canonical",
        "typed-records/identity",
        "typed-records/time",
        "typed-records/evolution",
    ] {
        assert!(suites.contains(suite), "missing {suite} in {suites}");
    }
}
