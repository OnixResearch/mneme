//! End-to-end tests for `mneme memory discover-relations`.
// Fixture setup failures should point to the operation that failed.
#![allow(clippy::expect_used)]

fn run_mneme(args: &[&str]) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(args)
        .output()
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

#[test]
fn discover_relations_extracts_commits_runs_datalog_and_is_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str]).expect("run mneme binary");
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
            entity_record_with_external_id_json(&EntityFixture {
                id_hex: id_a,
                rev_hex: "aaaa1111111111111111111111111111",
                scope_class: "user",
                scope_local: "bookmarks",
                etype: "bookmark",
                label: "Speculative MoE Serving",
                external_id: None,
                ts: 1,
            }),
            entity_record_with_external_id_json(&EntityFixture {
                id_hex: id_b,
                rev_hex: "bbbb2222222222222222222222222222",
                scope_class: "user",
                scope_local: "bookmarks",
                etype: "bookmark",
                label: "RDMA Sparse MoE Notes",
                external_id: None,
                ts: 2,
            }),
            entity_record_with_external_id_json(&EntityFixture {
                id_hex: id_dgx,
                rev_hex: "cccc3333333333333333333333333333",
                scope_class: "user",
                scope_local: "bookmarks",
                etype: "topic",
                label: "DGX Spark",
                external_id: None,
                ts: 3,
            }),
        ]
    });
    std::fs::write(&cmd_path, serde_json::to_vec(&cmd_doc).expect("json")).expect("write cmd");
    let seeded = run_mneme(&[
        "workspace",
        "commit",
        root_str,
        cmd_path.to_str().expect("cmd path"),
    ])
    .expect("run mneme binary");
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
        ])
        .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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

fn entity_record_with_external_id_json(fixture: &EntityFixture<'_>) -> serde_json::Value {
    assert_eq!(fixture.id_hex.len(), 32, "record ids are 16-byte hex");
    assert_eq!(fixture.rev_hex.len(), 32, "revision ids are 16-byte hex");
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

    let init = run_mneme(&["workspace", "init", root_str]).expect("run mneme binary");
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
        ])
        .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
    assert!(run2.status.success());
    let run2_json: serde_json::Value = serde_json::from_slice(&run2.stdout).expect("run2 json");
    assert_eq!(run2_json["committed"], false);
    assert_eq!(run2_json["newEntities"], 0);
    assert_eq!(run2_json["newRelations"], 0);

    // Tier 2: an entity whose external-id matches `document:<path>` resolves without fallback.
    let status_out = run_mneme(&["workspace", "status", root_str]).expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    fn lock(root: &std::path::Path) -> std::io::Result<Self> {
        set_tree_mode(
            root,
            &TreeModes {
                file: 0o444,
                directory: 0o555,
            },
        )?;
        Ok(Self {
            root: root.to_path_buf(),
        })
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyVaultGuard {
    fn drop(&mut self) {
        if let Err(error) = set_tree_mode(
            &self.root,
            &TreeModes {
                file: 0o644,
                directory: 0o755,
            },
        ) {
            eprintln!(
                "failed to restore fixture permissions at {}: {error}",
                self.root.display()
            );
        }
    }
}

#[cfg(unix)]
struct TreeModes {
    file: u32,
    directory: u32,
}

impl TreeModes {
    fn is_writable(&self) -> bool {
        (self.directory & 0o200) != 0
    }
}

struct TreeEntry {
    path: std::path::PathBuf,
    is_dir: bool,
    len: u64,
}

fn tree_entries(root: &std::path::Path) -> std::io::Result<Vec<TreeEntry>> {
    let mut pending = Vec::with_capacity(64);
    pending.push(root.to_path_buf());
    let mut found = Vec::with_capacity(64);
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir)? {
            record_tree_entry(entry?, &mut pending, &mut found)?;
        }
    }
    Ok(found)
}

fn record_tree_entry(
    entry: std::fs::DirEntry,
    pending: &mut Vec<std::path::PathBuf>,
    found: &mut Vec<TreeEntry>,
) -> std::io::Result<()> {
    let metadata = entry.metadata()?;
    let path = entry.path();
    if metadata.is_dir() {
        pending.push(path.clone());
    }
    found.push(TreeEntry {
        path,
        is_dir: metadata.is_dir(),
        len: metadata.len(),
    });
    Ok(())
}

#[cfg(unix)]
fn set_tree_mode(root: &std::path::Path, modes: &TreeModes) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    // When restoring writable permissions, open directories top-down first.
    if modes.is_writable() {
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(modes.directory))?;
        return set_entries_writable(root, modes);
    }
    set_entries_read_only(root, modes)?;
    std::fs::set_permissions(root, std::fs::Permissions::from_mode(modes.directory))
}

#[cfg(unix)]
fn set_entries_writable(root: &std::path::Path, modes: &TreeModes) -> std::io::Result<()> {
    for entry in tree_entries(root)? {
        set_entry_mode(&entry, modes)?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_entries_read_only(root: &std::path::Path, modes: &TreeModes) -> std::io::Result<()> {
    for entry in tree_entries(root)?.iter().rev() {
        set_entry_mode(entry, modes)?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_entry_mode(entry: &TreeEntry, modes: &TreeModes) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let mode = if entry.is_dir {
        modes.directory
    } else {
        modes.file
    };
    std::fs::set_permissions(&entry.path, std::fs::Permissions::from_mode(mode))
}

fn collect_tree_fingerprint(root: &std::path::Path) -> std::io::Result<Vec<(String, u64)>> {
    let mut out: Vec<(String, u64)> = tree_entries(root)?
        .into_iter()
        .filter(|entry| !entry.is_dir)
        .map(|entry| {
            let rel = entry
                .path
                .strip_prefix(root)
                .map_err(std::io::Error::other)?;
            Ok((rel.to_string_lossy().into_owned(), entry.len))
        })
        .collect::<std::io::Result<_>>()?;
    out.sort_unstable_by(|left, right| left.0.as_str().cmp(right.0.as_str()));
    Ok(out)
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
        let init = run_mneme(&["workspace", "init", root]).expect("run mneme binary");
        assert!(
            init.status.success(),
            "init failed: {}",
            String::from_utf8_lossy(&init.stderr)
        );
    }

    // 2. Seed an entity + document in the attached vault (no :entity-id: on doc).
    let attached_status_0 =
        run_mneme(&["workspace", "status", attached_str]).expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
    assert!(
        import_pri.status.success(),
        "import primary failed: {}",
        String::from_utf8_lossy(&import_pri.stderr)
    );

    // Snapshot attached vault state before locking attached vault strictly read-only (0555/0444).
    let attached_status_before: serde_json::Value = serde_json::from_slice(
        &run_mneme(&["workspace", "status", attached_str])
            .expect("run mneme binary")
            .stdout,
    )
    .expect("attached status before");
    let attached_rev = attached_status_before["revision"]
        .as_str()
        .expect("attached rev")
        .to_owned();
    let attached_tree_before =
        collect_tree_fingerprint(&attached_root).expect("fingerprint attached tree");

    #[cfg(unix)]
    let _ro_guard =
        ReadOnlyVaultGuard::lock(&attached_root).expect("lock attached vault read-only");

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
    ])
    .expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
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
    let snap = run_mneme(&["workspace", "snapshot", primary_str]).expect("run mneme binary");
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
        let rec_out =
            run_mneme(&["workspace", "record", primary_str, rel_id]).expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
    assert!(repeat.status.success());
    let repeat_json: serde_json::Value =
        serde_json::from_slice(&repeat.stdout).expect("repeat json");
    assert_eq!(repeat_json["committed"], false);
    assert_eq!(repeat_json["newCrossVaultRelations"], 0);

    // 7. Attached vault had zero writes and identical status.
    let attached_status_after: serde_json::Value = serde_json::from_slice(
        &run_mneme(&["workspace", "status", attached_str])
            .expect("run mneme binary")
            .stdout,
    )
    .expect("attached status after");
    assert_eq!(attached_status_after, attached_status_before);
    let attached_tree_after =
        collect_tree_fingerprint(&attached_root).expect("fingerprint attached tree");
    assert_eq!(attached_tree_after, attached_tree_before);
}

#[test]
fn workspace_status_reports_mixed_scope_warnings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let root_str = root.to_str().expect("utf8 root");

    let init = run_mneme(&["workspace", "init", root_str]).expect("run mneme binary");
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
    ])
    .expect("run mneme binary");
    assert!(imp1.status.success());

    // Single scope class -> no warnings.
    let status1: serde_json::Value = serde_json::from_slice(
        &run_mneme(&["workspace", "status", root_str])
            .expect("run mneme binary")
            .stdout,
    )
    .expect("status1");
    assert_eq!(status1["mixedScopeWarnings"], serde_json::json!([]));

    // Second doc under same local name (`onix-engineering`) with different scope class (`workspace`)
    // fails closed by default unless `--allow-mixed-scope-class` is passed explicitly.
    let imp2_refused = run_mneme(&[
        "document",
        "import",
        root_str,
        "insights/12-later.adoc",
        "--scope",
        "workspace:onix-engineering",
        "--actor",
        "local-operator",
        "--idempotency-key",
        "imp-2-refused",
    ])
    .expect("run mneme binary");
    assert!(
        !imp2_refused.status.success(),
        "mixed scope class must be refused without --allow-mixed-scope-class"
    );
    let refused_stderr = String::from_utf8_lossy(&imp2_refused.stderr);
    assert!(
        refused_stderr.contains("mixed scope class"),
        "expected mixed scope class refusal, got: {refused_stderr}"
    );

    // Explicit opt-in via `--allow-mixed-scope-class` permits the import and surfaces the warning.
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
        "--allow-mixed-scope-class",
    ])
    .expect("run mneme binary");
    assert!(imp2.status.success());

    let status2: serde_json::Value = serde_json::from_slice(
        &run_mneme(&["workspace", "status", root_str])
            .expect("run mneme binary")
            .stdout,
    )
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
