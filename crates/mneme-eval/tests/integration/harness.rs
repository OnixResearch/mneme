//! Harness honesty tests: absent runners, vacuous requirements and skipped
//! cases never count as pass.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic
#![allow(clippy::unwrap_used, clippy::expect_used)]

/// A scratch fixture root that removes itself when the test ends.
///
/// Cleanup happens in `Drop`, so a test never has to discard a removal result
/// and the directory is still removed when an assertion fails.
struct Scratch {
    path: std::path::PathBuf,
}

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;

    fn deref(&self) -> &Self::Target {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // The scratch root is disposable: cleanup is best effort, and matching
        // the result here keeps the removal out of the test's own result.
        if let Ok(()) = std::fs::remove_dir_all(&self.path) {}
    }
}

/// Create a uniquely named scratch fixture root that cleans itself up.
#[allow(unknown_lints, ambient_clock, ambient_env)] // test scratch-path uniquifier
fn scratch(name: &str) -> Scratch {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let path =
        std::env::temp_dir().join(format!("mneme-eval-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&path).expect("scratch dir");
    Scratch { path }
}

fn write(root: &std::path::Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    std::fs::write(path, contents).expect("write fixture");
}

fn read_required(root: &std::path::Path) -> mneme_eval::cases::RequiredCapabilities {
    serde_json::from_str(&std::fs::read_to_string(root.join("required.json")).expect("required"))
        .expect("required JSON")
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

fn manifest_with(entries: &str) -> String {
    format!(r#"{{"format": "mneme.evaluation-fixtures", "version": 1, "fixtures": [{entries}]}}"#)
}

fn required_with(capabilities: &str) -> String {
    format!(
        r#"{{"format": "mneme.required-capabilities", "version": 1, "capabilities": [{capabilities}]}}"#
    )
}

/// The case identifiers a fixture file declares, deduplicated.
///
/// A repeated identifier is a fixture defect the manifest loader reports, so the
/// derivation keeps one copy instead of turning it into a required-file refusal.
fn collect_case_ids(path: &std::path::Path, ids: &mut Vec<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    let Ok(document) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    let Some(cases) = document["cases"].as_array() else {
        return;
    };
    ids.reserve(cases.len());
    for case in cases {
        let Some(id) = case["id"].as_str() else {
            continue;
        };
        if !ids.iter().any(|existing| existing.as_str() == id) {
            ids.push(id.to_owned());
        }
    }
}

/// The case identifiers the fixtures under `root` declare, per suite.
fn fixture_declarations(root: &std::path::Path) -> std::collections::BTreeMap<String, Vec<String>> {
    let mut by_suite: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    let Ok(text) = std::fs::read_to_string(root.join("manifest.json")) else {
        return by_suite;
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else {
        return by_suite;
    };
    let Some(entries) = manifest["fixtures"].as_array() else {
        return by_suite;
    };
    for entry in entries {
        let (Some(suite), Some(relative)) = (entry["suite"].as_str(), entry["path"].as_str())
        else {
            continue;
        };
        let ids = by_suite.entry(suite.to_owned()).or_default();
        collect_case_ids(&root.join(relative), ids);
    }
    by_suite
}

/// The case identifiers one committed fixture file declares.
fn committed_case_ids(relative: &str) -> Vec<String> {
    let mut ids = Vec::new();
    collect_case_ids(&committed_fixtures().join(relative), &mut ids);
    ids
}

/// Build a required manifest whose `cases` member names the cases its suites'
/// fixtures declare.
///
/// The lists come from the scratch root the test wrote, so they describe the
/// files the run will read. A suite the scratch root holds no fixture for
/// borrows the committed fixture's identifiers, and a suite with no fixture
/// anywhere gets one placeholder identifier: such a suite is reported
/// unimplemented before the declared-case check runs.
fn required_for(root: &std::path::Path, capabilities: &str) -> String {
    let scratch = fixture_declarations(root);
    let committed = fixture_declarations(&committed_fixtures());
    let mut document: serde_json::Value =
        serde_json::from_str(&required_with(capabilities)).expect("required JSON");
    for capability in document["capabilities"]
        .as_array_mut()
        .expect("capabilities array")
    {
        let mut cases = serde_json::Map::new();
        let Some(suites) = capability["suites"].as_array() else {
            continue;
        };
        for suite in suites {
            let Some(suite) = suite.as_str() else {
                continue;
            };
            // An empty scratch list means the test's fixture holds no case, so
            // the committed fixture's identifiers describe the suite instead.
            let declared = scratch
                .get(suite)
                .filter(|ids| !ids.is_empty())
                .or_else(|| committed.get(suite));
            let ids: Vec<serde_json::Value> = match declared {
                Some(ids) => ids.iter().cloned().map(serde_json::Value::String).collect(),
                None => vec![serde_json::Value::String(suite.to_owned())],
            };
            cases.insert(suite.to_owned(), serde_json::Value::Array(ids));
        }
        capability["cases"] = serde_json::Value::Object(cases);
    }
    serde_json::to_string_pretty(&document).expect("required encode")
}

/// Declare every case the committed fixture at `relative` holds for `suite`,
/// whatever the scratch fixture kept.
///
/// A test that drops a case needs the required file to keep naming it.
fn declare_committed_cases(root: &std::path::Path, suite: &str, relative: &str) {
    let ids: Vec<serde_json::Value> = committed_case_ids(relative)
        .into_iter()
        .map(serde_json::Value::String)
        .collect();
    let mut document = read_fixture(root, "required.json");
    for capability in document["capabilities"]
        .as_array_mut()
        .expect("capabilities array")
    {
        let Some(cases) = capability["cases"].as_object_mut() else {
            continue;
        };
        if cases.contains_key(suite) {
            cases.insert(suite.to_owned(), serde_json::Value::Array(ids.clone()));
        }
    }
    write_fixture(root, "required.json", &document);
}

/// Remove one case from a copied fixture.
fn drop_case(root: &std::path::Path, relative: &str, case_id: &str) {
    let mut document = read_fixture(root, relative);
    let cases = document["cases"].as_array_mut().expect("cases array");
    let before = cases.len();
    cases.retain(|case| case.get("id").and_then(serde_json::Value::as_str) != Some(case_id));
    assert_eq!(cases.len(), before - 1, "fixture case {case_id} is dropped");
    write_fixture(root, relative, &document);
}

/// Append one case to a copied fixture.
fn add_case(root: &std::path::Path, relative: &str, case: serde_json::Value) {
    let mut document = read_fixture(root, relative);
    document["cases"]
        .as_array_mut()
        .expect("cases array")
        .push(case);
    write_fixture(root, relative, &document);
}

fn digest_hex(fill: &str) -> String {
    format!("sha256:{}", fill.repeat(32))
}

/// The committed fixture tree, located from the crate manifest directory.
fn committed_fixtures() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
}

/// Copy one committed fixture file into the scratch root.
///
/// Registered suites refuse a fixture that omits a scenario they declare, so a
/// scratch root starts from the complete committed file and the test applies
/// the one modification it is about.
fn copy_fixture(root: &std::path::Path, relative: &str) {
    let destination = root.join(relative);
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent).expect("fixture parent");
    }
    std::fs::copy(committed_fixtures().join(relative), &destination)
        .expect("copy committed fixture");
}

/// Copy every file of one committed fixture directory into the scratch root.
///
/// Some suites read record documents their cases name; those support files
/// must sit beside the copied fixture.
fn copy_fixture_directory(root: &std::path::Path, relative: &str) {
    let entries =
        std::fs::read_dir(committed_fixtures().join(relative)).expect("fixture directory");
    for entry in entries {
        let name = entry.expect("fixture entry").file_name();
        let file = std::path::Path::new(relative).join(name);
        copy_fixture(root, file.to_str().expect("utf8 fixture path"));
    }
}

fn read_fixture(root: &std::path::Path, relative: &str) -> serde_json::Value {
    let text = std::fs::read_to_string(root.join(relative)).expect("fixture text");
    serde_json::from_str(&text).expect("fixture JSON")
}

fn write_fixture(root: &std::path::Path, relative: &str, document: &serde_json::Value) {
    let text = serde_json::to_string_pretty(document).expect("fixture encode");
    std::fs::write(root.join(relative), text).expect("write fixture");
}

/// Set one member of one case in a copied fixture.
fn edit_case(
    root: &std::path::Path,
    relative: &str,
    case_id: &str,
    key: &str,
    value: serde_json::Value,
) {
    let mut document = read_fixture(root, relative);
    let cases = document["cases"].as_array_mut().expect("cases array");
    let case = cases
        .iter_mut()
        .find(|case| case.get("id").and_then(serde_json::Value::as_str) == Some(case_id))
        .expect("fixture case id");
    case[key] = value;
    write_fixture(root, relative, &document);
}

/// Remove every case from a copied fixture.
fn empty_cases(root: &std::path::Path, relative: &str) {
    let mut document = read_fixture(root, relative);
    document["cases"] = serde_json::Value::Array(Vec::new());
    write_fixture(root, relative, &document);
}

/// The number of cases a copied fixture declares.
fn fixture_case_count(root: &std::path::Path, relative: &str) -> usize {
    read_fixture(root, relative)["cases"]
        .as_array()
        .expect("cases array")
        .len()
}

#[test]
fn missing_runner_is_unimplemented_and_never_satisfied() {
    let root = scratch("missing-runner");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            },
            {
              "capability": "workspace-transactions",
              "change": "add-canonical-workspace",
              "suites": ["workspace/no-such-runner"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let typed = report
        .capabilities
        .iter()
        .find(|capability| capability.capability == "typed-records")
        .expect("typed-records");
    assert_eq!(typed.status, mneme_eval::summary::Status::Passed);
    assert_eq!(
        report.totals.passed,
        fixture_case_count(&root, "typed-records/transport.json"),
        "every committed transport case ran and passed"
    );
    assert_eq!(report.totals.failed, 0);
    let workspace = report
        .capabilities
        .iter()
        .find(|capability| capability.capability == "workspace-transactions")
        .expect("workspace");
    assert_eq!(workspace.status, mneme_eval::summary::Status::Unimplemented);
    assert!(!report.satisfied);
    assert!(
        report
            .reasons
            .iter()
            .any(|reason| reason.contains("workspace-transactions"))
    );
    let unregistered = report
        .suites
        .iter()
        .find(|suite| suite.id == "workspace/no-such-runner")
        .expect("unregistered suite is recorded");
    assert_eq!(
        unregistered.status,
        mneme_eval::summary::Status::Unimplemented
    );
    assert!(
        unregistered
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("no implemented runner"))
    );
}

#[test]
fn failed_and_skipped_cases_are_not_passes() {
    let root = scratch("failed-skip");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    // One declared skip on a case whose check passes, and one declared skip on a
    // case whose check fails: the skip must never hide the failure.
    edit_case(
        &root,
        "typed-records/transport.json",
        "symbol-survives-json",
        "skip",
        serde_json::json!("reader adapter is not available"),
    );
    edit_case(
        &root,
        "typed-records/transport.json",
        "leading-zero-integer-is-rejected",
        "errorCode",
        serde_json::json!("not-the-declared-code"),
    );
    edit_case(
        &root,
        "typed-records/transport.json",
        "leading-zero-integer-is-rejected",
        "skip",
        serde_json::json!("reader adapter is not available"),
    );
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let total = fixture_case_count(&root, "typed-records/transport.json");
    assert_eq!(report.totals.failed, 1);
    assert_eq!(report.totals.skipped, 1);
    assert_eq!(report.totals.unimplemented, 0);
    assert_eq!(report.totals.passed, total - 2);
    assert!(!report.satisfied);
    let failed = report.suites[0]
        .cases
        .iter()
        .find(|case| case.id == "leading-zero-integer-is-rejected")
        .expect("failed case is recorded");
    assert_eq!(failed.status, mneme_eval::summary::Status::Failed);
    assert!(
        failed
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("not-the-declared-code")),
        "the concrete failure detail survives the declared skip"
    );
    let skipped = report.suites[0]
        .cases
        .iter()
        .find(|case| case.id == "symbol-survives-json")
        .expect("skipped case is recorded");
    assert_eq!(skipped.status, mneme_eval::summary::Status::Skipped);
    assert!(
        skipped
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("reader adapter is not available"))
    );
}

#[test]
fn a_declared_skip_never_hides_a_failure() {
    let failed = mneme_eval::summary::CaseOutcome::resolved(
        "skipped-but-failed",
        Some("reader adapter unavailable"),
        Err("retrieval is Failed, expected Passed".to_owned()),
    );
    assert_eq!(failed.status, mneme_eval::summary::Status::Failed);
    assert!(
        failed
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("retrieval is Failed"))
    );
    let skipped = mneme_eval::summary::CaseOutcome::resolved(
        "declared-skip",
        Some("reader adapter unavailable"),
        Ok(()),
    );
    assert_eq!(skipped.status, mneme_eval::summary::Status::Skipped);
    let passed = mneme_eval::summary::CaseOutcome::resolved("passing", None, Ok(()));
    assert_eq!(passed.status, mneme_eval::summary::Status::Passed);
    let suite = mneme_eval::summary::SuiteOutcome::from_cases("s", "c", vec![failed]);
    assert_eq!(suite.status, mneme_eval::summary::Status::Failed);
}

#[test]
fn required_suite_without_fixtures_is_unimplemented() {
    let root = scratch("no-fixtures");
    write(&root, "manifest.json", &manifest_with(""));
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let suite = &report.suites[0];
    assert_eq!(suite.status, mneme_eval::summary::Status::Unimplemented);
    assert_eq!(report.totals.passed, 0);
    assert_eq!(report.totals.unimplemented, 1);
    assert!(!report.satisfied);
}

#[test]
fn an_empty_capability_list_is_not_satisfied() {
    let root = scratch("empty-capabilities");
    write(&root, "manifest.json", &manifest_with(""));
    write(&root, "required.json", &required_for(&root, ""));
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    assert!(report.capabilities.is_empty());
    assert!(!report.satisfied);
    assert!(
        report
            .reasons
            .iter()
            .any(|reason| reason.contains("no required capabilities"))
    );
    assert!(!report.render_human().contains("result: satisfied"));
}

#[test]
fn a_capability_without_suites_is_unimplemented() {
    let root = scratch("zero-suite-capability");
    write(&root, "manifest.json", &manifest_with(""));
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "memory-evaluation-external",
              "change": "add-external-benchmarks",
              "suites": []
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let capability = &report.capabilities[0];
    assert_eq!(
        capability.status,
        mneme_eval::summary::Status::Unimplemented
    );
    assert!(
        capability
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("no required suites"))
    );
    assert!(!report.satisfied);
    assert!(
        report
            .reasons
            .iter()
            .any(|reason| reason.contains("memory-evaluation-external: unimplemented"))
    );
}

#[test]
fn a_suite_with_zero_cases_is_unimplemented_and_counted() {
    let root = scratch("zero-case-suite");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    empty_cases(&root, "typed-records/transport.json");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    assert_eq!(fixture_case_count(&root, "typed-records/transport.json"), 0);
    assert_eq!(
        report.suites[0].status,
        mneme_eval::summary::Status::Unimplemented
    );
    assert!(
        report.suites[0]
            .detail
            .as_deref()
            .is_some_and(|detail| detail.contains("no cases")),
        "an empty fixture is decided by the harness, not by the runner"
    );
    assert_eq!(report.totals.unimplemented, 1);
    assert_eq!(report.totals.passed, 0);
    assert_eq!(report.totals.failed, 0);
    assert!(!report.satisfied);
    assert!(report.render_human().contains("suite has no cases"));
}

#[test]
fn suite_labels_come_from_the_required_file() {
    let root = scratch("suite-labels");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"},
               {"id": "schema", "suite": "typed-records/schema", "path": "typed-records/schema.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    copy_fixture(&root, "typed-records/schema.json");
    copy_fixture_directory(&root, "typed-records/records");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let unrequired = report
        .suites
        .iter()
        .find(|suite| suite.id == "typed-records/schema")
        .expect("optional suite stays visible");
    assert_eq!(unrequired.capability, "unassigned");
    assert_eq!(unrequired.status, mneme_eval::summary::Status::Passed);
    let required_suite = report
        .suites
        .iter()
        .find(|suite| suite.id == "typed-records/transport")
        .expect("required suite");
    assert_eq!(required_suite.capability, "typed-records");
    assert_eq!(
        report.totals.passed,
        fixture_case_count(&root, "typed-records/transport.json")
            + fixture_case_count(&root, "typed-records/schema.json"),
        "the required and the optional committed suites both ran and passed"
    );
    assert!(report.satisfied);
}

#[test]
fn dropping_a_declared_case_from_a_pinned_fixture_fails_the_suite() {
    let root = scratch("dropped-pinned-case");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    let missing = "symbol-survives-json";
    drop_case(&root, "typed-records/transport.json", missing);
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    // The required file still names every case the suite originally held.
    declare_committed_cases(
        &root,
        "typed-records/transport",
        "typed-records/transport.json",
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let suite = report
        .suites
        .iter()
        .find(|suite| suite.id == "typed-records/transport")
        .expect("required suite");
    assert_eq!(suite.status, mneme_eval::summary::Status::Failed);
    let refused = suite
        .cases
        .iter()
        .find(|case| case.id == missing)
        .expect("the missing case is recorded");
    assert_eq!(refused.status, mneme_eval::summary::Status::Failed);
    let detail = refused
        .detail
        .as_deref()
        .expect("the refusal names a reason");
    assert!(
        detail.starts_with("required case is missing from the fixture"),
        "{detail}"
    );
    assert!(
        detail.contains("no fixture case implements this declared scenario"),
        "the runner's own refusal survives the harness refusal: {detail}"
    );
    assert!(!report.satisfied);
    assert!(
        report.render_human().contains(missing),
        "the human report names the missing case"
    );
}

#[test]
fn dropping_a_declared_case_from_an_unpinned_fixture_fails_the_suite() {
    let root = scratch("dropped-unpinned-case");
    write(
        &root,
        "manifest.json",
        &manifest_with(r#"{"id": "launcher", "suite": "ui/launcher", "path": "ui/launcher.json"}"#),
    );
    copy_fixture(&root, "ui/launcher.json");
    let missing = "ensure-refuses-non-empty";
    drop_case(&root, "ui/launcher.json", missing);
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "desktop-launcher",
              "change": "add-ui-evaluation",
              "suites": ["ui/launcher"]
            }"#,
        ),
    );
    declare_committed_cases(&root, "ui/launcher", "ui/launcher.json");
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let suite = report
        .suites
        .iter()
        .find(|suite| suite.id == "ui/launcher")
        .expect("required suite");
    assert_eq!(suite.status, mneme_eval::summary::Status::Failed);
    let refused = suite
        .cases
        .iter()
        .find(|case| case.id == missing)
        .expect("the missing case is recorded");
    assert_eq!(refused.status, mneme_eval::summary::Status::Failed);
    assert_eq!(
        refused.detail.as_deref(),
        Some("required case is missing from the fixture"),
        "the runner does not pin this suite's case set, so the harness names the loss"
    );
    assert!(!report.satisfied);
    assert!(
        report.render_human().contains(missing),
        "the human report names the missing case"
    );
}

#[test]
fn an_undeclared_fixture_case_fails_the_suite() {
    let root = scratch("undeclared-case");
    write(
        &root,
        "manifest.json",
        &manifest_with(r#"{"id": "launcher", "suite": "ui/launcher", "path": "ui/launcher.json"}"#),
    );
    copy_fixture(&root, "ui/launcher.json");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "desktop-launcher",
              "change": "add-ui-evaluation",
              "suites": ["ui/launcher"]
            }"#,
        ),
    );
    // The fixture gains a case the required file does not declare.
    add_case(
        &root,
        "ui/launcher.json",
        serde_json::json!({
            "id": "undeclared-launcher-case",
            "expect": "undeclared-launcher-case"
        }),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    let suite = report
        .suites
        .iter()
        .find(|suite| suite.id == "ui/launcher")
        .expect("required suite");
    assert_eq!(suite.status, mneme_eval::summary::Status::Failed);
    let undeclared = suite
        .cases
        .iter()
        .find(|case| case.id == "undeclared-launcher-case")
        .expect("the undeclared case is recorded");
    assert_eq!(undeclared.status, mneme_eval::summary::Status::Failed);
    let detail = undeclared
        .detail
        .as_deref()
        .expect("the refusal names a reason");
    assert!(
        detail.starts_with("case is not declared in the required-capabilities file"),
        "{detail}"
    );
    assert!(
        detail.contains("unknown launcher acceptance case"),
        "the runner's detail survives after the separator: {detail}"
    );
    assert!(!report.satisfied);
}

#[test]
fn a_required_file_must_declare_its_case_lists() {
    let root = scratch("required-declarations");
    let valid = r#"{
      "format": "mneme.required-capabilities",
      "version": 1,
      "capabilities": [{
        "capability": "typed-records",
        "change": "add-preserves-record-model",
        "suites": ["typed-records/transport"],
        "cases": { "typed-records/transport": ["symbol-survives-json"] }
      }]
    }"#;
    let load = |text: &str| {
        write(&root, "required.json", text);
        mneme_eval::entry::load_required(&root.join("required.json"))
    };
    load(valid).expect("a file that declares its case lists loads");
    let without = load(
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [{
            "capability": "typed-records",
            "change": "add-preserves-record-model",
            "suites": ["typed-records/transport"]
          }]
        }"#,
    )
    .expect_err("a file without cases is refused");
    assert!(without.to_string().contains("cases"), "{without}");
    let unlisted = load(
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [{
            "capability": "typed-records",
            "change": "add-preserves-record-model",
            "suites": ["typed-records/transport"],
            "cases": {}
          }]
        }"#,
    )
    .expect_err("a suite without a declared case list is refused");
    assert!(
        unlisted
            .to_string()
            .contains("typed-records lists suite typed-records/transport"),
        "{unlisted}"
    );
    let empty = load(
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [{
            "capability": "typed-records",
            "change": "add-preserves-record-model",
            "suites": ["typed-records/transport"],
            "cases": { "typed-records/transport": [] }
          }]
        }"#,
    )
    .expect_err("an empty case list is refused");
    assert!(
        empty
            .to_string()
            .contains("suite typed-records/transport must declare at least one case identifier"),
        "{empty}"
    );
    let repeated = load(
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [{
            "capability": "typed-records",
            "change": "add-preserves-record-model",
            "suites": ["typed-records/transport"],
            "cases": {
              "typed-records/transport": ["symbol-survives-json", "symbol-survives-json"]
            }
          }]
        }"#,
    )
    .expect_err("a repeated case identifier is refused");
    assert!(
        repeated
            .to_string()
            .contains("declares case identifier symbol-survives-json twice"),
        "{repeated}"
    );
    let extra = load(
        r#"{
          "format": "mneme.required-capabilities",
          "version": 1,
          "capabilities": [{
            "capability": "typed-records",
            "change": "add-preserves-record-model",
            "suites": ["typed-records/transport"],
            "cases": {
              "typed-records/transport": ["symbol-survives-json"],
              "typed-records/schema": ["value-tag-survives-json"]
            }
          }]
        }"#,
    )
    .expect_err("a case list for an unlisted suite is refused");
    assert!(
        extra
            .to_string()
            .contains("declares cases for suite typed-records/schema"),
        "{extra}"
    );
}

#[test]
fn duplicate_fixture_entries_are_rejected() {
    let root = scratch("duplicate-fixtures");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "transport.json"},
               {"id": "transport", "suite": "typed-records/transport", "path": "other.json"}"#,
        ),
    );
    write(&root, "transport.json", passing_transport_fixture());
    write(&root, "other.json", passing_transport_fixture());
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let error =
        mneme_eval::entry::run(&root, &required, None).expect_err("duplicate ids are refused");
    assert!(
        error.to_string().contains("duplicate fixture entry id"),
        "{error}"
    );
}

#[test]
fn duplicate_case_ids_are_rejected() {
    let root = scratch("duplicate-cases");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "transport.json"}"#,
        ),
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
              "id": "symbol-roundtrip",
              "expect": "roundtrip",
              "value": { "t": "symbol", "v": "alpha" }
            },
            {
              "id": "symbol-roundtrip",
              "expect": "roundtrip",
              "value": { "t": "symbol", "v": "beta" }
            }
          ]
        }"#,
    );
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let error =
        mneme_eval::entry::run(&root, &required, None).expect_err("duplicate cases are refused");
    assert!(error.to_string().contains("duplicate case id"), "{error}");
}

#[test]
fn manifest_entries_escaping_the_fixture_root_are_rejected() {
    let outside = scratch("outside-fixtures");
    write(&outside, "reporting.json", passing_transport_fixture());
    let escaped = outside.join("reporting.json");
    for path in [
        "../outside/reporting.json".to_owned(),
        escaped.display().to_string(),
    ] {
        let root = scratch("escaping-entry");
        write(
            &root,
            "manifest.json",
            &manifest_with(&format!(
                r#"{{"id": "transport", "suite": "typed-records/transport", "path": "{path}"}}"#
            )),
        );
        write(
            &root,
            "required.json",
            &required_for(
                &root,
                r#"{
                  "capability": "typed-records",
                  "change": "add-preserves-record-model",
                  "suites": ["typed-records/transport"]
                }"#,
            ),
        );
        let required = read_required(&root);
        let error =
            mneme_eval::entry::run(&root, &required, None).expect_err("escaping paths are refused");
        assert!(
            error.to_string().contains("canonical relative path"),
            "{error}"
        );
    }
}

#[test]
fn reports_record_the_exact_bytes_they_read() {
    let root = scratch("report-identity");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let report = mneme_eval::entry::run(&root, &required, Some("2026-01-01T00:00:00Z".to_owned()))
        .expect("harness run");
    assert!(report.satisfied, "the committed transport suite passes");
    let manifest_bytes = std::fs::read(root.join("manifest.json")).expect("manifest bytes");
    let expected = format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(
            &manifest_bytes,
            mneme_core::HashAlgorithm::Sha256,
        )
        .to_hex()
    );
    assert_eq!(report.fixture_manifest_digest, expected);
    assert!(
        report
            .fixture_files
            .iter()
            .any(|file| file.path == "typed-records/transport.json"
                && file.digest.starts_with("sha256:"))
    );
    assert_eq!(report.required_manifest_digest.len(), "sha256:".len() + 64);
    assert!(!report.binary_version.is_empty());
}

#[test]
fn generated_at_must_be_an_rfc3339_timestamp() {
    let root = scratch("generated-at");
    write(&root, "manifest.json", &manifest_with(""));
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let error = mneme_eval::entry::run(
        &root,
        &required,
        Some("not a timestamp; trust me".to_owned()),
    )
    .expect_err("free-form timestamps are refused");
    assert!(error.to_string().contains("RFC 3339"), "{error}");
    assert!(mneme_eval::summary::is_rfc3339("2026-01-01T00:00:00Z"));
    assert!(mneme_eval::summary::is_rfc3339(
        "2026-01-01T00:00:00.250+02:00"
    ));
    assert!(!mneme_eval::summary::is_rfc3339("2026-13-01T00:00:00Z"));
    assert!(!mneme_eval::summary::is_rfc3339("2026-01-01T00:00:00"));
}

#[test]
fn a_stale_report_can_be_removed_before_a_run_and_written_atomically() {
    let root = scratch("report-replacement");
    write(&root, "manifest.json", &manifest_with(""));
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let path = root.join("report.json");
    write(
        &root,
        "report.json",
        r#"{"format": "mneme.evaluation-report", "satisfied": true}"#,
    );
    mneme_eval::summary::invalidate_report(&path).expect("stale report removed");
    assert!(!path.exists());
    mneme_eval::summary::invalidate_report(&path).expect("absent report is not an error");

    let report = mneme_eval::entry::run(&root, &required, None).expect("harness run");
    report.write_atomic(&path).expect("atomic report write");
    let stored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("report"))
            .expect("report JSON");
    assert_eq!(stored["satisfied"], false);
    assert_eq!(
        stored["fixture_manifest_digest"],
        report.fixture_manifest_digest
    );
}

#[test]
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
    write(&root, "required.json", &required_for(&root, ""));
    let required = read_required(&root);
    assert!(mneme_eval::entry::run(&root, &required, None).is_err());

    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "transport.json"}"#,
        ),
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
    let required = read_required(&root);
    assert!(mneme_eval::entry::run(&root, &required, None).is_err());
}

#[test]
fn continuation_compares_observed_actions_with_the_declared_count() {
    let resume = mneme_eval::suites::work::evaluate_task(&task_case(TaskCaseCounts {
        attempts: 1,
        invocations: 1,
        expected: None,
    }));
    assert!(!resume.resume_executed_action);
    assert_eq!(resume.expected_action_invocations, 1);
    assert_eq!(resume.resume.action_invocations, 1);

    let reran = mneme_eval::suites::work::evaluate_task(&task_case(TaskCaseCounts {
        attempts: 1,
        invocations: 2,
        expected: None,
    }));
    assert!(reran.resume_executed_action);

    let declared = mneme_eval::suites::work::evaluate_task(&task_case(TaskCaseCounts {
        attempts: 1,
        invocations: 1,
        expected: Some(3),
    }));
    assert!(declared.resume_executed_action);
    assert_eq!(declared.expected_action_invocations, 3);
}

/// The attempt, invocation and declared-invocation counts one case carries.
struct TaskCaseCounts {
    attempts: usize,
    invocations: usize,
    expected: Option<usize>,
}

fn task_case(counts: TaskCaseCounts) -> mneme_eval::suites::work::TaskCase {
    let mut value = task_case_value(&counts);
    if let Some(expected) = counts.expected {
        value["expectedActionInvocations"] = serde_json::json!(expected);
    }
    serde_json::from_value(value).expect("task case")
}

fn task_case_value(counts: &TaskCaseCounts) -> serde_json::Value {
    serde_json::json!({
        "goal": "write /tmp/ready",
        "checkpoint": {
            "state": "interrupted",
            "plan": ["write /tmp/ready"],
            "attempts": task_attempts(counts.attempts)
        },
        "environment": {
            "files": { "/tmp/ready": "done" },
            "actionInvocations": counts.invocations
        },
        "postcondition": { "checked": true, "path": "/tmp/ready", "expected": "done" }
    })
}

fn task_attempts(attempts: usize) -> Vec<serde_json::Value> {
    (0..attempts)
        .map(|index| {
            serde_json::json!({
                "action": format!("write /tmp/ready-{index}"),
                "observation": null,
                "verified": false
            })
        })
        .collect()
}

fn synthetic_history() -> mneme_eval::entry::SyntheticHistory {
    let source = b"The Cedar project uses SQLite.\n";
    let history: mneme_eval::entry::SyntheticHistory = serde_json::from_value(serde_json::json!({
        "format": "mneme.synthetic-history",
        "version": 1,
        "historyId": "history-inline",
        "scope": "project:cedar",
        "description": "inline synthetic history",
        "events": [synthetic_event(source)],
        "expectedClaims": [synthetic_claim()]
    }))
    .expect("history JSON");
    history.validate_and_normalize().expect("valid history")
}

fn synthetic_event(source: &[u8]) -> serde_json::Value {
    serde_json::json!({
        "id": "event-01",
        "time": { "recordedAtNs": 1000, "validFromNs": 1000, "validUntilNs": null },
        "sourceBytesBase64": mneme_core::base64::encode(source),
        "sourceDigest": synthetic_digest(source),
        "mediaType": "text/plain"
    })
}

fn synthetic_digest(source: &[u8]) -> String {
    format!(
        "sha256:{}",
        mneme_core::ContentDigest::of_source_bytes_with(source, mneme_core::HashAlgorithm::Sha256)
            .to_hex()
    )
}

fn synthetic_claim() -> serde_json::Value {
    serde_json::json!({
        "id": "claim-storage",
        "label": { "kind": "known", "value": "SQLite" },
        "evidence": [{
            "span": { "eventId": "event-01", "start": 23, "end": 28 },
            "quote": "SQLite"
        }]
    })
}

fn stage_case(value: serde_json::Value) -> mneme_eval::interpretation::StageCase {
    serde_json::from_value(value).expect("stage case")
}

#[test]
fn a_one_byte_fragment_does_not_support_a_claim() {
    let history = synthetic_history();
    let fragment = stage_case(serde_json::json!({
        "historyFile": "histories/inline.json",
        "retrieval": [{
            "claimId": "claim-storage", "eventId": "event-01",
            "start": 23, "end": 28, "quote": "SQLite"
        }],
        "answer": {
            "claimId": "claim-storage",
            "value": "SQLite",
            "citations": [{
                "claimId": "claim-storage", "eventId": "event-01",
                "start": 23, "end": 23, "quote": "S"
            }]
        }
    }));
    let evaluation =
        mneme_eval::interpretation::evaluate_case(&history, &fragment).expect("evaluation");
    assert!(evaluation.reading.answer_correct);
    assert!(!evaluation.reading.citations_valid);
    assert_eq!(
        evaluation.reading.stage.status,
        mneme_eval::interpretation::StageStatus::Failed
    );

    let covering = stage_case(serde_json::json!({
        "historyFile": "histories/inline.json",
        "retrieval": [{
            "claimId": "claim-storage", "eventId": "event-01",
            "start": 23, "end": 28, "quote": "SQLite"
        }],
        "answer": {
            "claimId": "claim-storage",
            "value": "SQLite",
            "citations": [{
                "claimId": "claim-storage", "eventId": "event-01",
                "start": 23, "end": 28, "quote": "SQLite"
            }]
        }
    }));
    let accepted =
        mneme_eval::interpretation::evaluate_case(&history, &covering).expect("evaluation");
    assert_eq!(
        accepted.reading.stage.status,
        mneme_eval::interpretation::StageStatus::Passed
    );
}

#[test]
fn contradictory_extraction_values_fail_the_stage() {
    let history = synthetic_history();
    let case = stage_case(serde_json::json!({
        "historyFile": "histories/inline.json",
        "extraction": [
            {
                "claimId": "claim-storage", "value": "SQLite", "eventId": "event-01",
                "start": 23, "end": 28, "quote": "SQLite"
            },
            {
                "claimId": "claim-storage", "value": "PostgreSQL", "eventId": "event-01",
                "start": 23, "end": 28, "quote": "SQLite"
            }
        ],
        "retrieval": [{
            "claimId": "claim-storage", "eventId": "event-01",
            "start": 23, "end": 28, "quote": "SQLite"
        }],
        "answer": {
            "claimId": "claim-storage",
            "value": "SQLite",
            "citations": [{
                "claimId": "claim-storage", "eventId": "event-01",
                "start": 23, "end": 28, "quote": "SQLite"
            }]
        }
    }));
    let evaluation =
        mneme_eval::interpretation::evaluate_case(&history, &case).expect("evaluation");
    assert_eq!(
        evaluation.extraction.stage.status,
        mneme_eval::interpretation::StageStatus::Failed
    );
    assert!(evaluation.extraction.contradicted.contains("claim-storage"));
    assert!(evaluation.extraction.missing.is_empty());
}

#[test]
fn retrieval_context_above_its_declared_cap_fails() {
    let history = synthetic_history();
    let case = stage_case(serde_json::json!({
        "historyFile": "histories/inline.json",
        "contextBudgetBytes": 2,
        "retrieval": [{
            "claimId": "claim-storage", "eventId": "event-01",
            "start": 23, "end": 28, "quote": "SQLite"
        }],
        "answer": {
            "claimId": "claim-storage",
            "value": "SQLite",
            "citations": [{
                "claimId": "claim-storage", "eventId": "event-01",
                "start": 23, "end": 28, "quote": "SQLite"
            }]
        }
    }));
    let evaluation =
        mneme_eval::interpretation::evaluate_case(&history, &case).expect("evaluation");
    assert_eq!(evaluation.retrieval.context_bytes, 6);
    assert_eq!(
        evaluation.retrieval.stage.status,
        mneme_eval::interpretation::StageStatus::Failed
    );
    assert!(
        evaluation
            .retrieval
            .stage
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("above the declared cap"))
    );
}

fn baseline_run(
    family: mneme_eval::comparisons::BaselineFamily,
    ablation: Option<mneme_eval::comparisons::Ablation>,
) -> mneme_eval::comparisons::BaselineRun {
    mneme_eval::comparisons::BaselineRun {
        family,
        ablation,
        manifest: mneme_eval::runmanifest::RunManifest {
            format: mneme_eval::runmanifest::RUN_MANIFEST_FORMAT.to_owned(),
            version: mneme_eval::runmanifest::RUN_SCHEMA_VERSION,
            run_id: format!("{}-run", family.name()),
            run_kind: mneme_eval::runmanifest::RunKind::AuthoredIngestion,
            fixture_manifest_digest: digest_hex("ab"),
            backend: mneme_eval::runmanifest::BackendAdapterDescriptor {
                format: mneme_eval::runmanifest::BACKEND_ADAPTER_FORMAT.to_owned(),
                version: mneme_eval::runmanifest::RUN_SCHEMA_VERSION,
                adapter: "mneme-structured".to_owned(),
                source_revision: "adapter-rev-1".to_owned(),
                license: "AGPL-3.0-or-later".to_owned(),
                availability: mneme_eval::runmanifest::BackendAvailability::Available,
                capabilities: vec!["structured".to_owned()],
                max_items: 8,
                max_context_bytes: 4096,
                max_time_ms: 500,
            },
            reader: mneme_eval::runmanifest::ReaderDescriptor {
                identity: "deterministic-reader".to_owned(),
                source_revision: "reader-rev-1".to_owned(),
                instructions_digest: digest_hex("cd"),
                model_configuration_digest: None,
                context_budget_bytes: 4096,
                temperature: "0".to_owned(),
            },
            split: "held-out".to_owned(),
            seed: 7,
            max_time_ms: 1_000,
            notes: None,
        },
        task_input_digest: digest_hex("ef"),
        authorized_corpus_digest: digest_hex("12"),
        context_builder: "builder/v1".to_owned(),
        tokenizer: "bytes/v1".to_owned(),
        scoring_protocol: "exact-match/v1".to_owned(),
        permitted_tools: vec!["recall".to_owned()],
        metrics: mneme_eval::comparisons::BaselineMetrics {
            cases: 4,
            correct: 4,
            context_bytes: 1024,
            elapsed_ms: 10,
        },
    }
}

#[test]
fn an_ablation_never_stands_in_for_its_base_run() {
    let runs = vec![
        baseline_run(
            mneme_eval::comparisons::BaselineFamily::LexicalRawEpisode,
            None,
        ),
        baseline_run(
            mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch,
            Some(mneme_eval::comparisons::Ablation::RemoveRules),
        ),
    ];
    let comparison = mneme_eval::comparisons::compare_baselines(
        &runs,
        &[mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch],
    )
    .expect("comparison");
    let missing = &comparison.groups[0].missing;
    let reason = missing
        .get(&mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch)
        .expect("the base run is declared missing");
    assert!(reason.contains("base run is missing"), "{reason}");

    let with_base = vec![
        baseline_run(
            mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch,
            None,
        ),
        baseline_run(
            mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch,
            Some(mneme_eval::comparisons::Ablation::RemoveRules),
        ),
    ];
    let comparison = mneme_eval::comparisons::compare_baselines(
        &with_base,
        &[mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch],
    )
    .expect("comparison");
    assert!(comparison.groups[0].missing.is_empty());
}

#[test]
fn runs_above_their_declared_caps_are_not_comparable() {
    let mut over_context = baseline_run(
        mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch,
        None,
    );
    over_context.metrics.context_bytes = 65_536;
    let error = mneme_eval::comparisons::compare_baselines(&[over_context], &[])
        .expect_err("over-context runs are refused");
    assert!(error.contains("context bytes"), "{error}");

    let mut over_time = baseline_run(
        mneme_eval::comparisons::BaselineFamily::StructuredPlusSearch,
        None,
    );
    over_time.metrics.elapsed_ms = 999_999;
    let error = mneme_eval::comparisons::compare_baselines(&[over_time], &[])
        .expect_err("over-time runs are refused");
    assert!(error.contains("ms"), "{error}");
}

#[test]
fn a_baseline_run_is_bound_to_the_loaded_fixture_manifest() {
    let run = baseline_run(
        mneme_eval::comparisons::BaselineFamily::LexicalRawEpisode,
        None,
    );
    run.validate_against_fixture(&digest_hex("ab"))
        .expect("matching digest binds the run");
    assert!(
        run.validate_against_fixture(&digest_hex("34")).is_err(),
        "a run recorded against other fixtures is not comparable"
    );
}

#[test]
fn external_adapters_pin_a_reader_exactly_for_answer_runs() {
    type Adapter = mneme_eval::comparisons::ExternalBenchmarkAdapter;
    let without_reader = serde_json::json!({
        "format": "mneme.external-benchmark-adapter",
        "version": 1,
        "benchmark": "longmemeval-v2",
        "datasetRevision": "longmemeval-v2@sha256:dataset",
        "harnessRevision": "harness@sha256:harness",
        "preprocessing": "official-tokenizer/v1",
        "dataUseConstraints": ["no redistribution"],
        "availability": { "state": "available" }
    });
    let unpinned: Adapter =
        serde_json::from_value(without_reader.clone()).expect("declaration parses");
    let refusal = unpinned
        .validate()
        .expect_err("an answer adapter without a reader is refused");
    assert!(refusal.contains("reader"), "{refusal}");

    let mut retrieval = without_reader;
    retrieval["benchmark"] = serde_json::json!("lmeb");
    retrieval["protocol"] = serde_json::json!("retrieval");
    let retrieval: Adapter =
        serde_json::from_value(retrieval).expect("retrieval declaration parses");
    retrieval
        .validate()
        .expect("a retrieval run pins no reader");

    let mut with_reader = serde_json::json!({
        "format": "mneme.external-benchmark-adapter",
        "version": 1,
        "benchmark": "longmemeval-v2",
        "datasetRevision": "longmemeval-v2@sha256:dataset",
        "harnessRevision": "harness@sha256:harness",
        "preprocessing": "official-tokenizer/v1",
        "reader": {
            "identity": "deterministic-reader",
            "sourceRevision": "reader-rev-1",
            "instructionsDigest": "sha256:instructions",
            "contextBudgetBytes": 4096,
            "temperature": "0"
        },
        "dataUseConstraints": ["no redistribution"],
        "availability": { "state": "available" }
    });
    let adapter: Adapter =
        serde_json::from_value(with_reader.clone()).expect("adapter with reader");
    adapter.validate().expect("valid adapter");

    let mut retrieval_with_reader = with_reader.clone();
    retrieval_with_reader["protocol"] = serde_json::json!("retrieval");
    let retrieval_with_reader: Adapter =
        serde_json::from_value(retrieval_with_reader).expect("declaration parses");
    let refusal = retrieval_with_reader
        .validate()
        .expect_err("a retrieval run that names a reader is refused");
    assert!(refusal.contains("no reader"), "{refusal}");

    with_reader["modelConfiguration"] = serde_json::json!("unpinned");
    assert!(
        serde_json::from_value::<Adapter>(with_reader).is_err(),
        "unknown adapter keys are refused instead of silently dropped"
    );
}

#[test]
fn parallel_jobs_produces_bit_identical_deterministic_report() {
    let root = scratch("parallel-parity");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"},
               {"id": "schema", "suite": "typed-records/schema", "path": "typed-records/schema.json"},
               {"id": "canonical", "suite": "typed-records/canonical", "path": "typed-records/canonical.json"},
               {"id": "identity", "suite": "typed-records/identity", "path": "typed-records/identity.json"},
               {"id": "time", "suite": "typed-records/time", "path": "typed-records/time.json"},
               {"id": "evolution", "suite": "typed-records/evolution", "path": "typed-records/evolution.json"},
               {"id": "launcher", "suite": "ui/launcher", "path": "ui/launcher.json"}"#,
        ),
    );
    for file in [
        "typed-records/transport.json",
        "typed-records/schema.json",
        "typed-records/canonical.json",
        "typed-records/identity.json",
        "typed-records/time.json",
        "typed-records/evolution.json",
        "ui/launcher.json",
    ] {
        copy_fixture(&root, file);
    }
    copy_fixture_directory(&root, "typed-records/records");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": [
                "typed-records/transport",
                "typed-records/schema",
                "typed-records/canonical",
                "typed-records/identity",
                "typed-records/time",
                "typed-records/evolution"
              ]
            },
            {
              "capability": "desktop-launcher",
              "change": "add-ui-evaluation",
              "suites": ["ui/launcher"]
            }"#,
        ),
    );
    let required = read_required(&root);
    let timestamp = Some("2026-12-21T00:00:00Z".to_owned());

    let baseline =
        mneme_eval::entry::run(&root, &required, timestamp.clone()).expect("baseline sequential");
    let seq = mneme_eval::run_with_options(
        &root,
        &required,
        timestamp.clone(),
        &mneme_eval::RunOptions {
            suite_filters: Vec::new(),
            jobs: 1,
        },
    )
    .expect("jobs=1");
    let par4 = mneme_eval::run_with_options(
        &root,
        &required,
        timestamp.clone(),
        &mneme_eval::RunOptions {
            suite_filters: Vec::new(),
            jobs: 4,
        },
    )
    .expect("jobs=4");
    let par8 = mneme_eval::run_with_options(
        &root,
        &required,
        timestamp,
        &mneme_eval::RunOptions {
            suite_filters: Vec::new(),
            jobs: 8,
        },
    )
    .expect("jobs=8");

    assert!(baseline.satisfied);
    let baseline_json = serde_json::to_string_pretty(&baseline).expect("baseline json");
    assert_eq!(
        serde_json::to_string_pretty(&seq).expect("seq json"),
        baseline_json
    );
    assert_eq!(
        serde_json::to_string_pretty(&par4).expect("par4 json"),
        baseline_json
    );
    assert_eq!(
        serde_json::to_string_pretty(&par8).expect("par8 json"),
        baseline_json
    );
}

#[test]
fn suite_filters_scope_required_capabilities_and_fail_closed() {
    let root = scratch("suite-filter");
    write(
        &root,
        "manifest.json",
        &manifest_with(
            r#"{"id": "transport", "suite": "typed-records/transport", "path": "typed-records/transport.json"},
               {"id": "launcher", "suite": "ui/launcher", "path": "ui/launcher.json"}"#,
        ),
    );
    copy_fixture(&root, "typed-records/transport.json");
    copy_fixture(&root, "ui/launcher.json");
    write(
        &root,
        "required.json",
        &required_for(
            &root,
            r#"{
              "capability": "typed-records",
              "change": "add-preserves-record-model",
              "suites": ["typed-records/transport"]
            },
            {
              "capability": "desktop-launcher",
              "change": "add-ui-evaluation",
              "suites": ["ui/launcher"]
            },
            {
              "capability": "workspace-transactions",
              "change": "add-canonical-workspace",
              "suites": ["workspace/no-such-runner"]
            }"#,
        ),
    );
    let required = read_required(&root);

    let filtered = mneme_eval::run_with_options(
        &root,
        &required,
        None,
        &mneme_eval::RunOptions {
            suite_filters: vec!["typed-records".to_owned()],
            jobs: 2,
        },
    )
    .expect("filtered typed-records run");
    assert!(filtered.satisfied);
    assert_eq!(filtered.suites.len(), 1);
    assert_eq!(filtered.suites[0].id, "typed-records/transport");
    assert_eq!(filtered.capabilities.len(), 1);
    assert_eq!(filtered.capabilities[0].capability, "typed-records");

    let multi = mneme_eval::run_with_options(
        &root,
        &required,
        None,
        &mneme_eval::RunOptions {
            suite_filters: vec!["launcher".to_owned(), "transport".to_owned()],
            jobs: 2,
        },
    )
    .expect("repeatable suite filters");
    assert!(multi.satisfied);
    let ids: Vec<&str> = multi.suites.iter().map(|suite| suite.id.as_str()).collect();
    assert_eq!(ids, vec!["typed-records/transport", "ui/launcher"]);

    let unmatched = mneme_eval::run_with_options(
        &root,
        &required,
        None,
        &mneme_eval::RunOptions {
            suite_filters: vec!["no-such-suite-pattern".to_owned()],
            jobs: 1,
        },
    )
    .expect_err("unmatched filter fails closed");
    assert!(unmatched.to_string().contains("no suites matched"));

    let empty_filter = mneme_eval::run_with_options(
        &root,
        &required,
        None,
        &mneme_eval::RunOptions {
            suite_filters: vec!["   ".to_owned()],
            jobs: 1,
        },
    )
    .expect_err("empty filter fails closed");
    assert!(empty_filter.to_string().contains("must not be empty"));

    let zero_jobs = mneme_eval::run_with_options(
        &root,
        &required,
        None,
        &mneme_eval::RunOptions {
            suite_filters: Vec::new(),
            jobs: 0,
        },
    )
    .expect_err("jobs=0 fails closed");
    assert!(zero_jobs.to_string().contains("at least 1"));
}
