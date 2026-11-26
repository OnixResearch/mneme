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

#[test]
fn capture_freezes_and_reads_originals_from_a_bare_manifest_name() {
    let scratch = tempfile::tempdir().expect("scratch directory");
    let controls = scratch.path().join("controls");
    let generated = run(&[
        "eval",
        "capture",
        "generate",
        "--directory",
        controls.to_str().expect("UTF-8 test path"),
    ]);
    assert!(generated.status.success(), "{}", stderr(&generated));
    let from_corpus = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
            .current_dir(&controls)
            .args(["eval", "capture"])
            .args(args)
            .args(["--corpus", "corpus.json", "--truth", "truth.private.json"])
            .arg("--source")
            .arg(repository())
            .output()
            .expect("command runs from the corpus directory")
    };
    let frozen = from_corpus(&[
        "freeze",
        "--profile",
        "profile.control.json",
        "--destination",
        "freeze.json",
    ]);
    assert!(frozen.status.success(), "{}", stderr(&frozen));
    let evaluated = from_corpus(&["run", "--freeze", "freeze.json", "--directory", "run"]);
    assert_eq!(evaluated.status.code(), Some(1), "{}", stderr(&evaluated));
    let report: serde_json::Value = serde_json::from_slice(&evaluated.stdout).expect("report");
    assert_eq!(report["lane"], "deterministic-lifecycle");
    assert_eq!(report["completed"], true);
    let attempts = report["attempts"].as_array().expect("attempts");
    assert!(attempts.iter().any(|attempt| {
        attempt["phase"] == "initial"
            && attempt["admitted-sha256"].as_str().is_some()
            && attempt["admitted-sha256"] == attempt["original-sha256"]
    }));
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn cli_value(output: &std::process::Output) -> mneme_core::Value {
    mneme_core::decode_document(&stdout(output)).expect("tagged API response")
}

fn cli_field<'a>(value: &'a mneme_core::Value, name: &str) -> &'a mneme_core::Value {
    value
        .as_dictionary()
        .and_then(|entries| entries.get(&mneme_core::Value::symbol(name)))
        .expect("response field")
}

fn cli_symbol(value: &mneme_core::Value) -> &str {
    value
        .as_symbol()
        .map(|symbol| symbol.as_str())
        .expect("symbol")
}

fn cli_record_fields<'a>(value: &'a mneme_core::Value, label: &str) -> &'a [mneme_core::Value] {
    let record = value.as_record().expect("typed record");
    assert_eq!(cli_symbol(record.label()), label);
    record.fields()
}

fn cli_solution_bindings(solution: &mneme_core::Value) -> &[mneme_core::Value] {
    cli_record_fields(solution, "prolog-solution")[0]
        .as_sequence()
        .expect("binding sequence")
}

fn cli_binding_string<'a>(solution: &'a mneme_core::Value, name: &str) -> &'a str {
    let binding = cli_solution_bindings(solution)
        .iter()
        .map(|binding| cli_record_fields(binding, "prolog-binding"))
        .find(|fields| fields[0].as_string() == Some(name))
        .expect("binding name");
    cli_record_fields(&binding[1], "prolog-string")[0]
        .as_string()
        .expect("string binding")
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
    let rendered = stdout(&output);
    assert!(output.status.success(), "{}\n{rendered}", stderr(&output));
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
    let before_plan = run(&["workspace", "status", root_text]);
    assert!(before_plan.status.success(), "{}", stderr(&before_plan));
    let before_plan: serde_json::Value =
        serde_json::from_str(&stdout(&before_plan)).expect("status JSON");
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
        "cli-prune-plan",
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
    // A plan alone must not advance the workspace; the dry run has its own key,
    // so a mutation would also be visible as a new sequence.
    let after_plan = run(&["workspace", "status", root_text]);
    assert!(after_plan.status.success(), "{}", stderr(&after_plan));
    let after_plan: serde_json::Value =
        serde_json::from_str(&stdout(&after_plan)).expect("status JSON");
    assert_eq!(after_plan["revision"], before_plan["revision"]);
    assert_eq!(after_plan["sequence"], before_plan["sequence"]);
    assert_eq!(after_plan["recordCount"], before_plan["recordCount"]);
    assert_eq!(
        after_plan["eligibilityGeneration"],
        before_plan["eligibilityGeneration"]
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

fn seed_workspace() -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().join("workspace");
    let root_text = root.to_str().expect("utf8 root");
    let init = run(&["workspace", "init", root_text]);
    assert!(init.status.success(), "{}", stderr(&init));
    let initialized: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init JSON");
    let genesis = initialized["revision"]
        .as_str()
        .expect("revision")
        .to_owned();
    let command_path = temp.path().join("seed.json");
    std::fs::write(
        &command_path,
        serde_json::to_string_pretty(&workspace_command(&genesis, "seed-commit")).expect("json"),
    )
    .expect("seed command");
    let committed = run(&[
        "workspace",
        "commit",
        root_text,
        command_path.to_str().expect("utf8"),
    ]);
    assert!(committed.status.success(), "{}", stderr(&committed));
    (temp, root)
}

fn seed_record_id(kind: &str) -> String {
    mneme_core::fixtures::fixture_batch()
        .iter()
        .find(|record| record.kind.symbol() == kind)
        .map(|record| record.record_id.to_hex())
        .expect("fixture record")
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) {
    let mut pending = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((source, target)) = pending.pop() {
        std::fs::create_dir_all(&target).expect("copy directory");
        let entries: Vec<_> = std::fs::read_dir(&source)
            .expect("read directory")
            .map(|entry| entry.expect("directory entry"))
            .collect();
        // The loop below pushes at most one entry per child, so reserve that
        // room up front instead of growing the stack one directory at a time.
        pending.reserve(entries.len());
        for entry in entries {
            let destination = target.join(entry.file_name());
            if entry.file_type().expect("file type").is_dir() {
                pending.push((entry.path(), destination));
            } else {
                std::fs::copy(entry.path(), &destination).expect("copy file");
            }
        }
    }
}

fn value_dictionary(entries: Vec<(&str, mneme_core::Value)>) -> mneme_core::Value {
    mneme_core::Value::symbol_dictionary(
        entries
            .into_iter()
            .map(|(name, value)| (mneme_core::Symbol::from(name), value)),
    )
}

/// A rule bundle deriving `named(Subject, Label)` from `entity` facts.
fn query_rule_bundle() -> serde_json::Value {
    let variable = |name: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let atom = |predicate: &str, terms: Vec<mneme_core::Value>| {
        value_dictionary(vec![
            ("predicate", mneme_core::Value::string(predicate)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let rule = value_dictionary(vec![
        ("id", mneme_core::Value::string("named")),
        ("head", atom("named", vec![variable("X"), variable("L")])),
        (
            "body",
            mneme_core::Value::sequence(vec![value_dictionary(vec![
                ("kind", mneme_core::Value::symbol("positive")),
                (
                    "atom",
                    atom("entity", vec![variable("X"), variable("T"), variable("L")]),
                ),
            ])]),
        ),
    ]);
    let bundle = value_dictionary(vec![
        ("id", mneme_core::Value::string("cli-query")),
        ("version", mneme_core::Value::string("1")),
        ("schema-version", mneme_core::Value::integer(3)),
        (
            "base-predicates",
            value_dictionary(vec![("entity", mneme_core::Value::integer(3))]),
        ),
        (
            "complete-predicates",
            mneme_core::Value::sequence(vec![mneme_core::Value::string("entity")]),
        ),
        ("rules", mneme_core::Value::sequence(vec![rule])),
    ]);
    mneme_core::encode_document(&bundle)
}

#[test]
fn record_digest_recomputes_both_boundaries() {
    let assertion = fixture("typed-records/records/assertion-proposed.json");
    let text = std::fs::read_to_string(&assertion).expect("fixture document");
    let value = mneme_core::decode_document(&text).expect("tagged document");
    let envelope =
        mneme_core::validate_record_value(&value, &mneme_core::SchemaRegistry::production(), None)
            .expect("valid envelope");
    let output = run(&["record", "digest", assertion.to_str().expect("utf8 path")]);
    assert!(output.status.success(), "{}", stderr(&output));
    let digest: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("digest JSON");
    let record = &digest["records"][0];
    assert_eq!(record["fullDigest"]["hex"], envelope.full_digest().to_hex());
    assert_eq!(
        record["payloadDigest"]["hex"],
        envelope.payload_digest().to_hex()
    );
    assert_ne!(
        record["fullDigest"]["hex"], record["payloadDigest"]["hex"],
        "the two boundaries must digest different byte sets"
    );
}

#[test]
fn memory_retain_refuses_selectors_and_flags_it_would_ignore() {
    let (_temp, root) = seed_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let source = seed_record_id("source-revision");
    let assertion = seed_record_id("assertion");
    let source = source.as_str();
    let assertion = assertion.as_str();
    let digest =
        mneme_core::ContentDigest::of_source_bytes(mneme_core::fixtures::SOURCE_TEXT.as_bytes())
            .to_hex();
    let digest = digest.as_str();

    let both = run(&[
        "memory",
        "retain",
        root_text,
        "prune",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-author",
        "--idempotency-key",
        "both-selectors",
        "--source",
        source,
        "--digest",
        digest,
        "--dry-run",
    ]);
    assert_eq!(both.status.code(), Some(2), "{}", stdout(&both));

    let wrong_selector = run(&[
        "memory",
        "retain",
        root_text,
        "prune",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-author",
        "--idempotency-key",
        "assertion-on-prune",
        "--assertion",
        assertion,
        "--dry-run",
    ]);
    assert_eq!(wrong_selector.status.code(), Some(2));
    assert!(stderr(&wrong_selector).contains("does not read --assertion"));

    let ignored_effective = run(&[
        "memory",
        "retain",
        root_text,
        "forget",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-author",
        "--idempotency-key",
        "effective-on-forget",
        "--source",
        source,
        "--effective",
        "2026-01-01T00:00:00Z",
        "--dry-run",
    ]);
    assert_eq!(ignored_effective.status.code(), Some(2));
    assert!(stderr(&ignored_effective).contains("does not read --effective"));

    let expired = run(&[
        "memory",
        "retain",
        root_text,
        "expire",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-author",
        "--idempotency-key",
        "expiry-without-instant",
        "--assertion",
        assertion,
        "--dry-run",
    ]);
    assert_eq!(expired.status.code(), Some(2));
    assert!(stderr(&expired).contains("--effective"));
}

#[test]
fn document_import_dry_run_fails_for_an_invalid_document() {
    let (_temp, root) = seed_workspace();
    let root_text = root.to_str().expect("utf8 root");
    std::fs::create_dir_all(root.join("working/docs")).expect("working docs");
    std::fs::write(root.join("working/docs/bad.adoc"), [0xff_u8, 0xfe]).expect("invalid source");
    let output = run(&[
        "document",
        "import",
        root_text,
        "docs/bad.adoc",
        "--scope",
        "project:cedar",
        "--actor",
        "cli-doc-author",
        "--idempotency-key",
        "invalid-dry-run",
        "--dry-run",
    ]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    let validated: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("validation JSON");
    assert_eq!(validated["valid"], false);
}

#[test]
fn workspace_restore_refuses_reads_until_the_ledger_applies() {
    let (temp, root) = seed_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let ledger = temp.path().join("ledger.bin");
    let exported = run(&[
        "workspace",
        "export-ledger",
        root_text,
        "--out",
        ledger.to_str().expect("ledger path"),
    ]);
    assert!(exported.status.success(), "{}", stderr(&exported));

    let copy = temp.path().join("copy");
    copy_tree(&root, &copy);
    let copy_text = copy.to_str().expect("copy root");

    // A restore that cannot apply its ledger leaves the copy pending, and a
    // read must refuse rather than serve pre-restore content.
    let broken = temp.path().join("broken.bin");
    std::fs::write(&broken, b"not-a-ledger").expect("broken ledger");
    let failed = run(&[
        "workspace",
        "restore",
        copy_text,
        "--ledger",
        broken.to_str().expect("broken path"),
    ]);
    assert_eq!(failed.status.code(), Some(2), "{}", stdout(&failed));
    let blocked = run(&["workspace", "snapshot", copy_text]);
    assert_eq!(blocked.status.code(), Some(2));
    assert!(stderr(&blocked).contains("restored"));

    let restored = run(&[
        "workspace",
        "restore",
        copy_text,
        "--ledger",
        ledger.to_str().expect("ledger path"),
    ]);
    assert!(restored.status.success(), "{}", stderr(&restored));
    let receipt: serde_json::Value =
        serde_json::from_str(&stdout(&restored)).expect("restore receipt");
    assert!(receipt["generation"].as_u64().unwrap_or(0) >= 1);
    let readable = run(&["workspace", "snapshot", copy_text]);
    assert!(readable.status.success(), "{}", stderr(&readable));
}

#[test]
fn memory_query_reports_rows_and_coverage() {
    let (temp, root) = seed_workspace();
    let rules = temp.path().join("rules.json");
    std::fs::write(
        &rules,
        serde_json::to_string_pretty(&query_rule_bundle()).expect("rule JSON"),
    )
    .expect("rule file");
    let output = run(&[
        "memory",
        "query",
        root.to_str().expect("utf8 root"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rule path"),
        "--relation",
        "named",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let result: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("query JSON");
    assert_eq!(result["status"], "complete");
    assert_eq!(result["absenceEstablished"], false);
    assert!(
        result["coverage"]
            .as_array()
            .is_some_and(|coverage| coverage
                .iter()
                .any(|entry| entry["predicate"] == "entity" && entry["status"] == "complete")),
        "coverage must report the base extent: {result}"
    );
    let rows = result["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 1, "{result}");
    assert_eq!(rows[0]["values"][1]["v"], "Cedar Notes");
}

#[test]
fn memory_consolidate_commits_proposed_assertions_only() {
    let (_temp, root) = seed_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let job = [
        "memory",
        "consolidate",
        root_text,
        "--scope",
        "project:cedar",
        "--job-key",
        "cli-consolidate",
        "--query",
        "SQLite",
    ];
    let output = run(&job);
    assert!(output.status.success(), "{}", stderr(&output));
    let receipt: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("receipt JSON");
    assert_eq!(receipt["accepted"], false);
    let committed = receipt["committed"]
        .as_array()
        .expect("committed proposals");
    assert!(
        !committed.is_empty(),
        "no proposal was committed: {receipt}"
    );
    for proposal in committed {
        assert_eq!(proposal["lifecycle"], "proposed");
    }
    let snapshot = run(&["workspace", "snapshot", root_text]);
    assert!(snapshot.status.success(), "{}", stderr(&snapshot));
    let snapshot: serde_json::Value =
        serde_json::from_str(&stdout(&snapshot)).expect("snapshot JSON");
    let records = snapshot["records"].as_array().expect("records");
    for proposal in committed {
        let id = proposal["assertion"].as_str().expect("assertion id");
        let stored = records
            .iter()
            .find(|record| record["recordId"] == id)
            .expect("committed assertion record");
        assert_eq!(stored["lifecycle"], "proposed");
    }
}

/// The pinned engine the check environment names, or a loud failure.
///
/// The development shell and the Nix check set `MNEME_SCRYER_PROLOG`; a run
/// without it fails instead of passing without an engine.
#[allow(unknown_lints, ambient_env)] // the check environment names the pinned engine
fn real_engine() -> std::path::PathBuf {
    let value = std::env::var("MNEME_SCRYER_PROLOG").unwrap_or_default();
    assert!(
        !value.trim().is_empty(),
        "MNEME_SCRYER_PROLOG is not set: this test needs the pinned Scryer Prolog 0.10.0 \
         executable, which the development shell and the Nix check provide. It must not pass \
         without running a real engine."
    );
    let path = std::path::PathBuf::from(value);
    assert!(
        path.is_file(),
        "MNEME_SCRYER_PROLOG does not name a file; it must be the pinned Scryer Prolog 0.10.0 \
         executable"
    );
    path
}

/// Write one executable shell script that answers as a Prolog engine.
///
/// The worker starts an engine as `engine -f --no-add-history <script>` with a
/// cleared environment, so the script must be a real executable that only uses
/// shell builtins: `printf` is enough to reproduce the restricted output
/// protocol, a solution line `Name=Term,Name=Term…` per solution followed by
/// the completion marker.
fn fake_engine(directory: &std::path::Path, name: &str, lines: &[String]) -> std::path::PathBuf {
    let path = directory.join(name);
    // Each line becomes one `printf '%s\n' '<line>'` command.
    let size = lines.iter().map(|line| line.len() + 20).sum::<usize>() + 10;
    let mut script = String::with_capacity(size);
    script.push_str("#!/bin/sh\n");
    for line in lines {
        assert!(
            !line.contains('\''),
            "an engine output line cannot be quoted this way: {line}"
        );
        script.push_str(&format!("printf '%s\\n' '{line}'\n"));
    }
    std::fs::write(&path, script).expect("engine script");
    let mut permissions = std::fs::metadata(&path)
        .expect("script metadata")
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&path, permissions).expect("script permissions");
    path
}

/// A Prolog program document with no request-local rules.
fn empty_program() -> serde_json::Value {
    let rules = mneme_core::Value::sequence(Vec::new());
    mneme_core::encode_document(&value_dictionary(vec![("rules", rules)]))
}

/// Run the CLI with the engine variable set for this child only.
fn run_with_engine(args: &[&str], engine: &std::path::Path) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .env("MNEME_SCRYER_PROLOG", engine)
        .current_dir(repository())
        .output()
        .expect("command runs")
}

/// Write one program document and return its path.
fn write_program(
    directory: &std::path::Path,
    name: &str,
    program: &serde_json::Value,
) -> std::path::PathBuf {
    let path = directory.join(name);
    let text = serde_json::to_string_pretty(program).expect("program JSON");
    std::fs::write(&path, text).expect("program document");
    path
}

/// The current revision label of one workspace.
fn workspace_revision(root: &str) -> String {
    let status = run(&["workspace", "status", root]);
    assert!(status.status.success(), "{}", stderr(&status));
    let status: serde_json::Value = serde_json::from_str(&stdout(&status)).expect("status JSON");
    status["revision"]
        .as_str()
        .expect("revision label")
        .to_owned()
}

#[test]
fn memory_prove_rejects_fake_engine_output_without_a_bound_protocol_header() {
    let (temp, root) = seed_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let revision = workspace_revision(root_text);
    let engine = fake_engine(
        temp.path(),
        "engine-alpha.sh",
        &["X=\"alpha\",N=7".to_owned(), "!mneme-complete".to_owned()],
    );
    let program = write_program(temp.path(), "program.json", &empty_program());
    let output = run_with_engine(
        &[
            "memory",
            "prove",
            root_text,
            "--scope",
            "project:cedar",
            "--goal",
            "path(\"a\", X, N)",
            "--mode",
            "enumerate",
            "--rules",
            program.to_str().expect("utf8 program"),
        ],
        &engine,
    );
    assert!(!output.status.success());
    let document = cli_value(&output);
    assert_eq!(cli_symbol(cli_field(&document, "status")), "failed");
    let data = cli_field(&document, "data");
    assert_eq!(cli_symbol(cli_field(data, "status")), "failed");
    assert_eq!(cli_symbol(cli_field(data, "mode")), "enumerate");
    let context = cli_record_fields(
        cli_field(cli_field(&document, "context"), "workspace-revision"),
        "workspace-revision",
    );
    assert_eq!(context[0].as_string(), Some(revision.as_str()));
    assert_eq!(cli_field(data, "readback-valid").as_boolean(), Some(false));
    assert!(
        cli_field(data, "reason")
            .as_string()
            .expect("readback reason")
            .contains("header")
    );
    let result = cli_record_fields(cli_field(data, "result"), "prolog-enumerate-result");
    assert!(result[0].as_sequence().expect("solutions").is_empty());
}

#[test]
fn memory_prove_reports_partial_when_engine_output_exceeds_the_budget() {
    let (temp, root) = seed_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let mut lines = vec!["X=1".to_owned(); 40];
    lines.push("!mneme-complete".to_owned());
    let engine = fake_engine(temp.path(), "engine-chatty.sh", &lines);
    let program = write_program(temp.path(), "program.json", &empty_program());
    let output = run_with_engine(
        &[
            "memory",
            "prove",
            root_text,
            "--scope",
            "project:cedar",
            "--goal",
            "path(\"a\", X)",
            "--mode",
            "enumerate",
            "--rules",
            program.to_str().expect("utf8 program"),
            "--max-output-bytes",
            "32",
            "--max-solutions",
            "100",
        ],
        &engine,
    );
    // A bounded answer that hit its byte budget is visible as partial, but
    // legacy fake rows without the request-bound header are never admitted.
    assert!(output.status.success(), "{}", stderr(&output));
    let document = cli_value(&output);
    assert_eq!(cli_symbol(cli_field(&document, "status")), "partial");
    let data = cli_field(&document, "data");
    assert_eq!(cli_symbol(cli_field(data, "status")), "partial");
    assert_eq!(cli_symbol(cli_field(data, "stop")), "output-limit");
    assert_eq!(cli_field(data, "exhaustive").as_boolean(), Some(false));
    assert_eq!(
        cli_field(data, "output-limit-exceeded").as_boolean(),
        Some(true)
    );
    assert_eq!(cli_field(data, "readback-valid").as_boolean(), Some(false));
    let result = cli_record_fields(cli_field(data, "result"), "prolog-enumerate-result");
    assert!(result[0].as_sequence().expect("solutions").is_empty());
}

/// A workspace command that promotes the fixture assertion to accepted.
fn accepted_command(base: &str) -> serde_json::Value {
    let record = mneme_core::encode_value(&mneme_core::fixtures::accepted_assertion().to_value());
    serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base,
        "actor": "cli-author",
        "scope": { "class": "project", "local": "cedar" },
        "idempotencyKey": "seed-accept",
        "records": [record],
        "sourceBlobs": [],
        "publications": [],
        "importCandidates": []
    })
}

/// Seed a workspace whose fixture assertion has reached the accepted lifecycle.
fn seed_accepted_workspace() -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().join("workspace");
    let root_text = root.to_str().expect("utf8 root");
    let init = run(&["workspace", "init", root_text]);
    assert!(init.status.success(), "{}", stderr(&init));
    let initialized: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init JSON");
    let genesis = initialized["revision"]
        .as_str()
        .expect("revision")
        .to_owned();
    let proposal = temp.path().join("seed.json");
    std::fs::write(
        &proposal,
        serde_json::to_string_pretty(&workspace_command(&genesis, "seed-commit")).expect("json"),
    )
    .expect("seed command");
    let committed = run(&[
        "workspace",
        "commit",
        root_text,
        proposal.to_str().expect("utf8"),
    ]);
    assert!(committed.status.success(), "{}", stderr(&committed));
    let outcome: serde_json::Value =
        serde_json::from_str(&stdout(&committed)).expect("commit JSON");
    let base = outcome["revision"].as_str().expect("revision").to_owned();
    let acceptance = temp.path().join("accept.json");
    std::fs::write(
        &acceptance,
        serde_json::to_string_pretty(&accepted_command(&base)).expect("json"),
    )
    .expect("acceptance command");
    let committed = run(&[
        "workspace",
        "commit",
        root_text,
        acceptance.to_str().expect("utf8"),
    ]);
    assert!(committed.status.success(), "{}", stderr(&committed));
    (temp, root)
}

#[test]
fn memory_prove_answers_through_the_configured_real_engine() {
    let engine = real_engine();
    let (temp, root) = seed_accepted_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let revision = workspace_revision(root_text);
    let program = write_program(temp.path(), "program.json", &empty_program());
    let output = run_with_engine(
        &[
            "memory",
            "prove",
            root_text,
            "--scope",
            "project:cedar",
            "--goal",
            "assertion(\"storage-engine\", X, V)",
            "--mode",
            "enumerate",
            "--rules",
            program.to_str().expect("utf8 program"),
        ],
        &engine,
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let document = cli_value(&output);
    assert_eq!(cli_symbol(cli_field(&document, "status")), "ok");
    let data = cli_field(&document, "data");
    assert_eq!(cli_symbol(cli_field(data, "status")), "complete");
    assert_eq!(cli_symbol(cli_field(data, "mode")), "enumerate");
    assert_eq!(cli_field(data, "exhaustive").as_boolean(), Some(true));
    let context = cli_record_fields(
        cli_field(cli_field(&document, "context"), "workspace-revision"),
        "workspace-revision",
    );
    assert_eq!(context[0].as_string(), Some(revision.as_str()));
    let result = cli_record_fields(cli_field(data, "result"), "prolog-enumerate-result");
    let solutions = result[0].as_sequence().expect("solutions");
    assert_eq!(
        solutions.len(),
        1,
        "the workspace holds one accepted assertion"
    );
    let subject = mneme_core::fixtures::entity_id().to_hex();
    assert_eq!(cli_binding_string(&solutions[0], "X"), subject.as_str());
    assert_eq!(cli_binding_string(&solutions[0], "V"), "SQLite");
    let solution = cli_record_fields(&solutions[0], "prolog-solution");
    let certification = cli_record_fields(&solution[3], "uncertified");
    assert_eq!(
        certification[0].as_string(),
        Some("engine returned no premise certificate")
    );
}

#[test]
fn memory_prove_returns_the_advertised_real_engine_shape_for_every_mode() {
    let engine = real_engine();
    let (temp, root) = seed_accepted_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let original_revision = workspace_revision(root_text);
    let program = write_program(temp.path(), "program.json", &empty_program());
    let subject = mneme_core::fixtures::entity_id().to_hex();
    let ground_goal = format!("assertion(\"storage-engine\", \"{subject}\", \"SQLite\")");
    let variable_goal = "assertion(\"storage-engine\", X, V)";
    for (mode, goal) in [
        ("ground-test", ground_goal.as_str()),
        ("find-one", variable_goal),
        ("enumerate", variable_goal),
        ("collect", variable_goal),
    ] {
        let output = run_with_engine(
            &[
                "memory",
                "prove",
                root_text,
                "--scope",
                "project:cedar",
                "--goal",
                goal,
                "--mode",
                mode,
                "--rules",
                program.to_str().expect("utf8 program"),
            ],
            &engine,
        );
        assert!(output.status.success(), "{mode}: {}", stderr(&output));
        let document = cli_value(&output);
        let data = cli_field(&document, "data");
        assert_eq!(cli_symbol(cli_field(&document, "status")), "ok");
        assert_eq!(cli_symbol(cli_field(data, "mode")), mode);
        assert_eq!(cli_symbol(cli_field(data, "status")), "complete");
        assert!(cli_field(data, "operation-completed").as_boolean() == Some(true));
        let result = cli_field(data, "result");
        match mode {
            "ground-test" => {
                let fields = cli_record_fields(result, "prolog-ground-test-result");
                assert_eq!(cli_symbol(&fields[0]), "true");
                assert_eq!(cli_field(data, "exhaustive").as_boolean(), Some(true));
            }
            "find-one" => {
                let fields = cli_record_fields(result, "prolog-find-one-result");
                assert_eq!(cli_field(data, "exhaustive").as_boolean(), Some(false));
                let solution = &fields[0];
                assert_eq!(cli_binding_string(solution, "X"), subject.as_str());
                assert_eq!(cli_binding_string(solution, "V"), "SQLite");
            }
            "enumerate" | "collect" => {
                let label = if mode == "enumerate" {
                    "prolog-enumerate-result"
                } else {
                    "prolog-collect-result"
                };
                let fields = cli_record_fields(result, label);
                assert_eq!(cli_field(data, "exhaustive").as_boolean(), Some(true));
                let solutions = fields[0].as_sequence().expect("solutions");
                assert_eq!(solutions.len(), 1);
                assert_eq!(cli_binding_string(&solutions[0], "X"), subject.as_str());
                assert_eq!(cli_binding_string(&solutions[0], "V"), "SQLite");
            }
            other => unreachable!("unexpected test mode {other}"),
        }
    }
    assert_eq!(workspace_revision(root_text), original_revision);
}

#[test]
fn memory_prove_can_keep_a_local_goal_variable_out_of_readback() {
    let engine = real_engine();
    let (temp, root) = seed_accepted_workspace();
    let root_text = root.to_str().expect("utf8 root");
    let program = write_program(temp.path(), "program.json", &empty_program());
    let output = run_with_engine(
        &[
            "memory",
            "prove",
            root_text,
            "--scope",
            "project:cedar",
            "--goal",
            "assertion(\"storage-engine\", S, V)",
            "--mode",
            "find-one",
            "--local",
            "V",
            "--rules",
            program.to_str().expect("utf8 program"),
        ],
        &engine,
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let document = cli_value(&output);
    let data = cli_field(&document, "data");
    assert_eq!(cli_symbol(cli_field(data, "mode")), "find-one");
    let result = cli_record_fields(cli_field(data, "result"), "prolog-find-one-result");
    let solution = &result[0];
    let bindings = cli_solution_bindings(solution);
    assert_eq!(bindings.len(), 1);
    let binding = cli_record_fields(&bindings[0], "prolog-binding");
    assert_eq!(binding[0].as_string(), Some("S"));
    assert_eq!(
        cli_binding_string(solution, "S"),
        mneme_core::fixtures::entity_id().to_hex().as_str()
    );

    let duplicate_local = run_with_engine(
        &[
            "memory",
            "prove",
            root_text,
            "--scope",
            "project:cedar",
            "--goal",
            "assertion(\"storage-engine\", S, V)",
            "--local",
            "V",
            "--local",
            "V",
            "--rules",
            program.to_str().expect("utf8 program"),
        ],
        &engine,
    );
    assert!(!duplicate_local.status.success());
    assert!(stderr(&duplicate_local).contains("local variable was declared more than once"));
}

#[test]
fn research_cli_and_native_library_agree_on_revision_scope_and_retained_passage() {
    let temporary = tempfile::tempdir().expect("temporary workspace");
    let root = temporary.path().join("workspace");
    let root_text = root.to_str().expect("UTF-8 workspace path");
    let initialized = run(&["workspace", "init", root_text]);
    assert!(initialized.status.success(), "{}", stderr(&initialized));
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");
    let vault = mneme_desktop::notes::Vault::open(&root, "cli", scope);
    let source = "# Captured source\n\nFirst é é. Second é é.\n";
    let document = vault
        .create_note_from_source("CLI citation", mneme_notes::Format::Markdown, source)
        .expect("capture");
    let prepared = run(&[
        "research",
        "prepare",
        root_text,
        "--scope",
        "project:cedar",
        "--question",
        "What should be retained?",
    ]);
    assert!(prepared.status.success(), "{}", stderr(&prepared));
    let edit: mneme_desktop::model::research::Edit =
        serde_json::from_str(&stdout(&prepared)).expect("edit intent");
    let edit_file = temporary.path().join("intent.json");
    std::fs::write(&edit_file, stdout(&prepared)).expect("retain edit intent");
    let put = run(&[
        "research",
        "put",
        root_text,
        "--scope",
        "project:cedar",
        edit_file.to_str().expect("intent path"),
    ]);
    assert!(put.status.success(), "{}", stderr(&put));
    let saved: serde_json::Value = serde_json::from_str(&stdout(&put)).expect("saved result");
    let shown = run(&[
        "research",
        "show",
        root_text,
        "--scope",
        "project:cedar",
        &edit.id,
    ]);
    assert!(shown.status.success(), "{}", stderr(&shown));
    let shared = vault
        .research_projection(
            mneme_core::RecordId::from_hex(&edit.id).expect("id"),
            None,
            32,
        )
        .expect("shared projection");
    let cli: serde_json::Value = serde_json::from_str(&stdout(&shown)).expect("CLI projection");
    assert_eq!(
        cli,
        serde_json::to_value(&shared).expect("library projection")
    );
    assert_eq!(cli["revision"], saved["workspace_revision"]);
    let request_file = temporary.path().join("selection-request.json");
    let start = source.rfind("é é").expect("second Unicode quotation");
    let workspace = vault.open_workspace_handle().expect("workspace handle");
    let request = mneme_desktop::model::research::Select {
        document: document.to_hex(),
        view: "cli-source".to_owned(),
        view_generation: 4,
        workspace_revision: workspace.current_revision().expect("revision").to_hex(),
        generation: workspace.eligibility_generation().expect("generation"),
        start: start as u64,
        end: (start + "é é".len()) as u64,
    };
    std::fs::write(
        &request_file,
        serde_json::to_vec(&request).expect("request JSON"),
    )
    .expect("request file");
    let selected = run(&[
        "research",
        "select",
        root_text,
        "--scope",
        "project:cedar",
        request_file.to_str().expect("request path"),
    ]);
    assert!(selected.status.success(), "{}", stderr(&selected));
    let selection: mneme_desktop::model::research::passage::Selection =
        serde_json::from_str(&stdout(&selected)).expect("selection");
    let opened = run(&[
        "research",
        "open",
        root_text,
        "--scope",
        "project:cedar",
        &selection.citation.uri(),
    ]);
    assert!(opened.status.success(), "{}", stderr(&opened));
    let opened: serde_json::Value =
        serde_json::from_str(&stdout(&opened)).expect("reopened source");
    assert_eq!(opened["source"], source);
    assert_eq!(opened["quote"], "é é");
    let retained = std::fs::read(&edit_file).expect("retained intent");
    let mut stale: mneme_desktop::model::research::Edit =
        serde_json::from_slice(&retained).expect("retained intent JSON");
    stale.operation_key.push_str("-stale");
    stale.proposal.interpretation = "Keep my proposed text".to_owned();
    std::fs::write(
        &edit_file,
        serde_json::to_vec(&stale).expect("stale proposal"),
    )
    .expect("retain proposed edit");
    let refused = run(&[
        "research",
        "put",
        root_text,
        "--scope",
        "project:cedar",
        edit_file.to_str().expect("intent path"),
    ]);
    assert!(!refused.status.success());
    assert!(stderr(&refused).contains("proposed edit remains"));
    let preserved: mneme_desktop::model::research::Edit =
        serde_json::from_slice(&std::fs::read(&edit_file).expect("preserved proposal"))
            .expect("proposal JSON");
    assert_eq!(preserved.proposal.interpretation, "Keep my proposed text");
}

#[test]
fn memory_query_federates_attached_vaults_with_pinned_revision_and_negation() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().expect("temp");
    let insights = temp.path().join("onix-insights-mneme");
    let bookmarks = temp.path().join("x-bookmarks-mneme");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let commit_entity =
        |root: &std::path::Path, key: &str, id_byte: u8, kind: &str, label: &str| {
            let mut ws = if root.join("ledger.sqlite3").exists() {
                mneme_store::Workspace::open(
                    root,
                    mneme_store::WorkspaceConfig::new(
                        Box::new(mneme_store::SystemClock),
                        Box::new(mneme_store::NoFaults),
                    ),
                )
                .expect("open")
            } else {
                mneme_store::Workspace::create(
                    root,
                    mneme_store::WorkspaceConfig::new(
                        Box::new(mneme_store::SystemClock),
                        Box::new(mneme_store::NoFaults),
                    ),
                )
                .expect("create")
            };
            let base = ws.current_revision().expect("base");
            let payload = mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol(kind),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(label),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]);
            ws.commit(mneme_store::CommitCommand {
                base,
                actor: "cli-test".to_owned(),
                scope: scope.clone(),
                idempotency_key: key.to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
                    revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(1); 16]),
                    predecessor: None,
                    scope: scope.clone(),
                    payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit entity");
            ws.current_revision().expect("rev")
        };

    let _ = commit_entity(&insights, "p1", 0x11, "principle", "stratified-negation");
    let _ = commit_entity(&insights, "p2", 0x12, "principle", "bounded-search");
    let insights_rev = commit_entity(&insights, "sup", 0x13, "suppressed", "bounded-search");
    let bookmarks_rev1 = commit_entity(&bookmarks, "b1", 0x21, "paper", "stratified-negation");
    let bookmarks_rev2 = commit_entity(&bookmarks, "b2", 0x22, "paper", "bounded-search");

    let variable = |name: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let constant = |value: mneme_core::Value| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("constant")),
            ("value", value),
        ])
    };
    let atom = |predicate: &str, terms: Vec<mneme_core::Value>| {
        value_dictionary(vec![
            ("predicate", mneme_core::Value::string(predicate)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let literal = |kind: &str, atom_val: mneme_core::Value| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol(kind)),
            ("atom", atom_val),
        ])
    };
    let bundle = value_dictionary(vec![
        ("id", mneme_core::Value::string("cli-federated")),
        ("version", mneme_core::Value::string("1")),
        ("schema-version", mneme_core::Value::integer(3)),
        (
            "base-predicates",
            value_dictionary(vec![("vault_entity", mneme_core::Value::integer(4))]),
        ),
        (
            "complete-predicates",
            mneme_core::Value::sequence(vec![mneme_core::Value::string("vault_entity")]),
        ),
        (
            "rules",
            mneme_core::Value::sequence(vec![value_dictionary(vec![
                ("id", mneme_core::Value::string("active-bridge")),
                (
                    "head",
                    atom(
                        "bridge",
                        vec![variable("Paper"), variable("Principle"), variable("Label")],
                    ),
                ),
                (
                    "body",
                    mneme_core::Value::sequence(vec![
                        literal(
                            "positive",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("bookmarks")),
                                    variable("Paper"),
                                    constant(mneme_core::Value::symbol("paper")),
                                    variable("Label"),
                                ],
                            ),
                        ),
                        literal(
                            "positive",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("primary")),
                                    variable("Principle"),
                                    constant(mneme_core::Value::symbol("principle")),
                                    variable("Label"),
                                ],
                            ),
                        ),
                        literal(
                            "negative",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("primary")),
                                    constant(
                                        mneme_core::RecordId::from_bytes([0x13; 16]).to_value(),
                                    ),
                                    constant(mneme_core::Value::symbol("suppressed")),
                                    variable("Label"),
                                ],
                            ),
                        ),
                    ]),
                ),
            ])]),
        ),
    ]);
    let rules = temp.path().join("federated-rules.json");
    std::fs::write(
        &rules,
        serde_json::to_string_pretty(&mneme_core::encode_document(&bundle)).expect("rule JSON"),
    )
    .expect("write rules");

    let attach_head = format!("bookmarks={}", bookmarks.display());
    let output = run(&[
        "memory",
        "query",
        insights.to_str().expect("insights path"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rules path"),
        "--relation",
        "bridge",
        "--attach",
        &attach_head,
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let result: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("query JSON");
    assert_eq!(result["status"], "complete");
    assert_eq!(result["exhaustive"], true);
    let vaults = result["vaults"].as_array().expect("vaults");
    assert_eq!(vaults.len(), 2);
    assert_eq!(vaults[0]["alias"], "primary");
    assert_eq!(vaults[0]["servedRevision"], insights_rev.to_hex());
    assert_eq!(vaults[1]["alias"], "bookmarks");
    assert_eq!(vaults[1]["servedRevision"], bookmarks_rev2.to_hex());
    let rows = result["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 1, "{result}");
    assert_eq!(rows[0]["values"][2]["v"], "stratified-negation");
    assert_eq!(
        rows[0]["supports"][0]["vaults"],
        serde_json::json!(["bookmarks", "primary"])
    );

    // Pinned revision determinism: @bookmarks_rev1 serves rev1.
    let attach_pinned = format!(
        "bookmarks={}@{}",
        bookmarks.display(),
        bookmarks_rev1.to_hex()
    );
    let pinned = run(&[
        "memory",
        "query",
        insights.to_str().expect("insights path"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rules path"),
        "--relation",
        "bridge",
        "--attach",
        &attach_pinned,
    ]);
    assert!(pinned.status.success(), "{}", stderr(&pinned));
    let pinned_json: serde_json::Value =
        serde_json::from_str(&stdout(&pinned)).expect("pinned JSON");
    assert_eq!(
        pinned_json["vaults"][1]["servedRevision"],
        bookmarks_rev1.to_hex()
    );
    assert_eq!(pinned_json["rows"].as_array().expect("rows").len(), 1);

    // Neither vault was mutated.
    assert_eq!(
        workspace_revision(insights.to_str().expect("utf8")),
        insights_rev.to_hex()
    );
    assert_eq!(
        workspace_revision(bookmarks.to_str().expect("utf8")),
        bookmarks_rev2.to_hex()
    );

    // Unreadable attached vault is refused.
    let ledger = bookmarks.join("ledger.sqlite3");
    let orig = std::fs::metadata(&ledger).expect("meta").permissions();
    std::fs::set_permissions(&ledger, std::fs::Permissions::from_mode(0o000)).expect("chmod 0000");
    let denied = run(&[
        "memory",
        "query",
        insights.to_str().expect("insights path"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rules path"),
        "--relation",
        "bridge",
        "--attach",
        &attach_head,
    ]);
    std::fs::set_permissions(&ledger, orig).expect("restore");
    assert!(!denied.status.success());
}

#[test]
fn memory_prove_federates_attached_vaults_through_real_engine() {
    let engine = real_engine();
    let temp = tempfile::tempdir().expect("temp");
    let insights = temp.path().join("insights");
    let bookmarks = temp.path().join("bookmarks");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let seed_entity = |root: &std::path::Path, key: &str, id_byte: u8, kind: &str, label: &str| {
        let mut ws = mneme_store::Workspace::create(
            root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
        )
        .expect("create");
        let base = ws.current_revision().expect("base");
        let payload = mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol(kind),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string(label),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]);
        ws.commit(mneme_store::CommitCommand {
            base,
            actor: "cli-test".to_owned(),
            scope: scope.clone(),
            idempotency_key: key.to_owned(),
            records: vec![mneme_store::RecordDraft {
                schema_version: 1,
                kind: mneme_core::RecordKind::Entity,
                record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
                revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(1); 16]),
                predecessor: None,
                scope: scope.clone(),
                payload,
            }],
            source_blobs: Vec::new(),
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .expect("commit");
        ws.current_revision().expect("rev")
    };

    let insights_rev = seed_entity(&insights, "i1", 0x31, "principle", "cross-vault-topic");
    let bookmarks_rev = seed_entity(&bookmarks, "b1", 0x41, "paper", "cross-vault-topic");

    let prolog_var = |name: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let prolog_str = |value: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("string")),
            ("value", mneme_core::Value::string(value)),
        ])
    };
    let prolog_atom = |predicate: &str, terms: Vec<mneme_core::Value>| {
        value_dictionary(vec![
            ("predicate", mneme_core::Value::string(predicate)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let program = value_dictionary(vec![(
        "rules",
        mneme_core::Value::sequence(vec![value_dictionary(vec![
            ("id", mneme_core::Value::string("r1")),
            ("version", mneme_core::Value::string("1")),
            (
                "head",
                prolog_atom(
                    "bridge",
                    vec![
                        prolog_var("Paper"),
                        prolog_var("Principle"),
                        prolog_var("Label"),
                    ],
                ),
            ),
            (
                "body",
                mneme_core::Value::sequence(vec![
                    value_dictionary(vec![
                        ("kind", mneme_core::Value::symbol("positive")),
                        (
                            "atom",
                            prolog_atom(
                                "vault_entity",
                                vec![
                                    prolog_str("bookmarks"),
                                    prolog_var("Paper"),
                                    prolog_str("paper"),
                                    prolog_var("Label"),
                                ],
                            ),
                        ),
                    ]),
                    value_dictionary(vec![
                        ("kind", mneme_core::Value::symbol("positive")),
                        (
                            "atom",
                            prolog_atom(
                                "vault_entity",
                                vec![
                                    prolog_str("primary"),
                                    prolog_var("Principle"),
                                    prolog_str("principle"),
                                    prolog_var("Label"),
                                ],
                            ),
                        ),
                    ]),
                ]),
            ),
        ])]),
    )]);
    let program_path = write_program(
        temp.path(),
        "federated-program.json",
        &mneme_core::encode_document(&program),
    );
    let attach = format!("bookmarks={}", bookmarks.display());
    let output = run_with_engine(
        &[
            "memory",
            "prove",
            insights.to_str().expect("insights"),
            "--scope",
            "project:cedar",
            "--goal",
            "bridge(Paper, Principle, Label)",
            "--mode",
            "enumerate",
            "--rules",
            program_path.to_str().expect("program"),
            "--attach",
            &attach,
        ],
        &engine,
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let document = cli_value(&output);
    let data = cli_field(&document, "data");
    assert_eq!(cli_symbol(cli_field(data, "status")), "complete");
    let vaults = cli_field(data, "vaults").as_sequence().expect("vaults");
    assert_eq!(vaults.len(), 2);
    assert_eq!(cli_field(&vaults[0], "alias").as_string(), Some("primary"));
    assert_eq!(
        cli_record_fields(
            cli_field(&vaults[0], "served-revision"),
            "workspace-revision"
        )[0]
        .as_string(),
        Some(insights_rev.to_hex().as_str())
    );
    assert_eq!(
        cli_field(&vaults[1], "alias").as_string(),
        Some("bookmarks")
    );
    assert_eq!(
        cli_record_fields(
            cli_field(&vaults[1], "served-revision"),
            "workspace-revision"
        )[0]
        .as_string(),
        Some(bookmarks_rev.to_hex().as_str())
    );
    let result = cli_record_fields(cli_field(data, "result"), "prolog-enumerate-result");
    let solutions = result[0].as_sequence().expect("solutions");
    assert_eq!(solutions.len(), 1);
    assert_eq!(
        cli_binding_string(&solutions[0], "Paper"),
        mneme_core::RecordId::from_bytes([0x41; 16])
            .to_hex()
            .as_str()
    );
    assert_eq!(
        cli_binding_string(&solutions[0], "Principle"),
        mneme_core::RecordId::from_bytes([0x31; 16])
            .to_hex()
            .as_str()
    );
    assert_eq!(
        cli_binding_string(&solutions[0], "Label"),
        "cross-vault-topic"
    );
}

#[test]
fn memory_serve_and_iroh_attach_federate_datalog_and_prolog_offline() {
    use std::io::BufRead;

    struct ChildGuard(std::process::Child);
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    let engine = real_engine();
    let temp = tempfile::tempdir().expect("temp");
    let primary = temp.path().join("primary");
    let remote = temp.path().join("remote");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope");

    let commit_entity =
        |root: &std::path::Path, key: &str, id_byte: u8, kind: &str, label: &str| {
            let mut ws = if root.join("ledger.sqlite3").exists() {
                mneme_store::Workspace::open(
                    root,
                    mneme_store::WorkspaceConfig::new(
                        Box::new(mneme_store::SystemClock),
                        Box::new(mneme_store::NoFaults),
                    ),
                )
                .expect("open")
            } else {
                mneme_store::Workspace::create(
                    root,
                    mneme_store::WorkspaceConfig::new(
                        Box::new(mneme_store::SystemClock),
                        Box::new(mneme_store::NoFaults),
                    ),
                )
                .expect("create")
            };
            let base = ws.current_revision().expect("base");
            let payload = mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol(kind),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(label),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]);
            ws.commit(mneme_store::CommitCommand {
                base,
                actor: "cli-test".to_owned(),
                scope: scope.clone(),
                idempotency_key: key.to_owned(),
                records: vec![mneme_store::RecordDraft {
                    schema_version: 1,
                    kind: mneme_core::RecordKind::Entity,
                    record_id: mneme_core::RecordId::from_bytes([id_byte; 16]),
                    revision_id: mneme_core::RevisionId::from_bytes([id_byte.wrapping_add(1); 16]),
                    predecessor: None,
                    scope: scope.clone(),
                    payload,
                }],
                source_blobs: Vec::new(),
                publications: Vec::new(),
                import_candidates: Vec::new(),
                retention: None,
            })
            .expect("commit");
            ws.current_revision().expect("rev")
        };

    let primary_rev = commit_entity(&primary, "p1", 0x11, "principle", "stratified-negation");
    let _ = commit_entity(&primary, "p2", 0x12, "principle", "bounded-search");
    let primary_head = commit_entity(&primary, "sup", 0x13, "suppressed", "bounded-search");
    let _ = primary_rev;
    let remote_rev1 = commit_entity(&remote, "r1", 0x21, "paper", "stratified-negation");
    let remote_rev2 = commit_entity(&remote, "r2", 0x22, "paper", "bounded-search");

    let server_key_hex = "15".repeat(32);
    let allowed_key_hex = "16".repeat(32);
    let denied_key_hex = "17".repeat(32);
    let server_key_path = temp.path().join("server.key");
    let allowed_key_path = temp.path().join("allowed.key");
    let denied_key_path = temp.path().join("denied.key");
    std::fs::write(&server_key_path, &server_key_hex).expect("server key");
    std::fs::write(&allowed_key_path, &allowed_key_hex).expect("allowed key");
    std::fs::write(&denied_key_path, &denied_key_hex).expect("denied key");
    let allowed_id = iroh::SecretKey::from_bytes(&[0x16; 32])
        .public()
        .to_string();

    let mut serve_cmd = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "memory",
            "serve",
            remote.to_str().expect("remote"),
            "--allow-peer",
            &allowed_id,
            "--identity",
            server_key_path.to_str().expect("server key path"),
            "--no-relay",
            "--max-work",
            "100000",
            "--max-rows",
            "10000",
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn serve");
    let stdout_pipe = serve_cmd.stdout.take().expect("stdout");
    let _guard = ChildGuard(serve_cmd);
    let mut reader = std::io::BufReader::new(stdout_pipe);
    let mut ready_line = String::new();
    reader.read_line(&mut ready_line).expect("ready line");
    let ready: serde_json::Value = serde_json::from_str(&ready_line).expect("ready JSON");
    let node_id = ready["nodeId"].as_str().expect("nodeId");
    let peer_addr = ready["addrs"][0].as_str().expect("direct addr");
    let peer_hint = format!("{node_id}={peer_addr}");

    // Build Datalog bridge rule file.
    let variable = |name: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let constant = |value: mneme_core::Value| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("constant")),
            ("value", value),
        ])
    };
    let atom = |predicate: &str, terms: Vec<mneme_core::Value>| {
        value_dictionary(vec![
            ("predicate", mneme_core::Value::string(predicate)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let literal = |kind: &str, atom_val: mneme_core::Value| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol(kind)),
            ("atom", atom_val),
        ])
    };
    let bundle = value_dictionary(vec![
        ("id", mneme_core::Value::string("iroh-federated")),
        ("version", mneme_core::Value::string("1")),
        ("schema-version", mneme_core::Value::integer(3)),
        (
            "base-predicates",
            value_dictionary(vec![("vault_entity", mneme_core::Value::integer(4))]),
        ),
        (
            "complete-predicates",
            mneme_core::Value::sequence(vec![mneme_core::Value::string("vault_entity")]),
        ),
        (
            "rules",
            mneme_core::Value::sequence(vec![value_dictionary(vec![
                ("id", mneme_core::Value::string("active-bridge")),
                (
                    "head",
                    atom(
                        "bridge",
                        vec![variable("Paper"), variable("Principle"), variable("Label")],
                    ),
                ),
                (
                    "body",
                    mneme_core::Value::sequence(vec![
                        literal(
                            "positive",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("bookmarks")),
                                    variable("Paper"),
                                    constant(mneme_core::Value::symbol("paper")),
                                    variable("Label"),
                                ],
                            ),
                        ),
                        literal(
                            "positive",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("primary")),
                                    variable("Principle"),
                                    constant(mneme_core::Value::symbol("principle")),
                                    variable("Label"),
                                ],
                            ),
                        ),
                        literal(
                            "negative",
                            atom(
                                "vault_entity",
                                vec![
                                    constant(mneme_core::Value::string("primary")),
                                    constant(
                                        mneme_core::RecordId::from_bytes([0x13; 16]).to_value(),
                                    ),
                                    constant(mneme_core::Value::symbol("suppressed")),
                                    variable("Label"),
                                ],
                            ),
                        ),
                    ]),
                ),
            ])]),
        ),
    ]);
    let rules = temp.path().join("iroh-rules.json");
    std::fs::write(
        &rules,
        serde_json::to_string_pretty(&mneme_core::encode_document(&bundle)).expect("rule JSON"),
    )
    .expect("write rules");

    // 1. Remote Datalog join over iroh://<node-id> with pinned @remote_rev1.
    let attach_pinned = format!("bookmarks=iroh://{node_id}@{}", remote_rev1.to_hex());
    let output = run(&[
        "memory",
        "query",
        primary.to_str().expect("primary"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rules"),
        "--relation",
        "bridge",
        "--attach",
        &attach_pinned,
        "--peer-addr",
        &peer_hint,
        "--iroh-identity",
        allowed_key_path.to_str().expect("allowed key"),
        "--iroh-no-relay",
        "--max-work",
        "400",
        "--max-result-rows",
        "40",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let result: serde_json::Value = serde_json::from_str(&stdout(&output)).expect("query JSON");
    assert_eq!(result["status"], "complete");
    assert_eq!(result["vaults"][0]["alias"], "primary");
    assert_eq!(result["vaults"][0]["servedRevision"], primary_head.to_hex());
    assert_eq!(result["vaults"][1]["alias"], "bookmarks");
    assert_eq!(result["vaults"][1]["peer"], node_id);
    assert_eq!(result["vaults"][1]["root"], format!("iroh://{node_id}"));
    assert_eq!(result["vaults"][1]["servedRevision"], remote_rev1.to_hex());
    let rows = result["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["values"][2]["v"], "stratified-negation");
    assert_eq!(
        rows[0]["supports"][0]["vaults"],
        serde_json::json!(["bookmarks", "primary"])
    );

    // 2. Unallowlisted peer identity is refused.
    let denied = run(&[
        "memory",
        "query",
        primary.to_str().expect("primary"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rules"),
        "--relation",
        "bridge",
        "--attach",
        &attach_pinned,
        "--peer-addr",
        &peer_hint,
        "--iroh-identity",
        denied_key_path.to_str().expect("denied key"),
        "--iroh-no-relay",
        "--max-work",
        "400",
        "--max-result-rows",
        "40",
    ]);
    assert!(!denied.status.success());

    // 3. Exceeding server max-work ceiling fails closed.
    let over_budget = run(&[
        "memory",
        "query",
        primary.to_str().expect("primary"),
        "--scope",
        "project:cedar",
        "--rules",
        rules.to_str().expect("rules"),
        "--relation",
        "bridge",
        "--attach",
        &attach_pinned,
        "--peer-addr",
        &peer_hint,
        "--iroh-identity",
        allowed_key_path.to_str().expect("allowed key"),
        "--iroh-no-relay",
        "--max-work",
        "200000",
        "--max-result-rows",
        "40",
    ]);
    assert!(!over_budget.status.success());

    // 4. Remote Prolog prove over iroh://<node-id> (head rev2).
    let prolog_var = |name: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("variable")),
            ("name", mneme_core::Value::string(name)),
        ])
    };
    let prolog_str = |value: &str| {
        value_dictionary(vec![
            ("kind", mneme_core::Value::symbol("string")),
            ("value", mneme_core::Value::string(value)),
        ])
    };
    let prolog_atom = |predicate: &str, terms: Vec<mneme_core::Value>| {
        value_dictionary(vec![
            ("predicate", mneme_core::Value::string(predicate)),
            ("terms", mneme_core::Value::sequence(terms)),
        ])
    };
    let program = value_dictionary(vec![(
        "rules",
        mneme_core::Value::sequence(vec![value_dictionary(vec![
            ("id", mneme_core::Value::string("r1")),
            ("version", mneme_core::Value::string("1")),
            (
                "head",
                prolog_atom(
                    "bridge",
                    vec![
                        prolog_var("Paper"),
                        prolog_var("Principle"),
                        prolog_var("Label"),
                    ],
                ),
            ),
            (
                "body",
                mneme_core::Value::sequence(vec![
                    value_dictionary(vec![
                        ("kind", mneme_core::Value::symbol("positive")),
                        (
                            "atom",
                            prolog_atom(
                                "vault_entity",
                                vec![
                                    prolog_str("bookmarks"),
                                    prolog_var("Paper"),
                                    prolog_str("paper"),
                                    prolog_var("Label"),
                                ],
                            ),
                        ),
                    ]),
                    value_dictionary(vec![
                        ("kind", mneme_core::Value::symbol("positive")),
                        (
                            "atom",
                            prolog_atom(
                                "vault_entity",
                                vec![
                                    prolog_str("primary"),
                                    prolog_var("Principle"),
                                    prolog_str("principle"),
                                    prolog_var("Label"),
                                ],
                            ),
                        ),
                    ]),
                ]),
            ),
        ])]),
    )]);
    let program_path = write_program(
        temp.path(),
        "iroh-prolog-program.json",
        &mneme_core::encode_document(&program),
    );
    let attach_head = format!("bookmarks=iroh://{node_id}");
    let prove_out = run_with_engine(
        &[
            "memory",
            "prove",
            primary.to_str().expect("primary"),
            "--scope",
            "project:cedar",
            "--goal",
            "bridge(Paper, Principle, Label)",
            "--mode",
            "enumerate",
            "--rules",
            program_path.to_str().expect("program"),
            "--attach",
            &attach_head,
            "--peer-addr",
            &peer_hint,
            "--iroh-identity",
            allowed_key_path.to_str().expect("allowed key"),
            "--iroh-no-relay",
        ],
        &engine,
    );
    assert!(prove_out.status.success(), "{}", stderr(&prove_out));
    let document = cli_value(&prove_out);
    let data = cli_field(&document, "data");
    assert_eq!(cli_symbol(cli_field(data, "status")), "complete");
    let vaults = cli_field(data, "vaults").as_sequence().expect("vaults");
    assert_eq!(vaults.len(), 2);
    assert_eq!(
        cli_field(&vaults[1], "alias").as_string(),
        Some("bookmarks")
    );
    assert_eq!(cli_field(&vaults[1], "peer").as_string(), Some(node_id));
    assert_eq!(
        cli_record_fields(
            cli_field(&vaults[1], "served-revision"),
            "workspace-revision"
        )[0]
        .as_string(),
        Some(remote_rev2.to_hex().as_str())
    );
    let prolog_res = cli_record_fields(cli_field(data, "result"), "prolog-enumerate-result");
    let solutions = prolog_res[0].as_sequence().expect("solutions");
    assert_eq!(solutions.len(), 2);

    // Neither vault was mutated.
    assert_eq!(
        workspace_revision(primary.to_str().expect("utf8")),
        primary_head.to_hex()
    );
    assert_eq!(
        workspace_revision(remote.to_str().expect("utf8")),
        remote_rev2.to_hex()
    );
}
