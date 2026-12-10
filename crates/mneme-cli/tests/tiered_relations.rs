//! End-to-end tests for Tier 1–4 automatic relation discovery (`OnixResearch/mneme#82`).
//!
//! Covers:
//! - Tier 1: `cites_doi`, AsciiDoc `xref:...[]`, and `[[wikilink]]` with exact UTF-8 byte spans.
//! - Tier 2: Datalog closure (`shared_artifact` incl. DOI, `co_author`, `topic_cooccurs`,
//!   bounded transitive `connected`, SHACL-style `relation_violation`, and stratified-negation
//!   `unlinked_entity` gap views).
//! - Tier 3: Neighborhood-pair consolidation (`extends`, `contradicts`, `supports`,
//!   `supersedes`, `implements`, `same_concept`) in both deterministic and model-worker modes,
//!   including verbatim-quote verification and rejection of hallucinated/malformed/out-of-vocab outputs.
//! - Tier 4: Standalone incremental revision-cursor persistence (`--incremental`), skipping
//!   unchanged documents and matching full replay.

#![allow(clippy::expect_used)]

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
}

fn init_vault(root: &std::path::Path) -> String {
    let root_str = root.to_str().expect("utf8 root");
    let init = run_mneme(&["workspace", "init", root_str]).expect("init");
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&init.stdout).expect("init json");
    json["revision"].as_str().expect("rev").to_owned()
}

fn import_note(root: &std::path::Path, rel_path: &str, body: &str, scope: &str, key: &str) {
    let full = root.join("working").join(rel_path);
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).expect("create note parent");
    }
    std::fs::write(&full, body).expect("write note");
    let root_str = root.to_str().expect("utf8 root");
    let out = run_mneme(&[
        "document",
        "import",
        root_str,
        rel_path,
        "--scope",
        scope,
        "--actor",
        "local-operator",
        "--idempotency-key",
        key,
    ])
    .expect("import");
    assert!(
        out.status.success(),
        "import {rel_path} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn entity_record_json(
    id_hex: &str,
    rev_hex: &str,
    scope_class: &str,
    scope_local: &str,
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
            { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": scope_class }, { "t": "string", "v": scope_local }] },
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

fn commit_records(
    root: &std::path::Path,
    scope_class: &str,
    scope_local: &str,
    key: &str,
    records: Vec<serde_json::Value>,
) {
    let root_str = root.to_str().expect("utf8 root");
    let status = run_mneme(&["workspace", "status", root_str]).expect("status");
    assert!(status.status.success());
    let status_json: serde_json::Value =
        serde_json::from_slice(&status.stdout).expect("status json");
    let base_rev = status_json["revision"].as_str().expect("base rev");

    let cmd_path = root.join(format!("{key}.json"));
    let cmd_doc = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_rev,
        "actor": "local-operator",
        "scope": { "class": scope_class, "local": scope_local },
        "idempotencyKey": key,
        "records": records
    });
    std::fs::write(&cmd_path, serde_json::to_vec(&cmd_doc).expect("json")).expect("write cmd");
    let out = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        cmd_path.to_str().expect("cmd path"),
    ])
    .expect("commit");
    assert!(
        out.status.success(),
        "commit {key} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn tier1_extracts_cites_doi_xref_and_wikilink_with_exact_spans() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");
    init_vault(root);

    let note_a_text = "= Alpha Paper Notes\n\nCites https://doi.org/10.1145/358916.361990 and links xref:notes/beta.adoc[Beta Spec] plus [[Beta Spec|beta]] and [[Open Question]].\n";
    let note_b_text = "= Beta Spec\n\nAlso cites https://dx.doi.org/10.1145/358916.361990.\n";
    import_note(
        root,
        "notes/alpha.adoc",
        note_a_text,
        "project:tier1",
        "imp-a",
    );
    import_note(
        root,
        "notes/beta.adoc",
        note_b_text,
        "project:tier1",
        "imp-b",
    );

    let out = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:tier1",
        "--min-cosine",
        "0.5",
        "--run-datalog",
    ])
    .expect("discover");
    assert!(
        out.status.success(),
        "discover failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(json["committed"], true);
    assert_eq!(json["newRelationsByType"]["cites_doi"], 2);
    assert_eq!(json["newRelationsByType"]["xref"], 1);
    assert_eq!(json["newRelationsByType"]["wikilink"], 2);
    // Shared DOI surfaces in Tier 2 shared_artifact!
    assert_eq!(json["datalog"]["sharedArtifactStatus"], "complete");
    assert!(json["datalog"]["sharedArtifactRows"].as_u64().unwrap_or(0) >= 4);

    // Inspect committed relation records directly from workspace to verify exact spans & proposed status.
    let ws = mneme_store::Workspace::open_read_only(root, mneme_store::WorkspaceConfig::default())
        .expect("open ws");
    let snap = ws.snapshot().expect("snapshot");
    let relations: Vec<&mneme_core::RecordEnvelope> = snap
        .records
        .iter()
        .filter(|rec| rec.kind == mneme_core::RecordKind::Relation)
        .collect();
    assert!(relations.len() >= 5);

    let mut checked_xref = false;
    let mut checked_wikilink = false;
    let mut checked_doi = false;
    for rel in relations {
        let rel_type = rel
            .payload
            .get("relation-type")
            .and_then(mneme_core::Value::as_symbol)
            .expect("relation-type")
            .as_str();
        let props = rel
            .payload
            .get("properties")
            .and_then(mneme_core::Value::as_dictionary)
            .expect("properties");
        let status = props
            .get(&mneme_core::Value::symbol("status"))
            .and_then(mneme_core::Value::as_symbol)
            .expect("status")
            .as_str();
        assert_eq!(status, "proposed", "every auto relation must be proposed");

        if matches!(rel_type, "cites_doi" | "xref" | "wikilink") {
            let start: usize = props
                .get(&mneme_core::Value::symbol("span-start"))
                .and_then(mneme_core::Value::as_string)
                .expect("span-start")
                .parse()
                .expect("usize");
            let end: usize = props
                .get(&mneme_core::Value::symbol("span-end"))
                .and_then(mneme_core::Value::as_string)
                .expect("span-end")
                .parse()
                .expect("usize");
            if rel_type == "xref" {
                assert_eq!(&note_a_text[start..end], "xref:notes/beta.adoc[Beta Spec]");
                checked_xref = true;
            } else if rel_type == "wikilink" {
                let slice = &note_a_text[start..end];
                let expected = ["[[Beta Spec|beta]]", "[[Open Question]]"];
                assert!(
                    expected.contains(&slice),
                    "unexpected wikilink slice: {slice:?}"
                );
                checked_wikilink = true;
            } else if rel_type == "cites_doi" {
                let in_a = note_a_text.get(start..end);
                let in_b = note_b_text.get(start..end);
                let matched_doi = in_a == Some("https://doi.org/10.1145/358916.361990")
                    || in_b == Some("https://dx.doi.org/10.1145/358916.361990");
                assert!(matched_doi, "unexpected doi span: a={in_a:?}, b={in_b:?}");
                checked_doi = true;
            }
        }
    }
    assert!(checked_doi);
    assert!(checked_xref);
    assert!(checked_wikilink);
}

#[test]
fn tier2_datalog_closure_topic_cooccurs_connected_violations_and_gaps() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");
    init_vault(root);

    let id_a = "11111111111111111111111111111111";
    let id_b = "22222222222222222222222222222222";
    let id_c = "33333333333333333333333333333333";
    let id_topic = "44444444444444444444444444444444";
    let id_orphan = "55555555555555555555555555555555";

    commit_records(
        root,
        "project",
        "tier2",
        "seed-entities",
        vec![
            entity_record_json(
                id_a,
                "aaaa1111111111111111111111111111",
                "project",
                "tier2",
                "note",
                "Node A",
                1,
            ),
            entity_record_json(
                id_b,
                "aaaa2222222222222222222222222222",
                "project",
                "tier2",
                "note",
                "Node B",
                2,
            ),
            entity_record_json(
                id_c,
                "aaaa3333333333333333333333333333",
                "project",
                "tier2",
                "note",
                "Node C",
                3,
            ),
            entity_record_json(
                id_topic,
                "aaaa4444444444444444444444444444",
                "project",
                "tier2",
                "topic",
                "Incremental IVM",
                4,
            ),
            entity_record_json(
                id_orphan,
                "aaaa5555555555555555555555555555",
                "project",
                "tier2",
                "note",
                "Unfiled Orphan Entry",
                5,
            ),
        ],
    );

    import_note(
        root,
        "node-a.adoc",
        &format!(
            "= Node A\n:entity-id: {id_a}\n\nDiscusses Incremental IVM and links xref:node-b.adoc[Node B].\n"
        ),
        "project:tier2",
        "imp-a",
    );
    import_note(
        root,
        "node-b.adoc",
        &format!(
            "= Node B\n:entity-id: {id_b}\n\nDiscusses Incremental IVM and links xref:node-c.adoc[Node C].\n"
        ),
        "project:tier2",
        "imp-b",
    );
    import_note(
        root,
        "node-c.adoc",
        &format!(
            "= Node C\n:entity-id: {id_c}\n\nTerminal node reached transitively from Node A.\n"
        ),
        "project:tier2",
        "imp-c",
    );

    let out = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:tier2",
        "--min-cosine",
        "0.9",
        "--run-datalog",
    ])
    .expect("discover datalog");
    assert!(
        out.status.success(),
        "discover datalog failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    let dl = &json["datalog"];
    assert_eq!(dl["topicCooccursStatus"], "complete");
    assert!(
        dl["topicCooccursRows"].as_u64().unwrap_or(0) >= 2,
        "A and B share topic 'Incremental IVM': {dl}"
    );
    assert_eq!(dl["connectedStatus"], "complete");
    assert!(
        dl["connectedRows"].as_u64().unwrap_or(0) >= 6,
        "transitive connected closure over A-B-C + topic must derive multi-hop edges: {dl}"
    );
    assert_eq!(dl["violationStatus"], "complete");
    assert_eq!(
        dl["violationRows"].as_u64(),
        Some(0),
        "clean graph must have 0 violations: {dl}"
    );
    assert_eq!(dl["unlinkedEntityStatus"], "complete");
    assert_eq!(
        dl["unlinkedEntityRows"].as_u64(),
        Some(1),
        "stratified negation must surface exactly the 1 isolated orphan entity: {dl}"
    );

    // Now inject conflicting relations (`contradicts` + `supports` on A->B) and verify violation flags fire!
    let conflict_rel = |id: &str, rev: &str, rel_type: &str, ts: i64| {
        serde_json::json!({
            "t": "record",
            "label": { "t": "symbol", "v": "mneme-record" },
            "fields": [
                { "t": "int", "v": "1" },
                { "t": "symbol", "v": "relation" },
                { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": id }] },
                { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": rev }] },
                { "t": "symbol", "v": "none" },
                { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": "project" }, { "t": "string", "v": "tier2" }] },
                { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                    { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": ts.to_string() }] },
                    { "t": "int", "v": ts.to_string() }
                ] },
                { "t": "dictionary", "entries": [
                    { "t": "entry", "key": { "t": "symbol", "v": "relation-type" }, "value": { "t": "symbol", "v": rel_type } },
                    { "t": "entry", "key": { "t": "symbol", "v": "from" }, "value": { "t": "record", "label": { "t": "symbol", "v": "local-ref" }, "fields": [
                        { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": id_a }] },
                        { "t": "symbol", "v": "entity" }
                    ] } },
                    { "t": "entry", "key": { "t": "symbol", "v": "to" }, "value": { "t": "record", "label": { "t": "symbol", "v": "local-ref" }, "fields": [
                        { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": id_b }] },
                        { "t": "symbol", "v": "entity" }
                    ] } },
                    { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": [
                        { "t": "entry", "key": { "t": "symbol", "v": "status" }, "value": { "t": "symbol", "v": "proposed" } }
                    ] } }
                ] }
            ]
        })
    };
    commit_records(
        root,
        "project",
        "tier2",
        "seed-violations",
        vec![
            conflict_rel(
                "66661111111111111111111111111111",
                "bbbb1111111111111111111111111111",
                "contradicts",
                20,
            ),
            conflict_rel(
                "66662222222222222222222222222222",
                "bbbb2222222222222222222222222222",
                "supports",
                21,
            ),
        ],
    );

    let after_violation = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:tier2",
        "--min-cosine",
        "0.9",
        "--run-datalog",
    ])
    .expect("discover datalog violation");
    assert!(after_violation.status.success());
    let after_json: serde_json::Value =
        serde_json::from_slice(&after_violation.stdout).expect("after json");
    assert_eq!(after_json["datalog"]["violationStatus"], "complete");
    assert!(
        after_json["datalog"]["violationRows"].as_u64().unwrap_or(0) >= 1,
        "conflicting contradicts+supports edges must trigger relation_violation: {after_json}"
    );
}

#[test]
fn tier3_neighborhood_pair_consolidation_deterministic_and_model_verified() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("det-vault");
    let root_str = root.to_str().expect("utf8 root");
    init_vault(&root);

    import_note(
        &root,
        "spec-v1.adoc",
        "= Ledger Spec V1\n\nBaseline design for immutable storage with deterministic digests.\n",
        "project:tier3",
        "imp-1",
    );
    import_note(
        &root,
        "spec-v2.adoc",
        "= Ledger Spec V2\n\nThis design extends Ledger Spec V1 with Merkle proofs. It also supersedes Ledger Spec V1 for production storage.\n",
        "project:tier3",
        "imp-2",
    );
    import_note(
        &root,
        "rust-impl.adoc",
        "= Rust Storage Crate\n\nThe crate implements Ledger Spec V1 with SQLite WAL and deterministic digests.\n",
        "project:tier3",
        "imp-3",
    );
    import_note(
        &root,
        "audit.adoc",
        "= Contention Audit\n\nSee xref:spec-v1.adoc[Ledger Spec V1]. Measured tail latency contradicts Ledger Spec V1 under deterministic digests load.\n",
        "project:tier3",
        "imp-4",
    );
    import_note(
        &root,
        "bench.adoc",
        "= Crash Recovery Bench\n\nSee xref:spec-v1.adoc[Ledger Spec V1]. Replay testing supports Ledger Spec V1 deterministic digests durability.\n",
        "project:tier3",
        "imp-5",
    );
    import_note(
        &root,
        "alias.adoc",
        "= Immutable Log Alias\n\nImmutable Log Alias is the same concept as Ledger Spec V1 with deterministic digests.\n",
        "project:tier3",
        "imp-6",
    );

    let det = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:tier3",
        "--min-cosine",
        "0.05",
        "--top-k",
        "10",
        "--consolidate-pairs",
        "--max-pairs",
        "32",
    ])
    .expect("discover tier3 deterministic");
    assert!(
        det.status.success(),
        "tier3 deterministic failed: {}",
        String::from_utf8_lossy(&det.stderr)
    );
    let det_json: serde_json::Value = serde_json::from_slice(&det.stdout).expect("det json");
    assert_eq!(det_json["committed"], true);
    assert_eq!(det_json["consolidation"]["mode"], "deterministic");
    assert_eq!(det_json["consolidation"]["accepted"], false);
    for rel in [
        "extends",
        "contradicts",
        "supports",
        "supersedes",
        "implements",
        "same_concept",
    ] {
        assert!(
            det_json["consolidation"]["proposalsByType"][rel]
                .as_u64()
                .unwrap_or(0)
                >= 1,
            "missing Tier 3 relation {rel}: {det_json}"
        );
    }

    // Model-worker path: verifies verbatim quote pinning + rejects hallucinated quote & out-of-vocab predicate!
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        let model_root = dir.path().join("model-vault");
        let model_root_str = model_root.to_str().expect("model root");
        init_vault(&model_root);

        let quote = "The streaming engine extends Core Protocol V1 with bounded checkpoints.";
        import_note(
            &model_root,
            "core-v1.adoc",
            "= Core Protocol V1\n\nFoundational streaming protocol with bounded checkpoints.\n",
            "project:tier3m",
            "m-imp-1",
        );
        import_note(
            &model_root,
            "stream-v2.adoc",
            &format!("= Streaming Protocol V2\n\n{quote}\n"),
            "project:tier3m",
            "m-imp-2",
        );

        let worker_path = dir.path().join("mock-extractor.sh");
        let payload = serde_json::json!({
            "schema": "mneme.extraction-contract.v1",
            "entities": [],
            "relations": [
                {
                    "item_id": "rel-valid",
                    "subject_handle": "doc_b",
                    "predicate": "extends",
                    "object": "doc_a",
                    "stance": "affirm",
                    "quote": quote
                },
                {
                    "item_id": "rel-hallucinated",
                    "subject_handle": "doc_b",
                    "predicate": "supports",
                    "object": "doc_a",
                    "stance": "affirm",
                    "quote": "This fabricated sentence never existed in either source note."
                },
                {
                    "item_id": "rel-out-of-vocab",
                    "subject_handle": "doc_b",
                    "predicate": "invented_edge",
                    "object": "doc_a",
                    "stance": "affirm",
                    "quote": quote
                }
            ],
            "assertions": [],
            "preferences": [],
            "procedures": []
        });
        let openai_resp = serde_json::json!({
            "model": "mock-tier3-extractor",
            "choices": [{
                "message": {
                    "content": payload.to_string()
                }
            }]
        });
        let script = format!(
            "#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{}'\n",
            openai_resp.to_string().replace('\'', "'\\''")
        );
        std::fs::write(&worker_path, script).expect("write mock worker");
        std::fs::set_permissions(&worker_path, std::fs::Permissions::from_mode(0o755))
            .expect("chmod worker");

        let config_path = dir.path().join("model-config.json");
        let progress_path = dir.path().join("model-progress.json");
        let config_json = serde_json::json!({
            "model": {
                "adapter_id": "mock-adapter",
                "adapter_version": "1",
                "model_id": "mock-tier3-extractor",
                "model_revision": "r1",
                "artifact_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000001",
                "tokenizer_id": "mock-tok",
                "tokenizer_digest": "sha256:0000000000000000000000000000000000000000000000000000000000000002"
            },
            "worker": {
                "executable": worker_path,
                "args": []
            },
            "limits": {
                "max_input_bytes": 65536,
                "max_output_bytes": 65536,
                "max_wall_time_ms": 5000
            },
            "settings": "mneme-extractor-v1"
        });
        std::fs::write(
            &config_path,
            serde_json::to_vec(&config_json).expect("config json"),
        )
        .expect("write config");

        let model_out = run_mneme(&[
            "memory",
            "discover-relations",
            model_root_str,
            "--scope",
            "project:tier3m",
            "--min-cosine",
            "0.05",
            "--consolidate-pairs",
            "--model-config",
            config_path.to_str().expect("cfg"),
            "--model-progress",
            progress_path.to_str().expect("prog"),
        ])
        .expect("discover tier3 model");
        assert!(
            model_out.status.success(),
            "tier3 model failed: {}",
            String::from_utf8_lossy(&model_out.stderr)
        );
        let m_json: serde_json::Value =
            serde_json::from_slice(&model_out.stdout).expect("model json");
        assert_eq!(m_json["consolidation"]["mode"], "model");
        assert_eq!(m_json["consolidation"]["accepted"], false);
        assert_eq!(m_json["consolidation"]["proposals"], 1);
        assert_eq!(m_json["consolidation"]["proposalsByType"]["extends"], 1);
        assert!(m_json["consolidation"]["proposalsByType"]["supports"].is_null());
        let rejections = m_json["consolidation"]["rejections"]
            .as_array()
            .expect("rejections");
        let codes: std::collections::BTreeSet<&str> = rejections
            .iter()
            .filter_map(|r| r["code"].as_str())
            .collect();
        assert!(
            codes.contains("quote_not_found"),
            "hallucinated quote must be rejected: {rejections:?}"
        );
        assert!(
            codes.contains("unknown_relation_vocabulary"),
            "out-of-vocabulary predicate must be rejected: {rejections:?}"
        );
    }
}

#[test]
fn tier4_incremental_cursor_skips_unchanged_and_matches_replay() {
    let dir = tempfile::tempdir().expect("tempdir");
    let inc_root = dir.path().join("inc-vault");
    let full_root = dir.path().join("full-vault");
    let inc_str = inc_root.to_str().expect("inc utf8");
    let full_str = full_root.to_str().expect("full utf8");

    init_vault(&inc_root);
    init_vault(&full_root);

    let note_a = "= Note A\n\nUses https://doi.org/10.1145/358916.361990 for datalog closure.\n";
    let note_b = "= Note B\n\nReferences xref:note-a.adoc[Note A] for datalog closure.\n";
    let note_c = "= Note C\n\nLinks [[Note A]] and https://doi.org/10.1145/358916.361990 for datalog closure.\n";

    // Incremental vault: import A & B -> run 1 -> repeat no-op -> import C -> run 3
    import_note(&inc_root, "note-a.adoc", note_a, "project:inc", "imp-a");
    import_note(&inc_root, "note-b.adoc", note_b, "project:inc", "imp-b");

    let run1 = run_mneme(&[
        "memory",
        "discover-relations",
        inc_str,
        "--scope",
        "project:inc",
        "--min-cosine",
        "0.10",
        "--incremental",
    ])
    .expect("inc run 1");
    assert!(
        run1.status.success(),
        "{}",
        String::from_utf8_lossy(&run1.stderr)
    );
    let r1: serde_json::Value = serde_json::from_slice(&run1.stdout).expect("r1");
    assert_eq!(r1["committed"], true);
    assert_eq!(r1["incremental"]["enabled"], true);
    assert!(r1["incremental"]["previousCursor"].is_null());
    assert_eq!(r1["incremental"]["changedDocuments"], 2);
    assert_eq!(r1["incremental"]["skippedDocuments"], 0);
    assert_eq!(r1["incremental"]["replayedNoop"], false);

    // Repeat run with no changes: must skip all unchanged documents!
    let run2 = run_mneme(&[
        "memory",
        "discover-relations",
        inc_str,
        "--scope",
        "project:inc",
        "--min-cosine",
        "0.10",
        "--incremental",
    ])
    .expect("inc run 2");
    assert!(run2.status.success());
    let r2: serde_json::Value = serde_json::from_slice(&run2.stdout).expect("r2");
    assert_eq!(r2["committed"], false);
    assert_eq!(r2["documentsScanned"], 0);
    assert_eq!(r2["incremental"]["changedDocuments"], 0);
    assert_eq!(r2["incremental"]["skippedDocuments"], 2);
    assert_eq!(r2["incremental"]["replayedNoop"], true);

    // Add note-c -> incremental run must scan ONLY note-c!
    import_note(&inc_root, "note-c.adoc", note_c, "project:inc", "imp-c");
    let run3 = run_mneme(&[
        "memory",
        "discover-relations",
        inc_str,
        "--scope",
        "project:inc",
        "--min-cosine",
        "0.10",
        "--incremental",
    ])
    .expect("inc run 3");
    assert!(run3.status.success());
    let r3: serde_json::Value = serde_json::from_slice(&run3.stdout).expect("r3");
    assert_eq!(r3["committed"], true);
    assert_eq!(r3["documentsScanned"], 1);
    assert_eq!(r3["incremental"]["changedDocuments"], 1);
    assert_eq!(r3["incremental"]["skippedDocuments"], 2);

    // Full replay vault with all 3 notes committed up front: must yield identical relation types/counts!
    import_note(&full_root, "note-a.adoc", note_a, "project:inc", "imp-a");
    import_note(&full_root, "note-b.adoc", note_b, "project:inc", "imp-b");
    import_note(&full_root, "note-c.adoc", note_c, "project:inc", "imp-c");
    let full = run_mneme(&[
        "memory",
        "discover-relations",
        full_str,
        "--scope",
        "project:inc",
        "--min-cosine",
        "0.10",
    ])
    .expect("full run");
    assert!(full.status.success());

    let collect_rel_types = |vault: &std::path::Path| -> std::collections::BTreeMap<String, usize> {
        let ws =
            mneme_store::Workspace::open_read_only(vault, mneme_store::WorkspaceConfig::default())
                .expect("open ws");
        let snap = ws.snapshot().expect("snap");
        let mut counts = std::collections::BTreeMap::new();
        for rec in &snap.records {
            if rec.kind == mneme_core::RecordKind::Relation {
                let rel_type = rec
                    .payload
                    .get("relation-type")
                    .and_then(mneme_core::Value::as_symbol)
                    .expect("rel_type")
                    .as_str()
                    .to_owned();
                *counts.entry(rel_type).or_insert(0) += 1;
            }
        }
        counts
    };
    assert_eq!(collect_rel_types(&inc_root), collect_rel_types(&full_root));
}
