//! End-to-end tests for `mneme memory discover-relations`.
#![allow(clippy::expect_used)]

use std::process::Command;

fn run_mneme(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
        .expect("run mneme binary")
}

fn entity_record_json(
    id_hex: &str,
    rev_hex: &str,
    etype: &str,
    label: &str,
    ts: i64,
) -> serde_json::Value {
    serde_json::json!({
        "t": "record",
        "label": { "t": "symbol", "v": "mneme-record" },
        "fields": [
            { "t": "int", "v": "1" },
            { "t": "symbol", "v": "entity" },
            { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": id_hex }] },
            { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": rev_hex }] },
            { "t": "symbol", "v": "none" },
            { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": "user" }, { "t": "string", "v": "bookmarks" }] },
            { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": ts.to_string() }] },
                { "t": "int", "v": ts.to_string() }
            ] },
            { "t": "dictionary", "entries": [
                { "t": "entry", "key": { "t": "symbol", "v": "entity-type" }, "value": { "t": "symbol", "v": etype } },
                { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": label } },
                { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": [] } }
            ] }
        ]
    })
}

#[test]
fn discover_relations_extracts_commits_runs_datalog_and_is_idempotent() {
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

    let id_a = "11111111111111111111111111111111";
    let id_b = "22222222222222222222222222222222";
    let id_dgx = "33333333333333333333333333333333";

    // Commit two bookmark entities + one canonical topic entity ("DGX Spark")
    let cmd_path = root.join("seed-entities.json");
    let cmd_doc = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_rev,
        "actor": "local-operator",
        "scope": { "class": "user", "local": "bookmarks" },
        "idempotencyKey": "seed-entities",
        "records": [
            entity_record_json(id_a, "aaaa1111111111111111111111111111", "bookmark", "Speculative MoE Serving", 1),
            entity_record_json(id_b, "bbbb2222222222222222222222222222", "bookmark", "RDMA Sparse MoE Notes", 2),
            entity_record_json(id_dgx, "cccc3333333333333333333333333333", "topic", "DGX Spark", 3),
        ]
    });
    std::fs::write(&cmd_path, serde_json::to_vec(&cmd_doc).expect("json")).expect("write cmd");
    let seeded = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        cmd_path.to_str().expect("cmd path"),
    ]);
    assert!(
        seeded.status.success(),
        "seed commit failed: {}",
        String::from_utf8_lossy(&seeded.stderr)
    );

    // Import two AsciiDoc notes under working/ sharing a repo, author, rare terms, and unlinked mention
    std::fs::create_dir_all(root.join("working")).expect("working dir");
    std::fs::write(
        root.join("working/note-a.adoc"),
        format!(
            "= Speculative MoE Serving\n:entity-id: {id_a}\n:author: Alice (@alice)\n\nSee https://github.com/regymm/pci_eerie and https://arxiv.org/abs/2610.38981 for sparse MoE speculative decoding over RDMA.\n"
        ),
    )
    .expect("write note a");

    std::fs::write(
        root.join("working/note-b.adoc"),
        format!(
            "= RDMA Sparse MoE Notes\n:entity-id: {id_b}\n:author: Alice (@alice)\n\nEvaluates https://github.com/regymm/pci_eerie for sparse MoE speculative decoding over RDMA on DGX Spark.\n"
        ),
    )
    .expect("write note b");

    for (rel_path, key) in [("note-a.adoc", "import-a"), ("note-b.adoc", "import-b")] {
        let out = run_mneme(&[
            "document",
            "import",
            root_str,
            rel_path,
            "--scope",
            "user:bookmarks",
            "--actor",
            "local-operator",
            "--idempotency-key",
            key,
        ]);
        assert!(
            out.status.success(),
            "import failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // 1) Dry run discovers relations without committing
    let dry = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "user:bookmarks",
        "--min-cosine",
        "0.15",
        "--dry-run",
    ]);
    assert!(
        dry.status.success(),
        "dry run failed: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_json: serde_json::Value = serde_json::from_slice(&dry.stdout).expect("dry json");
    assert_eq!(dry_json["dryRun"], true);
    assert_eq!(dry_json["committed"], false);
    assert_eq!(dry_json["documentsScanned"], 2);
    assert!(dry_json["newRelations"].as_u64().unwrap_or(0) >= 6);

    // 2) Real run with --run-datalog commits proposed entities/relations and runs closure
    let run1 = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "user:bookmarks",
        "--min-cosine",
        "0.15",
        "--run-datalog",
    ]);
    assert!(
        run1.status.success(),
        "run1 failed: {}",
        String::from_utf8_lossy(&run1.stderr)
    );
    let run1_json: serde_json::Value = serde_json::from_slice(&run1.stdout).expect("run1 json");
    assert_eq!(run1_json["committed"], true);
    assert_eq!(run1_json["newEntities"], 3);
    assert_eq!(run1_json["newRelationsByType"]["links_repo"], 2);
    assert_eq!(run1_json["newRelationsByType"]["cites_arxiv"], 1);
    assert_eq!(run1_json["newRelationsByType"]["authored_by"], 2);
    assert_eq!(run1_json["newRelationsByType"]["mentions"], 1);
    assert_eq!(run1_json["newRelationsByType"]["lexically_similar"], 1);
    assert_eq!(run1_json["datalog"]["sharedArtifactStatus"], "complete");
    assert!(
        run1_json["datalog"]["sharedArtifactRows"]
            .as_u64()
            .unwrap_or(0)
            >= 4
    );
    assert!(run1_json["datalog"]["coAuthorRows"].as_u64().unwrap_or(0) >= 4);

    // 3) Second run must be a 100% idempotent no-op
    let run2 = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "user:bookmarks",
        "--min-cosine",
        "0.15",
    ]);
    assert!(
        run2.status.success(),
        "run2 failed: {}",
        String::from_utf8_lossy(&run2.stderr)
    );
    let run2_json: serde_json::Value = serde_json::from_slice(&run2.stdout).expect("run2 json");
    assert_eq!(run2_json["committed"], false);
    assert_eq!(run2_json["newEntities"], 0);
    assert_eq!(run2_json["newRelations"], 0);
}
