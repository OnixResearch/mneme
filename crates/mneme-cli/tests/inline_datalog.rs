//! End-to-end CLI tests for inline `[mneme-query]` Datalog blocks in `mneme document preview`.
#![allow(clippy::expect_used)] // fixtures fail at the assertion point, not a production path

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
}

struct EntityRecord<'a> {
    id_hex: &'a str,
    rev_hex: &'a str,
    etype: &'a str,
    label: &'a str,
}

fn entity_record_json(record: EntityRecord<'_>, ts: i64) -> serde_json::Value {
    serde_json::json!({
        "t": "record",
        "label": { "t": "symbol", "v": "mneme-record" },
        "fields": [
            { "t": "int", "v": "1" },
            { "t": "symbol", "v": "entity" },
            { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": record.id_hex }] },
            { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": record.rev_hex }] },
            { "t": "symbol", "v": "none" },
            { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": "user" }, { "t": "string", "v": "default" }] },
            { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": ts.to_string() }] },
                { "t": "int", "v": ts.to_string() }
            ] },
            { "t": "dictionary", "entries": [
                { "t": "entry", "key": { "t": "symbol", "v": "entity-type" }, "value": { "t": "symbol", "v": record.etype } },
                { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": record.label } },
                { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": [] } }
            ] }
        ]
    })
}

struct RelationRecord<'a> {
    id_hex: &'a str,
    rev_hex: &'a str,
    rel_type: &'a str,
    from_hex: &'a str,
    to_hex: &'a str,
}

fn relation_record_json(record: RelationRecord<'_>, ts: i64) -> serde_json::Value {
    let ref_val = |target: &str| {
        serde_json::json!({
            "t": "record",
            "label": { "t": "symbol", "v": "local-ref" },
            "fields": [
                { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": target }] },
                { "t": "symbol", "v": "entity" }
            ]
        })
    };
    let value = serde_json::json!({
        "t": "record",
        "label": { "t": "symbol", "v": "mneme-record" },
        "fields": [
            { "t": "int", "v": "1" },
            { "t": "symbol", "v": "relation" },
            { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": record.id_hex }] },
            { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": record.rev_hex }] },
            { "t": "symbol", "v": "none" },
            { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": "user" }, { "t": "string", "v": "default" }] },
            { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": ts.to_string() }] },
                { "t": "int", "v": ts.to_string() }
            ] },
            { "t": "dictionary", "entries": [
                { "t": "entry", "key": { "t": "symbol", "v": "relation-type" }, "value": { "t": "symbol", "v": record.rel_type } },
                { "t": "entry", "key": { "t": "symbol", "v": "from" }, "value": ref_val(record.from_hex) },
                { "t": "entry", "key": { "t": "symbol", "v": "to" }, "value": ref_val(record.to_hex) },
                { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": [] } }
            ] }
        ]
    });
    assert_eq!(
        value["fields"].as_array().map(Vec::len),
        Some(8),
        "mneme-record envelope must have eight envelope slots"
    );
    let entries = value["fields"][7]["entries"]
        .as_array()
        .expect("relation payload entries");
    assert_eq!(
        entries.len(),
        4,
        "relation payload must carry relation-type, from, to and properties"
    );
    assert_eq!(
        entries[0]["value"]["v"], record.rel_type,
        "relation-type entry must preserve the fixture relation type"
    );
    value
}

#[test]
fn document_preview_evaluates_inline_datalog_with_revision_pinning_and_bounds()
-> std::io::Result<()> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str])?;
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let init_json: serde_json::Value = serde_json::from_slice(&init.stdout).expect("init json");
    let base_rev = init_json["revision"].as_str().expect("base rev");

    let id_a = "11111111111111111111111111111111";
    let id_b = "22222222222222222222222222222222";
    let id_repo = "33333333333333333333333333333333";
    let id_rel_a = "44444444444444444444444444444444";
    let id_rel_b = "55555555555555555555555555555555";

    let records_path = root.join("records1.json");
    std::fs::write(
        &records_path,
        serde_json::to_vec(&serde_json::json!({
            "format": "mneme.workspace-command",
            "version": 1,
            "baseRevision": base_rev,
            "actor": "local-operator",
            "scope": { "class": "user", "local": "default" },
            "idempotencyKey": "seed-1",
            "records": [
                entity_record_json(
                    EntityRecord {
                        id_hex: id_a,
                        rev_hex: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                        etype: "note",
                        label: "Alpha Note",
                    },
                    100,
                ),
                entity_record_json(
                    EntityRecord {
                        id_hex: id_b,
                        rev_hex: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                        etype: "note",
                        label: "Beta Note",
                    },
                    101,
                ),
                entity_record_json(
                    EntityRecord {
                        id_hex: id_repo,
                        rev_hex: "cccccccccccccccccccccccccccccccc",
                        etype: "repo",
                        label: "mneme-core",
                    },
                    102,
                ),
                relation_record_json(
                    RelationRecord {
                        id_hex: id_rel_a,
                        rev_hex: "dddddddddddddddddddddddddddddddd",
                        rel_type: "links_repo",
                        from_hex: id_a,
                        to_hex: id_repo,
                    },
                    103,
                ),
            ]
        }))
        .expect("serialize"),
    )
    .expect("write records");

    let commit1 = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        records_path.to_str().expect("path"),
    ])?;
    assert!(
        commit1.status.success(),
        "commit1 failed: {}",
        String::from_utf8_lossy(&commit1.stderr)
    );

    std::fs::create_dir_all(root.join("working")).expect("working dir");
    let note_path = root.join("working/moc.adoc");
    std::fs::write(
        &note_path,
        "= MOC\n\n[mneme-query, relation=proposed_links, limit=25]\n\n[mneme-query, relation=proposed_links, work=1]\n\nAfter.\n",
    )
    .expect("write moc.adoc");

    let import = run_mneme(&[
        "document",
        "import",
        "--scope",
        "user:default",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "import-moc",
        root_str,
        "moc.adoc",
    ])?;
    assert!(
        import.status.success(),
        "import failed: {}",
        String::from_utf8_lossy(&import.stderr)
    );
    let import_json: serde_json::Value =
        serde_json::from_slice(&import.stdout).expect("import json");
    let doc_id = import_json["documentId"].as_str().expect("doc id");
    let rev1 = import_json["workspaceRevision"]
        .as_str()
        .expect("rev1")
        .to_owned();

    // Commit a second relation in a newer revision.
    let records2_path = root.join("records2.json");
    std::fs::write(
        &records2_path,
        serde_json::to_vec(&serde_json::json!({
            "format": "mneme.workspace-command",
            "version": 1,
            "baseRevision": rev1,
            "actor": "local-operator",
            "scope": { "class": "user", "local": "default" },
            "idempotencyKey": "seed-2",
            "records": [
                relation_record_json(
                    RelationRecord {
                        id_hex: id_rel_b,
                        rev_hex: "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee",
                        rel_type: "links_repo",
                        from_hex: id_b,
                        to_hex: id_repo,
                    },
                    104,
                ),
            ]
        }))
        .expect("serialize"),
    )
    .expect("write records2");
    let commit2 = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        records2_path.to_str().expect("path"),
    ])?;
    assert!(
        commit2.status.success(),
        "commit2 failed: {}",
        String::from_utf8_lossy(&commit2.stderr)
    );
    let commit2_json: serde_json::Value =
        serde_json::from_slice(&commit2.stdout).expect("commit2 json");
    let rev2 = commit2_json["revision"].as_str().expect("rev2");

    // Preview at rev1: sees Alpha Note, does NOT see Beta Note, and surfaces non-fatal budget diagnostic.
    let prev1 = run_mneme(&["document", "preview", root_str, doc_id, "--revision", &rev1])?;
    assert!(
        prev1.status.success(),
        "preview1 failed: {}",
        String::from_utf8_lossy(&prev1.stderr)
    );
    let prev1_json: serde_json::Value = serde_json::from_slice(&prev1.stdout).expect("prev1 json");
    let html1 = prev1_json["html"].as_str().expect("html1");
    assert!(html1.contains("Alpha Note"), "{html1}");
    assert!(!html1.contains("Beta Note"), "{html1}");
    assert!(html1.contains("mneme-query-diagnostic"), "{html1}");
    assert!(html1.contains("After."), "{html1}");

    // Preview at head (rev2): sees Beta Note too, and workspace revision stays at rev2 (read-only).
    let prev2 = run_mneme(&["document", "preview", root_str, doc_id])?;
    assert!(
        prev2.status.success(),
        "preview2 failed: {}",
        String::from_utf8_lossy(&prev2.stderr)
    );
    let prev2_json: serde_json::Value = serde_json::from_slice(&prev2.stdout).expect("prev2 json");
    let html2 = prev2_json["html"].as_str().expect("html2");
    assert!(html2.contains("Alpha Note"), "{html2}");
    assert!(html2.contains("Beta Note"), "{html2}");
    assert_eq!(prev2_json["workspaceRevision"].as_str(), Some(rev2));
    Ok(())
}

#[test]
fn document_preview_renders_code_analysis_standing_bundle() -> std::io::Result<()> {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str])?;
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let init_json: serde_json::Value = serde_json::from_slice(&init.stdout).expect("init json");
    let base_rev = init_json["revision"].as_str().expect("base rev");

    let id_api = "61111111111111111111111111111111";
    let id_mod_a = "62222222222222222222222222222222";
    let id_mod_b = "63333333333333333333333333333333";
    let id_dep_ab = "64444444444444444444444444444444";
    let id_dep_ba = "65555555555555555555555555555555";
    let id_export = "66666666666666666666666666666666";

    let records_path = root.join("code_records.json");
    std::fs::write(
        &records_path,
        serde_json::to_vec(&serde_json::json!({
            "format": "mneme.workspace-command",
            "version": 1,
            "baseRevision": base_rev,
            "actor": "local-operator",
            "scope": { "class": "user", "local": "default" },
            "idempotencyKey": "code-bundle-seed",
            "records": [
                entity_record_json(
                    EntityRecord {
                        id_hex: id_api,
                        rev_hex: "a1111111111111111111111111111111",
                        etype: "fn",
                        label: "public_handler",
                    },
                    100,
                ),
                entity_record_json(
                    EntityRecord {
                        id_hex: id_mod_a,
                        rev_hex: "a2222222222222222222222222222222",
                        etype: "module",
                        label: "crate::alpha",
                    },
                    101,
                ),
                entity_record_json(
                    EntityRecord {
                        id_hex: id_mod_b,
                        rev_hex: "a3333333333333333333333333333333",
                        etype: "module",
                        label: "crate::beta",
                    },
                    102,
                ),
                relation_record_json(
                    RelationRecord {
                        id_hex: id_export,
                        rev_hex: "a6666666666666666666666666666666",
                        rel_type: "exports",
                        from_hex: id_mod_a,
                        to_hex: id_api,
                    },
                    102,
                ),
                relation_record_json(
                    RelationRecord {
                        id_hex: id_dep_ab,
                        rev_hex: "a4444444444444444444444444444444",
                        rel_type: "imports",
                        from_hex: id_mod_a,
                        to_hex: id_mod_b,
                    },
                    103,
                ),
                relation_record_json(
                    RelationRecord {
                        id_hex: id_dep_ba,
                        rev_hex: "a5555555555555555555555555555555",
                        rel_type: "imports",
                        from_hex: id_mod_b,
                        to_hex: id_mod_a,
                    },
                    104,
                ),
            ]
        }))
        .expect("serialize"),
    )
    .expect("write records");
    let commit = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        records_path.to_str().expect("path"),
    ])?;
    assert!(
        commit.status.success(),
        "commit failed: {}",
        String::from_utf8_lossy(&commit.stderr)
    );

    std::fs::create_dir_all(root.join("working")).expect("working dir");
    std::fs::write(
        root.join("working/code_report.adoc"),
        "= Code Report\n\n[mneme-query, bundle=code-analysis, relation=untested_public_api, limit=25]\n\n[mneme-query, bundle=code-analysis, relation=dependency_cycle, limit=25]\n",
    )
    .expect("write code_report.adoc");
    let import = run_mneme(&[
        "document",
        "import",
        "--scope",
        "user:default",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "import-code-report",
        root_str,
        "code_report.adoc",
    ])?;
    assert!(
        import.status.success(),
        "import failed: {}",
        String::from_utf8_lossy(&import.stderr)
    );
    let import_json: serde_json::Value =
        serde_json::from_slice(&import.stdout).expect("import json");
    let doc_id = import_json["documentId"].as_str().expect("doc id");

    let preview = run_mneme(&["document", "preview", root_str, doc_id])?;
    assert!(
        preview.status.success(),
        "preview failed: {}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let preview_json: serde_json::Value =
        serde_json::from_slice(&preview.stdout).expect("preview json");
    let html = preview_json["html"].as_str().expect("html");
    assert!(html.contains("public_handler"), "{html}");
    assert!(html.contains("crate::alpha"), "{html}");
    assert!(html.contains("crate::beta"), "{html}");
    Ok(())
}
