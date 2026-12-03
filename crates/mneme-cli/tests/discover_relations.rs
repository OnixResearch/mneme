//! End-to-end tests for `mneme memory discover-relations`.
// Fixture setup failures should point to the operation that failed.
#![allow(clippy::expect_used)]

fn run_mneme(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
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
    assert_eq!(dry_json["fallbackEntityDocuments"], 0);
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

fn entity_record_with_external_id_json(fixture: &EntityFixture<'_>) -> serde_json::Value {
    let mut prop_entries = Vec::new();
    if let Some(ext) = fixture.external_id {
        prop_entries.push(serde_json::json!({
            "t": "entry",
            "key": { "t": "symbol", "v": "external-id" },
            "value": { "t": "string", "v": ext }
        }));
    }
    serde_json::json!({
        "t": "record",
        "label": { "t": "symbol", "v": "mneme-record" },
        "fields": [
            { "t": "int", "v": "1" },
            { "t": "symbol", "v": "entity" },
            { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": fixture.id_hex }] },
            { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": fixture.rev_hex }] },
            { "t": "symbol", "v": "none" },
            { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": fixture.scope_class }, { "t": "string", "v": fixture.scope_local }] },
            { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": fixture.ts.to_string() }] },
                { "t": "int", "v": fixture.ts.to_string() }
            ] },
            { "t": "dictionary", "entries": [
                { "t": "entry", "key": { "t": "symbol", "v": "entity-type" }, "value": { "t": "symbol", "v": fixture.etype } },
                { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": fixture.label } },
                { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": prop_entries } }
            ] }
        ]
    })
}

#[test]
fn discover_relations_falls_back_for_docs_without_entity_id_and_resolves_external_id() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str]);
    assert!(
        init.status.success(),
        "init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );

    std::fs::create_dir_all(root.join("working")).expect("working dir");
    std::fs::write(
        root.join("working/note-a.adoc"),
        "= Speculative MoE Serving\n:author: Alice (@alice)\n\nSee https://github.com/regymm/pci_eerie and https://arxiv.org/abs/2610.38981 for sparse MoE speculative decoding over RDMA.\n",
    )
    .expect("write note a");
    std::fs::write(
        root.join("working/note-b.adoc"),
        "= RDMA Sparse MoE Notes\n:author: Alice (@alice)\n\nEvaluates https://github.com/regymm/pci_eerie for sparse MoE speculative decoding over RDMA.\n",
    )
    .expect("write note b");

    for (rel_path, key) in [("note-a.adoc", "import-a"), ("note-b.adoc", "import-b")] {
        let out = run_mneme(&[
            "document",
            "import",
            root_str,
            rel_path,
            "--scope",
            "project:notes",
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

    // Dry run without :entity-id: must scan both docs via fallback identity.
    let dry = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:notes",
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
    assert_eq!(dry_json["fallbackEntityDocuments"], 2);
    assert!(dry_json["newRelations"].as_u64().unwrap_or(0) >= 6);

    // Real commit with fallback Document refs + Datalog closure must succeed.
    let run1 = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:notes",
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
    assert_eq!(run1_json["documentsScanned"], 2);
    assert_eq!(run1_json["fallbackEntityDocuments"], 2);
    assert_eq!(run1_json["newRelationsByType"]["links_repo"], 2);
    assert_eq!(run1_json["newRelationsByType"]["cites_arxiv"], 1);
    assert_eq!(run1_json["newRelationsByType"]["authored_by"], 2);
    assert_eq!(run1_json["newRelationsByType"]["lexically_similar"], 1);
    assert_eq!(run1_json["datalog"]["sharedArtifactStatus"], "complete");
    assert!(
        run1_json["datalog"]["sharedArtifactRows"]
            .as_u64()
            .unwrap_or(0)
            >= 4
    );

    // Re-running is idempotent.
    let run2 = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:notes",
        "--min-cosine",
        "0.15",
    ]);
    assert!(run2.status.success());
    let run2_json: serde_json::Value = serde_json::from_slice(&run2.stdout).expect("run2 json");
    assert_eq!(run2_json["committed"], false);
    assert_eq!(run2_json["newEntities"], 0);
    assert_eq!(run2_json["newRelations"], 0);

    // Tier 2: an entity whose external-id matches `document:<path>` resolves without fallback.
    let status_out = run_mneme(&["workspace", "status", root_str]);
    assert!(status_out.status.success());
    let status_json: serde_json::Value =
        serde_json::from_slice(&status_out.stdout).expect("status json");
    let current_rev = status_json["revision"].as_str().expect("rev");

    let cmd_path = root.join("seed-doc-entity.json");
    let cmd_doc = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": current_rev,
        "actor": "local-operator",
        "scope": { "class": "project", "local": "notes" },
        "idempotencyKey": "seed-doc-c-entity",
        "records": [
            entity_record_with_external_id_json(&EntityFixture {
                id_hex: "44444444444444444444444444444444",
                rev_hex: "dddd4444444444444444444444444444",
                scope_class: "project",
                scope_local: "notes",
                etype: "note",
                label: "Note C",
                external_id: Some("document:note-c.adoc"),
                ts: 10,
            }),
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
        "seed failed: {}",
        String::from_utf8_lossy(&seeded.stderr)
    );

    std::fs::write(
        root.join("working/note-c.adoc"),
        "= Note C\n\nMentions https://arxiv.org/abs/2610.38981 as well.\n",
    )
    .expect("write note c");
    let import_c = run_mneme(&[
        "document",
        "import",
        root_str,
        "note-c.adoc",
        "--scope",
        "project:notes",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "import-c",
    ]);
    assert!(import_c.status.success());

    let dry_after = run_mneme(&[
        "memory",
        "discover-relations",
        root_str,
        "--scope",
        "project:notes",
        "--min-cosine",
        "0.15",
        "--dry-run",
    ]);
    assert!(dry_after.status.success());
    let dry_after_json: serde_json::Value =
        serde_json::from_slice(&dry_after.stdout).expect("dry after json");
    assert_eq!(dry_after_json["documentsScanned"], 3);
    assert_eq!(dry_after_json["fallbackEntityDocuments"], 2);
}

#[cfg(unix)]
struct ReadOnlyVaultGuard {
    root: std::path::PathBuf,
}

#[cfg(unix)]
impl ReadOnlyVaultGuard {
    fn lock(root: &std::path::Path) -> Self {
        set_tree_mode(
            root,
            &TreeModes {
                file: 0o444,
                directory: 0o555,
            },
        );
        Self {
            root: root.to_path_buf(),
        }
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyVaultGuard {
    fn drop(&mut self) {
        set_tree_mode(
            &self.root,
            &TreeModes {
                file: 0o644,
                directory: 0o755,
            },
        );
    }
}

#[cfg(unix)]
struct TreeModes {
    file: u32,
    directory: u32,
}

#[cfg(unix)]
fn set_tree_mode(root: &std::path::Path, modes: &TreeModes) {
    use std::os::unix::fs::PermissionsExt as _;

    // When restoring writable permissions, open directories top-down first.
    let is_writable = (modes.directory & 0o200) != 0;
    if is_writable {
        let directory = std::fs::Permissions::from_mode(modes.directory);
        let _ = std::fs::set_permissions(root, directory);
    }
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                set_tree_mode(&path, modes);
            } else {
                let _ =
                    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(modes.file));
            }
        }
    }
    if !is_writable {
        let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(modes.directory));
    }
}

fn collect_tree_fingerprint(root: &std::path::Path) -> Vec<(String, u64)> {
    fn walk(base: &std::path::Path, dir: &std::path::Path, out: &mut Vec<(String, u64)>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .expect("read_dir")
            .flatten()
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let rel = path
                .strip_prefix(base)
                .expect("rel")
                .to_string_lossy()
                .into_owned();
            let meta = entry.metadata().expect("metadata");
            if meta.is_dir() {
                walk(base, &path, out);
            } else {
                out.push((rel, meta.len()));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn discover_relations_attach_read_only_vault_emits_proposed_cross_vault_links() {
    let dir = tempfile::tempdir().expect("tempdir");
    let primary_root = dir.path().join("primary");
    let attached_root = dir.path().join("attached");
    let primary_str = primary_root.to_str().expect("primary utf8");
    let attached_str = attached_root.to_str().expect("attached utf8");

    // 1. Initialize both vaults.
    for root in [primary_str, attached_str] {
        let init = run_mneme(&["workspace", "init", root]);
        assert!(
            init.status.success(),
            "init failed: {}",
            String::from_utf8_lossy(&init.stderr)
        );
    }

    // 2. Seed an entity + document in the attached vault (no :entity-id: on doc).
    let attached_status_0 = run_mneme(&["workspace", "status", attached_str]);
    let attached_rev_0 = serde_json::from_slice::<serde_json::Value>(&attached_status_0.stdout)
        .expect("attached status")["revision"]
        .as_str()
        .expect("rev")
        .to_owned();

    let attached_cmd_path = dir.path().join("seed-attached-entity.json");
    let attached_cmd = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": attached_rev_0,
        "actor": "local-operator",
        "scope": { "class": "user", "local": "bookmarks" },
        "idempotencyKey": "seed-attached-topic",
        "records": [
            entity_record_with_external_id_json(&EntityFixture {
                id_hex: "55555555555555555555555555555555",
                rev_hex: "eeee5555555555555555555555555555",
                scope_class: "user",
                scope_local: "bookmarks",
                etype: "topic",
                label: "Dynamic Datalog",
                external_id: None,
                ts: 1,
            }),
        ]
    });
    std::fs::write(
        &attached_cmd_path,
        serde_json::to_vec(&attached_cmd).expect("json"),
    )
    .expect("write cmd");
    let seed_att = run_mneme(&[
        "workspace",
        "commit",
        attached_str,
        attached_cmd_path.to_str().expect("cmd"),
    ]);
    assert!(
        seed_att.status.success(),
        "seed attached failed: {}",
        String::from_utf8_lossy(&seed_att.stderr)
    );

    std::fs::create_dir_all(attached_root.join("working/papers")).expect("papers dir");
    std::fs::write(
        attached_root.join("working/papers/arxiv-2611.29709.adoc"),
        "= Dynamic Datalog Action Language\n\nReference https://arxiv.org/abs/2611.29709 and https://doi.org/10.1145/358916.361990 with https://github.com/BaaRai/ARTEX covering antichain reinstatement and incremental eg-walker maintenance.\n",
    )
    .expect("write attached doc");
    let import_att = run_mneme(&[
        "document",
        "import",
        attached_str,
        "papers/arxiv-2611.29709.adoc",
        "--scope",
        "user:bookmarks",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "import-attached-paper",
    ]);
    assert!(
        import_att.status.success(),
        "import attached failed: {}",
        String::from_utf8_lossy(&import_att.stderr)
    );

    // 3. Seed a primary document referencing the same arXiv, DOI, GitHub repo, topic, and lexical terms.
    std::fs::create_dir_all(primary_root.join("working/insights")).expect("insights dir");
    std::fs::write(
        primary_root.join("working/insights/bridge.adoc"),
        "= Cross-Vault Reconciliation Bridges\n\nConnects arXiv:2611.29709, doi:10.1145/358916.361990, and github.com/BaaRai/ARTEX for Dynamic Datalog antichain reinstatement and eg-walker maintenance.\n",
    )
    .expect("write primary doc");
    let import_pri = run_mneme(&[
        "document",
        "import",
        primary_str,
        "insights/bridge.adoc",
        "--scope",
        "workspace:onix-engineering",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "import-primary-insight",
    ]);
    assert!(
        import_pri.status.success(),
        "import primary failed: {}",
        String::from_utf8_lossy(&import_pri.stderr)
    );

    // Snapshot attached vault state before locking attached vault strictly read-only (0555/0444).
    let attached_status_before: serde_json::Value =
        serde_json::from_slice(&run_mneme(&["workspace", "status", attached_str]).stdout)
            .expect("attached status before");
    let attached_rev = attached_status_before["revision"]
        .as_str()
        .expect("attached rev")
        .to_owned();
    let attached_tree_before = collect_tree_fingerprint(&attached_root);

    #[cfg(unix)]
    let _ro_guard = ReadOnlyVaultGuard::lock(&attached_root);

    let attach_arg = format!("{attached_str}:user:bookmarks");

    // 4. Dry-run with --attach succeeds on read-only attached vault.
    let dry = run_mneme(&[
        "memory",
        "discover-relations",
        primary_str,
        "--scope",
        "workspace:onix-engineering",
        "--attach",
        &attach_arg,
        "--min-cosine",
        "0.15",
        "--dry-run",
    ]);
    assert!(
        dry.status.success(),
        "attach dry-run failed: {}",
        String::from_utf8_lossy(&dry.stderr)
    );
    let dry_json: serde_json::Value = serde_json::from_slice(&dry.stdout).expect("dry json");
    assert_eq!(dry_json["committed"], false);
    assert_eq!(dry_json["documentsScanned"], 1);
    assert_eq!(dry_json["fallbackEntityDocuments"], 1);
    assert_eq!(dry_json["attachedVaults"][0]["revision"], attached_rev);
    assert_eq!(dry_json["attachedVaults"][0]["documentsScanned"], 1);
    assert_eq!(dry_json["newRelationsByType"]["cross_vault_cites_arxiv"], 1);
    assert_eq!(dry_json["newRelationsByType"]["cross_vault_cites_doi"], 1);
    assert_eq!(dry_json["newRelationsByType"]["cross_vault_links_repo"], 1);
    assert_eq!(dry_json["newRelationsByType"]["cross_vault_mentions"], 1);
    assert_eq!(
        dry_json["newRelationsByType"]["cross_vault_lexically_similar"],
        1
    );

    // 5. Real commit writes strictly Proposed relations to primary vault and ZERO bytes to attached vault.
    let commit = run_mneme(&[
        "memory",
        "discover-relations",
        primary_str,
        "--scope",
        "workspace:onix-engineering",
        "--attach",
        &attach_arg,
        "--min-cosine",
        "0.15",
    ]);
    assert!(
        commit.status.success(),
        "attach commit failed: {}",
        String::from_utf8_lossy(&commit.stderr)
    );
    let commit_json: serde_json::Value =
        serde_json::from_slice(&commit.stdout).expect("commit json");
    assert_eq!(commit_json["committed"], true);
    assert_eq!(commit_json["newCrossVaultRelations"], 5);

    // Inspect committed cross-vault relation records: every one must be `proposed`
    // and tagged with `attached-revision` + `attached-locator`, with zero attached
    // documents or source-revisions duplicated into the primary vault.
    let snap = run_mneme(&["workspace", "snapshot", primary_str]);
    assert!(snap.status.success());
    let snap_json: serde_json::Value = serde_json::from_slice(&snap.stdout).expect("snap json");
    let records = snap_json["records"].as_array().expect("records");
    assert_eq!(
        records
            .iter()
            .filter(|rec| rec["kind"] == "document")
            .count(),
        1,
        "cross-vault attach must not copy attached documents"
    );
    assert_eq!(
        records
            .iter()
            .filter(|rec| rec["kind"] == "source-revision")
            .count(),
        1,
        "cross-vault attach must not duplicate attached source blobs"
    );
    let rel_ids: Vec<String> = records
        .iter()
        .filter(|rec| rec["kind"] == "relation")
        .map(|rec| rec["recordId"].as_str().expect("id").to_owned())
        .collect();
    assert_eq!(rel_ids.len(), 5);
    for rel_id in &rel_ids {
        let rec_out = run_mneme(&["workspace", "record", primary_str, rel_id]);
        assert!(rec_out.status.success());
        let rec_text = String::from_utf8(rec_out.stdout).expect("utf8 record");
        assert!(
            rec_text.contains("\"proposed\""),
            "relation must be strictly proposed: {rec_text}"
        );
        assert!(
            rec_text.contains("\"attached-locator\""),
            "cross-vault relation must carry attached-locator: {rec_text}"
        );
        assert!(
            rec_text.contains("mneme-vault:user:bookmarks:"),
            "cross-vault relation must reference attached vault locator: {rec_text}"
        );
        assert!(
            rec_text.contains(&attached_rev),
            "cross-vault relation must record attached revision: {rec_text}"
        );
    }

    // 6. Second run is idempotent.
    let repeat = run_mneme(&[
        "memory",
        "discover-relations",
        primary_str,
        "--scope",
        "workspace:onix-engineering",
        "--attach",
        &attach_arg,
        "--min-cosine",
        "0.15",
    ]);
    assert!(repeat.status.success());
    let repeat_json: serde_json::Value =
        serde_json::from_slice(&repeat.stdout).expect("repeat json");
    assert_eq!(repeat_json["committed"], false);
    assert_eq!(repeat_json["newCrossVaultRelations"], 0);

    // 7. Attached vault had zero writes and identical status.
    let attached_status_after: serde_json::Value =
        serde_json::from_slice(&run_mneme(&["workspace", "status", attached_str]).stdout)
            .expect("attached status after");
    assert_eq!(attached_status_after, attached_status_before);
    let attached_tree_after = collect_tree_fingerprint(&attached_root);
    assert_eq!(attached_tree_after, attached_tree_before);
}

#[test]
fn workspace_status_reports_mixed_scope_warnings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str]);
    assert!(init.status.success());
    let init_json: serde_json::Value = serde_json::from_slice(&init.stdout).expect("init json");
    assert_eq!(init_json["mixedScopeWarnings"], serde_json::json!([]));

    std::fs::create_dir_all(root.join("working/insights")).expect("insights dir");
    std::fs::write(
        root.join("working/insights/01-early.adoc"),
        "= Early Insight\n\nImported under project scope.\n",
    )
    .expect("write early");
    std::fs::write(
        root.join("working/insights/12-later.adoc"),
        "= Later Insight\n\nImported under workspace scope.\n",
    )
    .expect("write later");

    let imp1 = run_mneme(&[
        "document",
        "import",
        root_str,
        "insights/01-early.adoc",
        "--scope",
        "project:onix-engineering",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "imp-1",
    ]);
    assert!(imp1.status.success());

    // Single scope class -> no warnings.
    let status1: serde_json::Value =
        serde_json::from_slice(&run_mneme(&["workspace", "status", root_str]).stdout)
            .expect("status1");
    assert_eq!(status1["mixedScopeWarnings"], serde_json::json!([]));

    // Second doc under same local name (`onix-engineering`) with different scope class (`workspace`).
    let imp2 = run_mneme(&[
        "document",
        "import",
        root_str,
        "insights/12-later.adoc",
        "--scope",
        "workspace:onix-engineering",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "imp-2",
    ]);
    assert!(imp2.status.success());

    let status2: serde_json::Value =
        serde_json::from_slice(&run_mneme(&["workspace", "status", root_str]).stdout)
            .expect("status2");
    let warnings = status2["mixedScopeWarnings"]
        .as_array()
        .expect("mixedScopeWarnings array");
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["local"], "onix-engineering");
    assert_eq!(
        warnings[0]["classes"],
        serde_json::json!(["project", "workspace"])
    );
    assert_eq!(
        warnings[0]["scopes"],
        serde_json::json!(["project:onix-engineering", "workspace:onix-engineering"])
    );
    assert!(
        warnings[0]["recordCounts"]["project:onix-engineering"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    assert!(
        warnings[0]["recordCounts"]["workspace:onix-engineering"]
            .as_u64()
            .unwrap_or(0)
            > 0
    );
    assert!(
        warnings[0]["message"]
            .as_str()
            .is_some_and(|msg| msg.contains("onix-engineering"))
    );
}
