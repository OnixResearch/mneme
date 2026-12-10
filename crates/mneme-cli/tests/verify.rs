//! Subprocess tests for `mneme workspace verify`.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::unwrap_used, clippy::expect_used)] // invalid fixture setup fails the test immediately

fn repository() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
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

fn workspace_command(base: &str) -> serde_json::Value {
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
        "idempotencyKey": "verify-cli-1",
        "records": records,
        "sourceBlobs": [
            { "bytes": source, "mediaType": "text/asciidoc" }
        ],
    })
}

fn init_populated_workspace(root: &std::path::Path) -> (String, String) {
    let root_str = root.to_str().unwrap();
    let init = run(&["workspace", "init", root_str]);
    assert!(init.status.success(), "init stderr: {}", stderr(&init));
    let init_json: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init json");
    let base = init_json["revision"].as_str().unwrap().to_owned();

    let cmd_file = root.parent().unwrap().join("commit.json");
    std::fs::write(
        &cmd_file,
        serde_json::to_string(&workspace_command(&base)).unwrap(),
    )
    .unwrap();
    let commit = run(&["workspace", "commit", root_str, cmd_file.to_str().unwrap()]);
    assert!(
        commit.status.success(),
        "commit stderr: {}",
        stderr(&commit)
    );

    let snap = run(&["workspace", "snapshot", root_str]);
    assert!(snap.status.success(), "snap stderr: {}", stderr(&snap));
    let snap_json: serde_json::Value = serde_json::from_str(&stdout(&snap)).expect("snap json");
    let first = &snap_json["records"][0];
    let digest = first["fullDigest"].as_str().unwrap().to_owned();
    let record_ref = format!(
        "{}@{}",
        first["recordId"].as_str().unwrap(),
        first["revisionId"].as_str().unwrap()
    );
    (digest, record_ref)
}

#[test]
fn workspace_verify_healthy_corrupt_deleted_truncated_and_quick() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("vault");
    let root_str = root.to_str().unwrap();
    let (digest, record_ref) = init_populated_workspace(&root);

    // 1. Healthy workspace passes full and --quick.
    let full = run(&["workspace", "verify", root_str]);
    assert!(full.status.success(), "stderr: {}", stderr(&full));
    let full_json: serde_json::Value = serde_json::from_str(&stdout(&full)).expect("full json");
    assert_eq!(full_json["healthy"], true);
    assert_eq!(full_json["mode"], "full");
    assert!(full_json["blobsChecked"].as_u64().unwrap() > 0);
    assert!(full_json["bytesVerified"].as_u64().unwrap() > 0);
    assert_eq!(full_json["revisionsVerified"], 2);

    let quick = run(&["workspace", "verify", root_str, "--quick"]);
    assert!(quick.status.success(), "stderr: {}", stderr(&quick));
    let quick_json: serde_json::Value = serde_json::from_str(&stdout(&quick)).expect("quick json");
    assert_eq!(quick_json["healthy"], true);
    assert_eq!(quick_json["mode"], "quick");
    assert_eq!(quick_json["bytesVerified"], 0);

    // 2. Corrupting a single byte fails full verify with exact digest, record, and path.
    let blob_path = root
        .join("blobs")
        .join(mneme_core::HashAlgorithm::default().symbol())
        .join(&digest[0..2])
        .join(&digest);
    let original = std::fs::read(&blob_path).expect("read blob");
    let mut corrupted = original.clone();
    corrupted[0] ^= 0xff;
    std::fs::write(&blob_path, &corrupted).expect("write corrupted");

    let bad_full = run(&["workspace", "verify", root_str]);
    assert!(!bad_full.status.success());
    let bad_json: serde_json::Value = serde_json::from_str(&stdout(&bad_full)).expect("bad json");
    assert_eq!(bad_json["healthy"], false);
    let issue = &bad_json["issues"][0];
    assert_eq!(issue["kind"], "digest-mismatch");
    assert_eq!(issue["digest"], digest);
    assert!(issue["path"].as_str().unwrap().contains(&digest));
    assert!(
        issue["records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r.as_str() == Some(record_ref.as_str()))
    );

    // 3. Truncating fails both --quick and full.
    std::fs::write(&blob_path, &original[..original.len() - 1]).expect("truncate");
    let trunc_quick = run(&["workspace", "verify", root_str, "--quick"]);
    assert!(!trunc_quick.status.success());
    let trunc_json: serde_json::Value =
        serde_json::from_str(&stdout(&trunc_quick)).expect("trunc json");
    assert_eq!(trunc_json["issues"][0]["kind"], "size-mismatch");
    assert_eq!(trunc_json["issues"][0]["digest"], digest);

    // 4. Deleting fails both --quick and full.
    std::fs::remove_file(&blob_path).expect("delete");
    let del = run(&["workspace", "verify", root_str]);
    assert!(!del.status.success());
    let del_json: serde_json::Value = serde_json::from_str(&stdout(&del)).expect("del json");
    assert_eq!(del_json["issues"][0]["kind"], "missing-blob");
    assert_eq!(del_json["issues"][0]["digest"], digest);
}

#[test]
fn workspace_verify_audits_bao_tree_outboards_for_large_blake3_blobs() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("vault");
    let root_str = root.to_str().expect("utf8 root path");

    let init = run(&["workspace", "init", root_str]);
    assert!(init.status.success(), "init stderr: {}", stderr(&init));
    let init_json: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init json");
    let base = init_json["revision"]
        .as_str()
        .expect("init revision")
        .to_owned();

    // Large BLAKE3 source (>= 64 KiB) triggers `.obao4` outboard creation.
    let large_bytes: Vec<u8> = (0_u32..(160 * 1024 + 123))
        .map(|i| i.wrapping_mul(29).wrapping_add(i >> 7).to_le_bytes()[0])
        .collect();
    let content_digest = mneme_core::ContentDigest::of_source_bytes(&large_bytes);
    let digest = content_digest.to_hex();
    let retained =
        mneme_core::RetainedSource::new(content_digest, large_bytes.len() as u64, "text/plain")
            .expect("retained");
    let record = mneme_core::RecordEnvelope {
        schema_version: 2,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: mneme_core::RecordId::from_bytes([0x41; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([0x42; 16]),
        predecessor: None,
        scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").expect("scope"),
        recorded: mneme_core::RecordedTime::new(mneme_core::Timestamp::from_nanos(1_000), 0),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("content"),
                mneme_core::SourceContent::Retained(retained.clone()).to_value(),
            ),
            (
                mneme_core::Symbol::from("acquisition"),
                mneme_core::Value::symbol("authored"),
            ),
            (
                mneme_core::Symbol::from("path-hint"),
                mneme_core::Value::string("notes/large.txt"),
            ),
        ]),
    };

    let cmd_file = dir.path().join("commit-large.json");
    std::fs::write(
        &cmd_file,
        serde_json::to_string(&serde_json::json!({
            "format": "mneme.workspace-command",
            "version": 1,
            "baseRevision": base,
            "actor": "cli-author",
            "scope": { "class": "project", "local": "cedar" },
            "idempotencyKey": "verify-bao-1",
            "records": [mneme_core::encode_value(&record.to_value())],
            "sourceBlobs": [
                { "bytes": mneme_core::base64::encode(&large_bytes), "mediaType": "text/plain" }
            ],
        }))
        .expect("serialize commit"),
    )
    .expect("write cmd_file");
    let commit = run(&[
        "workspace",
        "commit",
        root_str,
        cmd_file.to_str().expect("cmd_file path"),
    ]);
    assert!(
        commit.status.success(),
        "commit stderr: {}",
        stderr(&commit)
    );

    let ob_path = root
        .join("blobs")
        .join("blake3")
        .join(&digest[0..2])
        .join(format!("{digest}.obao4"));
    assert!(
        ob_path.exists(),
        "expected outboard at {}",
        ob_path.display()
    );

    let healthy = run(&["workspace", "verify", root_str]);
    assert!(healthy.status.success(), "stderr: {}", stderr(&healthy));
    let healthy_json: serde_json::Value =
        serde_json::from_str(&stdout(&healthy)).expect("healthy json");
    assert_eq!(healthy_json["healthy"], true);
    assert!(
        healthy_json["outboardsChecked"]
            .as_u64()
            .expect("outboardsChecked")
            >= 1
    );

    // Flip 1 byte inside `.obao4`: full verify fails closed with `corrupt-outboard`.
    let orig_ob = std::fs::read(&ob_path).expect("read ob");
    let mut bad_ob = orig_ob.clone();
    bad_ob[0] ^= 0x01;
    std::fs::write(&ob_path, &bad_ob).expect("write bad ob");
    let corrupt = run(&["workspace", "verify", root_str]);
    assert!(!corrupt.status.success());
    let corrupt_json: serde_json::Value =
        serde_json::from_str(&stdout(&corrupt)).expect("corrupt json");
    assert_eq!(corrupt_json["healthy"], false);
    assert_eq!(corrupt_json["issues"][0]["kind"], "corrupt-outboard");
    assert_eq!(corrupt_json["issues"][0]["digest"], digest);
    assert!(
        corrupt_json["issues"][0]["path"]
            .as_str()
            .expect("issue path")
            .ends_with(".obao4")
    );

    // Truncate `.obao4` by 1 byte: `--quick` also fails closed.
    std::fs::write(&ob_path, &orig_ob[..orig_ob.len() - 1]).expect("truncate ob");
    let trunc_quick = run(&["workspace", "verify", root_str, "--quick"]);
    assert!(!trunc_quick.status.success());
    let trunc_json: serde_json::Value =
        serde_json::from_str(&stdout(&trunc_quick)).expect("trunc json");
    assert_eq!(trunc_json["issues"][0]["kind"], "corrupt-outboard");

    // Deterministic rebuild restores exact `.obao4` and healthy verify.
    assert!(mneme_store::rebuild_outboard(&root, retained.digest()).expect("rebuild"));
    assert_eq!(std::fs::read(&ob_path).expect("rebuilt"), orig_ob);
    let restored = run(&["workspace", "verify", root_str]);
    assert!(restored.status.success(), "stderr: {}", stderr(&restored));
}

#[test]
fn workspace_scrub_repairs_projection_drift() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws");
    let root_str = root.to_str().expect("utf8");

    let init = run(&["workspace", "init", root_str]);
    assert!(init.status.success(), "stderr: {}", stderr(&init));

    let note_dir = root.join("working/notes");
    std::fs::create_dir_all(&note_dir).expect("mkdir");
    std::fs::write(
        note_dir.join("scrub-me.adoc"),
        "= Scrub Me\n\nProjected body.\n",
    )
    .expect("write note");
    let imp = run(&[
        "document",
        "import",
        root_str,
        "notes/scrub-me.adoc",
        "--scope",
        "project:scrub",
        "--actor",
        "tester",
        "--idempotency-key",
        "scrub-1",
    ]);
    assert!(imp.status.success(), "stderr: {}", stderr(&imp));

    // Corrupt the derived documents projection table directly while keeping the ledger intact.
    let del = std::process::Command::new("sqlite3")
        .arg(root.join(mneme_store::LEDGER_FILE))
        .arg("DELETE FROM documents;")
        .status()
        .expect("run sqlite3");
    assert!(del.success(), "sqlite3 DELETE FROM documents failed");

    // Read-only verify catches the projection mismatch.
    let broken = run(&["workspace", "verify", "--quick", root_str]);
    assert!(!broken.status.success());
    let broken_json: serde_json::Value =
        serde_json::from_str(&stdout(&broken)).expect("broken json");
    assert_eq!(broken_json["healthy"], false);
    assert_eq!(broken_json["issues"][0]["kind"], "projection-mismatch");

    // `workspace scrub` deterministically repairs the projection from verified blobs.
    let scrub = run(&["workspace", "scrub", root_str]);
    assert!(scrub.status.success(), "stderr: {}", stderr(&scrub));
    let scrub_json: serde_json::Value = serde_json::from_str(&stdout(&scrub)).expect("scrub json");
    assert_eq!(scrub_json["healthy"], true);
    assert_eq!(scrub_json["projectionRepaired"], true);

    // Subsequent verify and document list are healthy and complete.
    let clean = run(&["workspace", "verify", root_str]);
    assert!(clean.status.success(), "stderr: {}", stderr(&clean));
    let list = run(&["document", "list", root_str]);
    assert!(list.status.success(), "stderr: {}", stderr(&list));
    let list_json: serde_json::Value = serde_json::from_str(&stdout(&list)).expect("list json");
    assert_eq!(list_json["documents"].as_array().map(Vec::len), Some(1));
}
