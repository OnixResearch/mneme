//! End-to-end CLI tests for `mneme document list`, `mneme entity find`, and
//! `mneme record show` backed by the SQLite metadata projection.
#![allow(unknown_lints, no_unwrap)] // fixtures fail at the assertion point, not a production path
#![allow(clippy::expect_used)] // fixtures fail at the assertion point, not a production path

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

struct EntityFixture<'a> {
    id_hex: &'a str,
    rev_hex: &'a str,
    scope_class: &'a str,
    scope_local: &'a str,
    etype: &'a str,
    label: &'a str,
    external_id: Option<&'a str>,
    ts: i64,
}

fn entity_record_json(entity: EntityFixture<'_>) -> serde_json::Value {
    let mut props = Vec::new();
    if let Some(ext) = entity.external_id {
        props.push(serde_json::json!({
            "t": "entry",
            "key": { "t": "symbol", "v": "external-id" },
            "value": { "t": "string", "v": ext }
        }));
    }
    let value = serde_json::json!({
        "t": "record",
        "label": { "t": "symbol", "v": "mneme-record" },
        "fields": [
            { "t": "int", "v": "3" },
            { "t": "symbol", "v": "entity" },
            { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": entity.id_hex }] },
            { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": entity.rev_hex }] },
            { "t": "symbol", "v": "none" },
            { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": entity.scope_class }, { "t": "string", "v": entity.scope_local }] },
            { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": entity.ts.to_string() }] },
                { "t": "int", "v": entity.ts.to_string() }
            ] },
            { "t": "dictionary", "entries": [
                { "t": "entry", "key": { "t": "symbol", "v": "entity-type" }, "value": { "t": "symbol", "v": entity.etype } },
                { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": entity.label } },
                { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": props } }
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
        .expect("entity payload entries");
    assert_eq!(
        entries.len(),
        3,
        "entity payload must carry entity-type, label and properties"
    );
    assert_eq!(
        entries[2]["value"]["entries"].as_array().map(Vec::len),
        Some(if entity.external_id.is_some() { 1 } else { 0 }),
        "properties must carry external-id exactly when the fixture supplies one"
    );
    value
}

#[test]
fn document_list_entity_find_and_record_show_work_end_to_end() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str]);
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let init_json: serde_json::Value = serde_json::from_slice(&init.stdout).expect("init json");
    let base_rev = init_json["revision"].as_str().expect("base rev");

    let e1 = "11111111111111111111111111111111";
    let e2 = "22222222222222222222222222222222";
    let e3 = "33333333333333333333333333333333";

    let cmd1_path = root.join("cmd1.json");
    let cmd1 = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_rev,
        "actor": "tester",
        "scope": { "class": "user", "local": "bookmarks" },
        "idempotencyKey": "seed-entities-1",
        "records": [
            entity_record_json(EntityFixture {
                id_hex: e1,
                rev_hex: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                scope_class: "user",
                scope_local: "bookmarks",
                etype: "bookmark",
                label: "Rust Async",
                external_id: Some("x:1001"),
                ts: 1_000,
            }),
            entity_record_json(EntityFixture {
                id_hex: e2,
                rev_hex: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                scope_class: "user",
                scope_local: "bookmarks",
                etype: "topic",
                label: "Systems",
                external_id: None,
                ts: 2_000,
            }),
        ]
    });
    std::fs::write(&cmd1_path, serde_json::to_vec(&cmd1).expect("json")).expect("write cmd1");
    let c1 = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        cmd1_path.to_str().expect("cmd1 path"),
    ]);
    assert!(
        c1.status.success(),
        "commit 1 failed: {}",
        String::from_utf8_lossy(&c1.stderr)
    );
    let c1_json: serde_json::Value = serde_json::from_slice(&c1.stdout).expect("c1 json");
    let rev1 = c1_json["revision"].as_str().expect("rev1");

    let cmd2_path = root.join("cmd2.json");
    let cmd2 = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": rev1,
        "actor": "tester",
        "scope": { "class": "project", "local": "cedar" },
        "idempotencyKey": "seed-entities-2",
        "records": [
            entity_record_json(EntityFixture {
                id_hex: e3,
                rev_hex: "cccccccccccccccccccccccccccccccc",
                scope_class: "project",
                scope_local: "cedar",
                etype: "bookmark",
                label: "Cedar Spec",
                external_id: Some("x:2002"),
                ts: 3_000,
            }),
        ]
    });
    std::fs::write(&cmd2_path, serde_json::to_vec(&cmd2).expect("json")).expect("write cmd2");
    let c2 = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        cmd2_path.to_str().expect("cmd2 path"),
    ]);
    assert!(
        c2.status.success(),
        "commit 2 failed: {}",
        String::from_utf8_lossy(&c2.stderr)
    );

    // Import two documents in different scopes.
    let doc1_working = root.join("working/notes/alpha.adoc");
    std::fs::create_dir_all(doc1_working.parent().expect("parent")).expect("mkdir");
    std::fs::write(&doc1_working, "= Alpha Note\n\nHello.\n").expect("write doc1");
    let imp1 = run_mneme(&[
        "document",
        "import",
        root_str,
        "notes/alpha.adoc",
        "--scope",
        "user:bookmarks",
        "--actor",
        "tester",
        "--idempotency-key",
        "imp-1",
    ]);
    assert!(
        imp1.status.success(),
        "import 1 failed: {}",
        String::from_utf8_lossy(&imp1.stderr)
    );
    let imp1_json: serde_json::Value = serde_json::from_slice(&imp1.stdout).expect("imp1 json");
    let doc1_id = imp1_json["documentId"].as_str().expect("doc1 id");

    let doc2_working = root.join("working/notes/beta.adoc");
    std::fs::write(&doc2_working, "= Beta Note\n\nWorld.\n").expect("write doc2");
    let imp2 = run_mneme(&[
        "document",
        "import",
        root_str,
        "notes/beta.adoc",
        "--scope",
        "project:cedar",
        "--actor",
        "tester",
        "--idempotency-key",
        "imp-2",
    ]);
    assert!(
        imp2.status.success(),
        "import 2 failed: {}",
        String::from_utf8_lossy(&imp2.stderr)
    );

    // 1. `mneme document list` (all + scoped).
    let list_all = run_mneme(&["document", "list", root_str]);
    assert!(list_all.status.success());
    let list_all_json: serde_json::Value =
        serde_json::from_slice(&list_all.stdout).expect("list all json");
    assert_eq!(
        list_all_json["documents"]
            .as_array()
            .expect("documents array")
            .len(),
        2
    );

    let list_cedar = run_mneme(&["document", "list", root_str, "--scope", "project:cedar"]);
    assert!(list_cedar.status.success());
    let list_cedar_json: serde_json::Value =
        serde_json::from_slice(&list_cedar.stdout).expect("list cedar json");
    let cedar_docs = list_cedar_json["documents"].as_array().expect("cedar docs");
    assert_eq!(cedar_docs.len(), 1);
    assert_eq!(cedar_docs[0]["title"], "Beta Note");
    assert_eq!(cedar_docs[0]["path"], "notes/beta.adoc");
    assert!(cedar_docs[0]["sourceRevisionId"].as_str().is_some());

    // 2. `mneme entity find` by external-id, type, scope, and paging.
    let find_ext = run_mneme(&["entity", "find", root_str, "--external-id", "x:1001"]);
    assert!(find_ext.status.success());
    let find_ext_json: serde_json::Value =
        serde_json::from_slice(&find_ext.stdout).expect("find ext json");
    let ext_entities = find_ext_json["entities"].as_array().expect("entities");
    assert_eq!(ext_entities.len(), 1);
    assert_eq!(ext_entities[0]["recordId"], e1);
    assert_eq!(ext_entities[0]["label"], "Rust Async");
    assert_eq!(ext_entities[0]["externalId"], "x:1001");

    let find_type = run_mneme(&[
        "entity",
        "find",
        root_str,
        "--scope",
        "user:bookmarks",
        "--type",
        "topic",
    ]);
    assert!(find_type.status.success());
    let find_type_json: serde_json::Value =
        serde_json::from_slice(&find_type.stdout).expect("find type json");
    assert_eq!(find_type_json["entities"][0]["recordId"], e2);

    let page1 = run_mneme(&["entity", "find", root_str, "--limit", "2"]);
    assert!(page1.status.success());
    let page1_json: serde_json::Value = serde_json::from_slice(&page1.stdout).expect("page1");
    assert_eq!(page1_json["hasMore"], true);
    let cursor = page1_json["nextAfter"].as_str().expect("nextAfter");
    let page2 = run_mneme(&[
        "entity", "find", root_str, "--limit", "2", "--after", cursor,
    ]);
    assert!(page2.status.success());
    let page2_json: serde_json::Value = serde_json::from_slice(&page2.stdout).expect("page2");
    assert_eq!(page2_json["hasMore"], false);
    assert_eq!(
        page2_json["entities"]
            .as_array()
            .expect("page2 entities")
            .len(),
        1
    );

    // 3. `mneme record show` returns valid tagged JSON and skips unrelated blobs.
    let show_doc = run_mneme(&["record", "show", root_str, doc1_id]);
    assert!(
        show_doc.status.success(),
        "record show doc failed: {}",
        String::from_utf8_lossy(&show_doc.stderr)
    );
    let doc_text = String::from_utf8(show_doc.stdout).expect("utf8 doc json");
    let doc_value = mneme_core::decode_document(&doc_text).expect("decode tagged doc");
    let doc_envelope = mneme_core::validate_record_value(
        &doc_value,
        &mneme_core::SchemaRegistry::production(),
        None,
    )
    .expect("validate doc envelope");
    assert_eq!(doc_envelope.record_id.to_hex(), doc1_id);
    assert_eq!(doc_envelope.kind, mneme_core::RecordKind::Document);

    // Delete e2's blob file to prove `record show e1` does not scan unrelated blobs.
    let e2_id = mneme_core::RecordId::from_hex(e2).expect("e2 id");
    let e2_envelope = mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .expect("open")
    .current_record(e2_id)
    .expect("read e2")
    .expect("e2 present");
    let e2_blob = mneme_store::payload::blob_path(root, e2_envelope.full_digest());
    std::fs::remove_file(&e2_blob).expect("remove e2 blob");

    let show_e1 = run_mneme(&["record", "show", root_str, e1]);
    assert!(
        show_e1.status.success(),
        "record show e1 failed while unrelated blob missing: {}",
        String::from_utf8_lossy(&show_e1.stderr)
    );
    let e1_text = String::from_utf8(show_e1.stdout).expect("utf8 e1");
    let e1_value = mneme_core::decode_document(&e1_text).expect("decode e1");
    let e1_envelope = mneme_core::validate_record_value(
        &e1_value,
        &mneme_core::SchemaRegistry::production(),
        None,
    )
    .expect("validate e1");
    assert_eq!(e1_envelope.record_id.to_hex(), e1);

    let show_missing = run_mneme(&[
        "record",
        "show",
        root_str,
        "99999999999999999999999999999999",
    ]);
    assert!(!show_missing.status.success());
}
