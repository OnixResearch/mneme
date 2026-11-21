//! Subprocess tests for the portable backup CLI commands.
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

fn seed(root: &std::path::Path, command_path: &std::path::Path) {
    let root_text = root.to_str().expect("utf8");
    let init = run(&["workspace", "init", root_text]);
    assert!(init.status.success(), "{}", stderr(&init));
    let initialized: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init JSON");
    let genesis = initialized["revision"]
        .as_str()
        .expect("revision")
        .to_owned();
    std::fs::write(
        command_path,
        serde_json::to_string_pretty(&workspace_command(&genesis, "backup-seed"))
            .expect("command JSON"),
    )
    .expect("write command");
    let committed = run(&[
        "workspace",
        "commit",
        root_text,
        command_path.to_str().expect("utf8"),
    ]);
    assert!(committed.status.success(), "{}", stderr(&committed));
}

fn save(root: &std::path::Path, archive: &std::path::Path) {
    let backup = run(&[
        "workspace",
        "backup",
        root.to_str().expect("utf8"),
        "--scope",
        "project:cedar",
        "--out",
        archive.to_str().expect("utf8"),
    ]);
    assert!(backup.status.success(), "{}", stderr(&backup));
    let report: serde_json::Value = serde_json::from_str(&stdout(&backup)).expect("backup JSON");
    assert_eq!(report["scope"], "project:cedar");
    assert_eq!(report["records"], 5);
    assert_eq!(report["revisions"], 5);
    assert_eq!(report["blobs"], 1);
    assert_eq!(report["omissions"].as_array().expect("omissions").len(), 0);
    assert!(archive.is_file());
}

fn restore_to(restored: &std::path::Path, archive: &std::path::Path) -> std::process::Output {
    run(&[
        "workspace",
        "restore-backup",
        restored.to_str().expect("utf8"),
        "--archive",
        archive.to_str().expect("utf8"),
    ])
}

fn check_restored(restored: &std::path::Path, restore: &std::process::Output) {
    assert!(restore.status.success(), "{}", stderr(restore));
    let restored_report: serde_json::Value =
        serde_json::from_str(&stdout(restore)).expect("restore JSON");
    assert_eq!(restored_report["scope"], "project:cedar");
    assert_eq!(restored_report["records"], 5);
    assert_eq!(restored_report["revisions"], 5);
    assert_eq!(restored_report["blobs"], 1);
    assert_eq!(restored_report["rewrittenPredecessors"], 0);
    assert_eq!(
        restored_report["publications"][0]["state"],
        "published",
        "{}",
        stderr(restore)
    );
    assert_eq!(
        std::fs::read(restored.join("working/project.adoc")).expect("published note"),
        mneme_core::fixtures::SOURCE_TEXT.as_bytes()
    );
    let snapshot = run(&["workspace", "snapshot", restored.to_str().expect("utf8")]);
    assert!(snapshot.status.success(), "{}", stderr(&snapshot));
    let snapshot: serde_json::Value =
        serde_json::from_str(&stdout(&snapshot)).expect("snapshot JSON");
    assert_eq!(snapshot["records"].as_array().expect("records").len(), 5);
}

#[test]
fn roundtrip_preserves_the_scope_and_refuses_to_replace_it() {
    let temp = tempfile::tempdir().expect("temp");
    let root = temp.path().join("source");
    let restored = temp.path().join("restored");
    let archive = temp.path().join("vault.mneme-backup");
    seed(&root, &temp.path().join("command.json"));
    save(&root, &archive);
    let restore = restore_to(&restored, &archive);
    check_restored(&restored, &restore);
    let occupied = restore_to(&restored, &archive);
    assert!(
        !occupied.status.success(),
        "restore must not replace an existing destination"
    );
    assert!(
        stderr(&occupied).contains("already exists"),
        "{}",
        stderr(&occupied)
    );
    assert_eq!(
        std::fs::read_to_string(restored.join("working/project.adoc")).expect("kept note"),
        mneme_core::fixtures::SOURCE_TEXT
    );
}
