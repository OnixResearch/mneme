//! Harness honesty tests: absent runners and skipped cases never count as pass.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic; cleanup is best-effort
#![allow(clippy::unwrap_used, clippy::expect_used)]

#[allow(unknown_lints, ambient_clock, ambient_env)] // test scratch-path uniquifier
fn scratch(name: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("mneme-eval-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).expect("scratch dir");
    path
}

fn write(root: &std::path::Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, contents).expect("write fixture");
}

fn passing_transport_fixture() -> &'static str {
    r#"{
      "format": "mneme.fixture-file",
      "version": 1,
      "suite": "typed-records/transport",
      "cases": [
        {
          "id": "symbol-roundtrip",
          "expect": "roundtrip",
          "value": { "t": "symbol", "v": "alpha" }
        }
      ]
    }"#
}

#[test]
#[allow(unknown_lints, ignored_result)] // lint boundary documented at the implementation
fn missing_runner_is_unimplemented_and_never_satisfied() {
    let root = scratch("missing-runner");
    write(
        &root,
        "manifest.json",
        r#"{
          "format": "mneme.evaluation-fixtures",
          "version": 1,
          "fixtures": [
            {
              "id": "transport",
              "suite": "typed-records/transport",
              "path": "transport.json"
            }
          ]
        }"#,
    );
    write(&root, "transport.json", passing_transport_fixture());
    write(
        &root,
        "required.json",
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [
            {
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            },
            {
              "capability": "workspace-transactions",
              "change": "add-canonical-workspace",
              "suites": ["workspace/commit"]
            }
          ]
        }"#,
    );
    let required: mneme_eval::RequiredCapabilities = serde_json::from_str(
        &std::fs::read_to_string(root.join("required.json")).expect("required"),
    )
    .expect("required JSON");
    let report = mneme_eval::run(&root, &required, None).expect("harness run");
    let typed = report
        .capabilities
        .iter()
        .find(|capability| capability.capability == "typed-records")
        .expect("typed-records");
    assert_eq!(typed.status, mneme_eval::Status::Passed);
    let workspace = report
        .capabilities
        .iter()
        .find(|capability| capability.capability == "workspace-transactions")
        .expect("workspace");
    assert_eq!(workspace.status, mneme_eval::Status::Unimplemented);
    assert!(!report.satisfied);
    assert!(
        report
            .reasons
            .iter()
            .any(|reason| reason.contains("workspace-transactions"))
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[allow(unknown_lints, ignored_result)] // lint boundary documented at the implementation
fn failed_and_skipped_cases_are_not_passes() {
    let root = scratch("failed-skip");
    write(
        &root,
        "manifest.json",
        r#"{
          "format": "mneme.evaluation-fixtures",
          "version": 1,
          "fixtures": [
            {
              "id": "transport",
              "suite": "typed-records/transport",
              "path": "transport.json"
            }
          ]
        }"#,
    );
    write(
        &root,
        "transport.json",
        r#"{
          "format": "mneme.fixture-file",
          "version": 1,
          "suite": "typed-records/transport",
          "cases": [
            {
              "id": "accepts-invalid-integer",
              "expect": "reject",
              "value": { "t": "int", "v": "7" }
            },
            {
              "id": "explicitly-skipped",
              "expect": "roundtrip",
              "skip": "reader adapter is not available",
              "value": { "t": "bool", "v": true }
            }
          ]
        }"#,
    );
    write(
        &root,
        "required.json",
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [
            {
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }
          ]
        }"#,
    );
    let required: mneme_eval::RequiredCapabilities = serde_json::from_str(
        &std::fs::read_to_string(root.join("required.json")).expect("required"),
    )
    .expect("required JSON");
    let report = mneme_eval::run(&root, &required, None).expect("harness run");
    assert_eq!(report.totals.failed, 1);
    assert_eq!(report.totals.skipped, 1);
    assert_eq!(report.totals.passed, 0);
    assert!(!report.satisfied);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[allow(unknown_lints, ignored_result)] // lint boundary documented at the implementation
fn required_suite_without_fixtures_is_unimplemented() {
    let root = scratch("no-fixtures");
    write(
        &root,
        "manifest.json",
        r#"{
          "format": "mneme.evaluation-fixtures",
          "version": 1,
          "fixtures": []
        }"#,
    );
    write(
        &root,
        "required.json",
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [
            {
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }
          ]
        }"#,
    );
    let required: mneme_eval::RequiredCapabilities = serde_json::from_str(
        &std::fs::read_to_string(root.join("required.json")).expect("required"),
    )
    .expect("required JSON");
    let report = mneme_eval::run(&root, &required, None).expect("harness run");
    let suite = &report.suites[0];
    assert_eq!(suite.status, mneme_eval::Status::Unimplemented);
    assert_eq!(report.totals.passed, 0);
    assert!(!report.satisfied);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
#[allow(unknown_lints, ignored_result)] // lint boundary documented at the implementation
fn unsupported_fixture_or_manifest_versions_are_refused() {
    let root = scratch("versions");
    write(
        &root,
        "manifest.json",
        r#"{
          "format": "mneme.evaluation-fixtures",
          "version": 2,
          "fixtures": []
        }"#,
    );
    write(
        &root,
        "required.json",
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": []
        }"#,
    );
    let required: mneme_eval::RequiredCapabilities = serde_json::from_str(
        &std::fs::read_to_string(root.join("required.json")).expect("required"),
    )
    .expect("required JSON");
    assert!(mneme_eval::run(&root, &required, None).is_err());

    write(
        &root,
        "manifest.json",
        r#"{
          "format": "mneme.evaluation-fixtures",
          "version": 1,
          "fixtures": [
            {
              "id": "transport",
              "suite": "typed-records/transport",
              "path": "transport.json"
            }
          ]
        }"#,
    );
    write(
        &root,
        "transport.json",
        r#"{
          "format": "mneme.fixture-file",
          "version": 2,
          "suite": "typed-records/transport",
          "cases": []
        }"#,
    );
    let required: mneme_eval::RequiredCapabilities = serde_json::from_str(
        &std::fs::read_to_string(root.join("required.json")).expect("required"),
    )
    .expect("required JSON");
    assert!(mneme_eval::run(&root, &required, None).is_err());
    let _ = std::fs::remove_dir_all(&root);
}
