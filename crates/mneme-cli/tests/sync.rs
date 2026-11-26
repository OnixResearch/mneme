//! Subprocess tests for `mneme sync` and end-to-end `mneme workspace verify`.
#![allow(unknown_lints, no_unwrap, assertion_density)] // test/fixture code fails by panic, not a production path
#![allow(clippy::unwrap_used, clippy::expect_used)] // test/fixture code fails by panic, not a production path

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

fn init_populated_workspace(root: &std::path::Path) {
    let root_str = root.to_str().unwrap();
    let init = run(&["workspace", "init", root_str]);
    assert!(init.status.success(), "init stderr: {}", stderr(&init));
    let init_json: serde_json::Value = serde_json::from_str(&stdout(&init)).expect("init json");
    let base = init_json["revision"].as_str().unwrap().to_owned();

    let cmd_file = root.parent().unwrap().join("commit.json");
    std::fs::write(
        &cmd_file,
        serde_json::to_string(&workspace_command(&base, "sync-cli-1")).unwrap(),
    )
    .unwrap();
    let commit = run(&["workspace", "commit", root_str, cmd_file.to_str().unwrap()]);
    assert!(
        commit.status.success(),
        "commit stderr: {}",
        stderr(&commit)
    );
}

#[test]
fn cli_sync_peer_management_serve_pull_repull_and_verify() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    let dest = dir.path().join("dest");
    let ready_file = dir.path().join("serve-ready.json");
    let source_str = source.to_str().unwrap();
    let dest_str = dest.to_str().unwrap();

    init_populated_workspace(&source);

    // 1. Initialize identities on both peers.
    let id_a = run(&["sync", "identity", source_str]);
    assert!(id_a.status.success(), "id_a stderr: {}", stderr(&id_a));
    let id_a_json: serde_json::Value = serde_json::from_str(&stdout(&id_a)).unwrap();
    let node_a = id_a_json["nodeId"].as_str().unwrap().to_owned();

    let id_b = run(&["sync", "identity", dest_str]);
    assert!(id_b.status.success(), "id_b stderr: {}", stderr(&id_b));
    let id_b_json: serde_json::Value = serde_json::from_str(&stdout(&id_b)).unwrap();
    let node_b = id_b_json["nodeId"].as_str().unwrap().to_owned();

    // 2. Deny-by-default: pulling before allowlisting peer A is refused.
    let denied = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ]);
    assert!(!denied.status.success());

    // 3. Mutual allowlist registration.
    let allow_b_on_a = run(&[
        "sync",
        "peer",
        "allow",
        source_str,
        "--peer",
        &node_b,
        "--label",
        "dest",
        "--scope",
        "project:cedar",
    ]);
    assert!(
        allow_b_on_a.status.success(),
        "allow b stderr: {}",
        stderr(&allow_b_on_a)
    );
    let allow_a_on_b = run(&[
        "sync",
        "peer",
        "allow",
        dest_str,
        "--peer",
        &node_a,
        "--label",
        "source",
        "--scope",
        "project:cedar",
    ]);
    assert!(
        allow_a_on_b.status.success(),
        "allow a stderr: {}",
        stderr(&allow_a_on_b)
    );

    let list_a = run(&["sync", "peer", "list", source_str]);
    assert!(list_a.status.success());
    let list_a_json: serde_json::Value = serde_json::from_str(&stdout(&list_a)).unwrap();
    assert_eq!(list_a_json["peers"][0]["nodeId"], node_b);

    // 4. Spawn `mneme sync serve` on source workspace.
    let mut serve = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            source_str,
            "--scope",
            "project:cedar",
            "--discovery",
            "offline",
            "--max-seconds",
            "15",
            "--ready-file",
            ready_file.to_str().unwrap(),
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sync serve");

    let mut ready_json: Option<serde_json::Value> = None;
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&ready_file)
            && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text)
        {
            ready_json = Some(parsed);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let ready = ready_json.expect("serve ready file written");
    let peer_addr = ready["addrs"]
        .as_array()
        .unwrap()
        .first()
        .expect("at least one bound addr")
        .as_str()
        .unwrap()
        .to_owned();

    // 5. Pull from source -> restores destination and runs verify_workspace.
    let pull_1 = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--peer-addr",
        &peer_addr,
        "--discovery",
        "offline",
    ]);
    assert!(
        pull_1.status.success(),
        "pull_1 stderr: {}",
        stderr(&pull_1)
    );
    let pull_1_json: serde_json::Value = serde_json::from_str(&stdout(&pull_1)).unwrap();
    assert_eq!(pull_1_json["disposition"], "restored");
    assert_eq!(pull_1_json["verifyHealthy"], true);

    // 6. Verify destination via `mneme workspace verify`.
    let verify = run(&["workspace", "verify", dest_str]);
    assert!(
        verify.status.success(),
        "verify stderr: {}",
        stderr(&verify)
    );
    let verify_json: serde_json::Value = serde_json::from_str(&stdout(&verify)).unwrap();
    assert_eq!(verify_json["healthy"], true);
    assert!(verify_json["blobsChecked"].as_u64().unwrap() > 0);

    // 7. Idempotent re-pull returns `already-up-to-date`.
    let pull_2 = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--peer-addr",
        &peer_addr,
        "--discovery",
        "offline",
    ]);
    assert!(
        pull_2.status.success(),
        "pull_2 stderr: {}",
        stderr(&pull_2)
    );
    let pull_2_json: serde_json::Value = serde_json::from_str(&stdout(&pull_2)).unwrap();
    assert_eq!(pull_2_json["disposition"], "already-up-to-date");
    assert_eq!(pull_2_json["verifyHealthy"], true);

    // 8. Status & revoke check.
    let status_b = run(&["sync", "status", dest_str]);
    assert!(
        status_b.status.success(),
        "status_b stderr: {}",
        stderr(&status_b)
    );
    let status_b_json: serde_json::Value = serde_json::from_str(&stdout(&status_b)).unwrap();
    assert_eq!(status_b_json["receipts"].as_array().unwrap().len(), 1);

    let revoke = run(&["sync", "peer", "revoke", dest_str, "--peer", &node_a]);
    assert!(revoke.status.success());
    let revoke_json: serde_json::Value = serde_json::from_str(&stdout(&revoke)).unwrap();
    assert_eq!(revoke_json["action"], "revoked");
    assert_eq!(revoke_json["allowlistCount"], 0);

    let _ = serve.kill();
    let _ = serve.wait();

    // 9. Commit an incremental record on source and pull delta via RBSR.
    let status_a = run(&["workspace", "status", source_str]);
    assert!(status_a.status.success());
    let status_a_json: serde_json::Value = serde_json::from_str(&stdout(&status_a)).unwrap();
    let base_a = status_a_json["revision"].as_str().unwrap().to_owned();

    let follow_up_bytes = b"= Cedar Follow-Up\n\nIncremental note synced via RBSR delta.\n";
    let retained = mneme_core::RetainedSource::new(
        mneme_core::ContentDigest::of_source_bytes(follow_up_bytes),
        follow_up_bytes.len() as u64,
        "text/asciidoc",
    )
    .unwrap();
    let follow_up_record = mneme_core::RecordEnvelope {
        schema_version: 2,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: mneme_core::RecordId::from_bytes([0x5a; 16]),
        revision_id: mneme_core::RevisionId::from_bytes([0x6b; 16]),
        predecessor: None,
        scope: mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar").unwrap(),
        recorded: mneme_core::RecordedTime::new(
            mneme_core::Timestamp::from_nanos(1_700_000_000_000_000_000),
            0,
        ),
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("content"),
                mneme_core::SourceContent::Retained(retained).to_value(),
            ),
            (
                mneme_core::Symbol::from("acquisition"),
                mneme_core::Value::symbol("authored"),
            ),
            (
                mneme_core::Symbol::from("path-hint"),
                mneme_core::Value::string("notes/rbsr-follow-up.adoc"),
            ),
        ]),
    };
    let delta_cmd_file = dir.path().join("delta-commit.json");
    let delta_cmd = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_a,
        "actor": "cli-author",
        "scope": { "class": "project", "local": "cedar" },
        "idempotencyKey": "sync-cli-rbsr-2",
        "records": [mneme_core::encode_value(&follow_up_record.to_value())],
        "sourceBlobs": [
            { "bytes": mneme_core::base64::encode(follow_up_bytes), "mediaType": "text/asciidoc" }
        ],
    });
    std::fs::write(&delta_cmd_file, serde_json::to_string(&delta_cmd).unwrap()).unwrap();
    let commit_delta = run(&[
        "workspace",
        "commit",
        source_str,
        delta_cmd_file.to_str().unwrap(),
    ]);
    assert!(
        commit_delta.status.success(),
        "commit_delta stderr: {}",
        stderr(&commit_delta)
    );

    let allow_a_again = run(&[
        "sync",
        "peer",
        "allow",
        dest_str,
        "--peer",
        &node_a,
        "--label",
        "source",
        "--scope",
        "project:cedar",
    ]);
    assert!(allow_a_again.status.success());

    let ready_file_2 = dir.path().join("serve-ready-2.json");
    let mut serve_2 = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            source_str,
            "--scope",
            "project:cedar",
            "--discovery",
            "offline",
            "--max-seconds",
            "15",
            "--ready-file",
            ready_file_2.to_str().unwrap(),
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sync serve 2");

    let mut ready_json_2: Option<serde_json::Value> = None;
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&ready_file_2)
            && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text)
        {
            ready_json_2 = Some(parsed);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let ready_2 = ready_json_2.expect("serve 2 ready file written");
    let peer_addr_2 = ready_2["addrs"]
        .as_array()
        .unwrap()
        .first()
        .expect("at least one bound addr 2")
        .as_str()
        .unwrap()
        .to_owned();

    let pull_3 = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--peer-addr",
        &peer_addr_2,
        "--discovery",
        "offline",
    ]);
    assert!(
        pull_3.status.success(),
        "pull_3 stderr: {}",
        stderr(&pull_3)
    );
    let pull_3_json: serde_json::Value = serde_json::from_str(&stdout(&pull_3)).unwrap();
    assert_eq!(pull_3_json["disposition"], "updated");
    assert_eq!(pull_3_json["verifyHealthy"], true);
    assert_eq!(pull_3_json["blobsFetched"], 1);
    assert!(pull_3_json["rbsrRounds"].as_u64().unwrap() >= 1);

    let verify_final = run(&["workspace", "verify", dest_str]);
    assert!(verify_final.status.success());
    let verify_final_json: serde_json::Value =
        serde_json::from_str(&stdout(&verify_final)).unwrap();
    assert_eq!(verify_final_json["healthy"], true);

    let _ = serve_2.kill();
    let _ = serve_2.wait();
}
