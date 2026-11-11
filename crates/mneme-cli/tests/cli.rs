//! Subprocess tests for the installed `mneme` binary.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::unwrap_used, clippy::expect_used)]

fn repository() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(relative: &str) -> std::path::PathBuf {
    repository().join("fixtures/evaluation").join(relative)
}

fn run(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .current_dir(repository())
        .output()
        .expect("command runs")
}

fn stdout(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &std::process::Output) -> String {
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

    let invalid = fixture("typed-records/records/entity-schema-version-99.json");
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
fn eval_reports_typed_records_and_complete_plan() {
    let report = std::env::temp_dir().join("mneme-cli-test-report.json");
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
    assert!(rendered.contains("result: satisfied"));
    let report_json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report).expect("machine report"))
            .expect("report JSON");
    assert_eq!(report_json["format"], "mneme.evaluation-report");
    assert_eq!(report_json["satisfied"], true);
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

    // Strict mode accepts the completed plan without the development override.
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
    assert!(strict.status.success(), "{}", stderr(&strict));
    assert!(stdout(&strict).contains("result: satisfied"));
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

fn workspace_command(base: &str, key: &str) -> serde_json::Value {
    let records: Vec<serde_json::Value> = mneme_core::fixtures::fixture_batch()
        .iter()
        .map(|record| mneme_core::encode_value(&record.to_value()))
        .collect();
    let source = mneme_core::base64::encode(mneme_core::fixtures::SOURCE_TEXT.as_bytes());
    serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base,
        "actor": "cli-author",
        "scope": { "class": "project", "local": "cedar" },
        "idempotencyKey": key,
        "records": records,
        "sourceBlobs": [
            { "bytes": source, "mediaType": "text/asciidoc" }
        ],
        "publications": [
            {
                "path": "project.adoc",
                "expectedPrevious": null,
                "bytes": source
            }
        ],
        "importCandidates": []
    })
}

#[test]
fn workspace_cli_commits_reads_and_retries_idempotently() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().join("workspace");
    let root_text = root.to_str().expect("utf8");
    let init = run(&["workspace", "init", root_text]);
    assert!(init.status.success(), "{}", stderr(&init));
    let initialized: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init JSON");
    let genesis = initialized["revision"]
        .as_str()
        .expect("revision")
        .to_owned();
    assert_eq!(initialized["sequence"], 0);
    assert_eq!(initialized["recordCount"], 0);

    let command_path = temp.path().join("command.json");
    let command = workspace_command(&genesis, "cli-commit");
    std::fs::write(
        &command_path,
        serde_json::to_string_pretty(&command).expect("command JSON"),
    )
    .expect("write command");
    let committed = run(&[
        "workspace",
        "commit",
        root_text,
        command_path.to_str().expect("utf8"),
    ]);
    assert!(committed.status.success(), "{}", stderr(&committed));
    let outcome: serde_json::Value =
        serde_json::from_str(&stdout(&committed)).expect("commit JSON");
    assert_eq!(outcome["sequence"], 1);
    assert_eq!(outcome["publications"][0]["state"], "published");
    assert_eq!(
        std::fs::read(root.join("working/project.adoc")).expect("published file"),
        mneme_core::fixtures::SOURCE_TEXT.as_bytes()
    );

    let snapshot = run(&["workspace", "snapshot", root_text]);
    assert!(snapshot.status.success(), "{}", stderr(&snapshot));
    let snapshot: serde_json::Value =
        serde_json::from_str(&stdout(&snapshot)).expect("snapshot JSON");
    assert_eq!(snapshot["sequence"], 1);
    let records = snapshot["records"].as_array().expect("records");
    assert_eq!(records.len(), 5);
    let assertion = records
        .iter()
        .find(|record| record["kind"] == "assertion")
        .expect("assertion");
    assert_eq!(assertion["lifecycle"], "proposed");

    // Repeating the identical command returns the original revision.
    let retried = run(&[
        "workspace",
        "commit",
        root_text,
        command_path.to_str().expect("utf8"),
    ]);
    assert!(retried.status.success(), "{}", stderr(&retried));
    let retried: serde_json::Value = serde_json::from_str(&stdout(&retried)).expect("retry JSON");
    assert_eq!(retried["revision"], outcome["revision"]);
    assert_eq!(retried["sequence"], 1);

    let status = run(&["workspace", "status", root_text]);
    assert!(status.status.success());
    let status: serde_json::Value = serde_json::from_str(&stdout(&status)).expect("status JSON");
    assert_eq!(status["sequence"], 1);
    assert_eq!(status["recordCount"], 5);

    let source = format!(
        "= CLI Document\n:entity-id: {}\n\n[[cli-anchor]]\nImported by the subprocess CLI.\n",
        mneme_core::fixtures::entity_id().to_hex()
    );
    std::fs::create_dir_all(root.join("working/docs")).expect("working docs");
    std::fs::write(root.join("working/docs/cli.adoc"), &source).expect("working source");
    let imported = run(&[
        "document",
        "import",
        root_text,
        "docs/cli.adoc",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-doc-author",
        "--idempotency-key",
        "cli-document",
    ]);
    assert!(imported.status.success(), "{}", stderr(&imported));
    let imported: serde_json::Value =
        serde_json::from_str(&stdout(&imported)).expect("document import JSON");
    let imported_id = imported["documentId"]
        .as_str()
        .expect("imported document id")
        .to_owned();
    assert_eq!(imported["path"], "docs/cli.adoc");
    assert!(
        imported["anchors"]
            .as_array()
            .is_some_and(|anchors| anchors.len() == 1)
    );

    let preview = run(&["document", "preview", root_text, &imported_id]);
    assert!(preview.status.success(), "{}", stderr(&preview));
    let preview: serde_json::Value = serde_json::from_str(&stdout(&preview)).expect("preview JSON");
    assert_eq!(preview["sourceAvailable"], true);
    assert!(
        preview["html"]
            .as_str()
            .is_some_and(|html| html.contains("Imported by the subprocess CLI"))
    );

    let anchors = run(&["document", "anchors", root_text, &imported_id]);
    assert!(anchors.status.success(), "{}", stderr(&anchors));
    let anchors: serde_json::Value = serde_json::from_str(&stdout(&anchors)).expect("anchors JSON");
    assert_eq!(anchors["anchors"][0]["anchor"], "cli-anchor");

    let extracted = run(&["document", "extract", root_text, &imported_id]);
    assert!(extracted.status.success(), "{}", stderr(&extracted));
    let extracted: serde_json::Value =
        serde_json::from_str(&stdout(&extracted)).expect("extract JSON");
    assert!(
        extracted["candidates"]
            .as_array()
            .is_some_and(|candidates| candidates.iter().any(|candidate| {
                candidate["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("subprocess CLI"))
            }))
    );

    let assertion_id = records
        .iter()
        .find(|record| record["kind"] == "assertion")
        .and_then(|record| record["recordId"].as_str())
        .expect("assertion id")
        .to_owned();
    let explained = run(&["memory", "explain", root_text, &assertion_id]);
    assert!(explained.status.success(), "{}", stderr(&explained));
    let explained: serde_json::Value =
        serde_json::from_str(&stdout(&explained)).expect("explanation JSON");
    assert_eq!(explained["assertion"]["lifecycle"], "proposed");
    assert_eq!(explained["evidence"][0]["availability"], "retained");
    assert!(explained["evidence"][0]["excerptBase64"].is_string());

    let beliefs = run(&[
        "memory",
        "beliefs",
        root_text,
        "--scope",
        "project:cedar",
        "--at",
        "2026-11-10T00:00:00Z",
    ]);
    assert!(beliefs.status.success(), "{}", stderr(&beliefs));
    let beliefs: serde_json::Value = serde_json::from_str(&stdout(&beliefs)).expect("beliefs JSON");
    assert_eq!(beliefs["beliefs"].as_array().map(Vec::len), Some(0));

    let revisions = run(&["memory", "revisions", root_text, &assertion_id]);
    assert!(revisions.status.success(), "{}", stderr(&revisions));
    let revisions: serde_json::Value =
        serde_json::from_str(&stdout(&revisions)).expect("revisions JSON");
    let revisions = revisions.as_array().expect("revision list");
    assert_eq!(revisions.len(), 1);
    assert_eq!(revisions[0]["lifecycle"], "proposed");

    let barriered = run(&["workspace", "barrier", root_text]);
    assert!(barriered.status.success());
    let barriered: serde_json::Value =
        serde_json::from_str(&stdout(&barriered)).expect("barrier JSON");
    assert_eq!(barriered["eligibilityGeneration"], 2);

    let source_id = records
        .iter()
        .find(|record| record["kind"] == "source-revision")
        .and_then(|record| record["recordId"].as_str())
        .expect("source id")
        .to_owned();
    let planned = run(&[
        "memory",
        "retain",
        root_text,
        "prune",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-author",
        "--idempotency-key",
        "cli-prune",
        "--source",
        &source_id,
        "--dry-run",
    ]);
    assert!(planned.status.success(), "{}", stderr(&planned));
    let planned: serde_json::Value = serde_json::from_str(&stdout(&planned)).expect("plan JSON");
    assert_eq!(planned["operationKind"], "source-pruning");
    assert!(
        planned["survivingAssertions"]
            .as_array()
            .is_some_and(|assertions| !assertions.is_empty())
    );

    let pruned = run(&[
        "memory",
        "retain",
        root_text,
        "prune",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-author",
        "--idempotency-key",
        "cli-prune",
        "--source",
        &source_id,
    ]);
    assert!(pruned.status.success(), "{}", stderr(&pruned));
    let pruned: serde_json::Value =
        serde_json::from_str(&stdout(&pruned)).expect("prune result JSON");
    assert_eq!(pruned["operationKind"], "source-pruning");
    assert_eq!(pruned["logicalWithdrawal"], true);
    let operation_id = pruned["operationId"]
        .as_str()
        .expect("operation id")
        .to_owned();
    let status = run(&["memory", "retention-status", root_text, &operation_id]);
    assert!(status.status.success(), "{}", stderr(&status));
    let status: serde_json::Value =
        serde_json::from_str(&stdout(&status)).expect("retention status JSON");
    assert_eq!(status["operationId"], operation_id);

    let explained = run(&["memory", "explain", root_text, &assertion_id]);
    assert!(explained.status.success(), "{}", stderr(&explained));
    let explained: serde_json::Value =
        serde_json::from_str(&stdout(&explained)).expect("post-prune explanation");
    assert_eq!(explained["evidence"][0]["availability"], "pruned");
    assert!(explained["evidence"][0]["excerptBase64"].is_null());
}
