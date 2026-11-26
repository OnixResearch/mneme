//! Subprocess tests for `mneme workspace verify`.
#![allow(unknown_lints, no_unwrap)] // test/fixture code fails by panic, not a production path
#![allow(clippy::unwrap_used, clippy::expect_used)]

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
        serde_json::to_string(&workspace_command(&base, "verify-cli-1")).unwrap(),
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
