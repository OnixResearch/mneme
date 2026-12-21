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

fn stop_server(child: &mut std::process::Child) {
    if child.kill().is_err() {
        // The fake server may have exited before cleanup; the test body asserts the outcome.
    }
    if child.wait().is_err() {
        // A concurrent wait already reaped the child; cleanup is best-effort.
    }
}

fn workspace_command((base, key): (&str, &str)) -> serde_json::Value {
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
        serde_json::to_string(&workspace_command((&base, "sync-cli-1"))).unwrap(),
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
    let identity_path = dest.join("sync/identity.key");
    let peers_path = dest.join("sync/peers.json");
    let original_identity = std::fs::read(&identity_path).unwrap();
    let original_peers = std::fs::read(&peers_path).unwrap();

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
    assert_eq!(std::fs::read(&identity_path).unwrap(), original_identity);
    assert_eq!(std::fs::read(&peers_path).unwrap(), original_peers);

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

    stop_server(&mut serve);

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

    stop_server(&mut serve_2);
}

#[test]
fn cli_sync_cap_grant_delegate_pull_and_offline_revocation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    let delegate_b = dir.path().join("peer-b");
    let dest_c = dir.path().join("peer-c");
    let dest_d = dir.path().join("peer-d");
    let ready_file = dir.path().join("serve-ready.json");

    let cap_ab_path = dir.path().join("cap-ab.json");
    let cap_bc_path = dir.path().join("cap-bc.json");
    let cap_cd_ro_path = dir.path().join("cap-cd-ro.json");
    let rev_export_path = dir.path().join("rev-export.json");

    let source_str = source.to_str().unwrap();
    let b_str = delegate_b.to_str().unwrap();
    let c_str = dest_c.to_str().unwrap();
    let d_str = dest_d.to_str().unwrap();

    init_populated_workspace(&source);

    let id_a = run(&["sync", "identity", source_str]);
    assert!(id_a.status.success(), "id_a stderr: {}", stderr(&id_a));
    let node_a = serde_json::from_str::<serde_json::Value>(&stdout(&id_a)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    let id_b = run(&["sync", "identity", b_str]);
    assert!(id_b.status.success(), "id_b stderr: {}", stderr(&id_b));
    let node_b = serde_json::from_str::<serde_json::Value>(&stdout(&id_b)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    let id_c = run(&["sync", "identity", c_str]);
    assert!(id_c.status.success(), "id_c stderr: {}", stderr(&id_c));
    let node_c = serde_json::from_str::<serde_json::Value>(&stdout(&id_c)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    let id_d = run(&["sync", "identity", d_str]);
    assert!(id_d.status.success(), "id_d stderr: {}", stderr(&id_d));
    let node_d = serde_json::from_str::<serde_json::Value>(&stdout(&id_d)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    // 1. Source grants SyncPush on scope:* to B (no PeerAllowlist entries on source!).
    let grant_ab = run(&[
        "sync",
        "cap",
        "grant",
        source_str,
        "--peer",
        &node_b,
        "--scope",
        "scope:*",
        "--authority",
        "sync-push",
        "--ttl-secs",
        "600",
        "--max-depth",
        "3",
        "--label",
        "peer-b-root",
        "--out",
        cap_ab_path.to_str().unwrap(),
    ]);
    assert!(
        grant_ab.status.success(),
        "grant_ab stderr: {}",
        stderr(&grant_ab)
    );
    let grant_ab_json: serde_json::Value = serde_json::from_str(&stdout(&grant_ab)).unwrap();
    let root_token_id = grant_ab_json["tokenId"].as_str().unwrap().to_owned();

    // 2. B delegates attenuated SyncPull on project:cedar to C.
    let delegate_bc = run(&[
        "sync",
        "cap",
        "delegate",
        b_str,
        "--token",
        cap_ab_path.to_str().unwrap(),
        "--peer",
        &node_c,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-pull",
        "--ttl-secs",
        "400",
        "--max-depth",
        "1",
        "--out",
        cap_bc_path.to_str().unwrap(),
    ]);
    assert!(
        delegate_bc.status.success(),
        "delegate_bc stderr: {}",
        stderr(&delegate_bc)
    );
    let delegate_bc_json: serde_json::Value = serde_json::from_str(&stdout(&delegate_bc)).unwrap();
    assert_eq!(delegate_bc_json["depth"], 2);

    // 3. C delegates ReadOnly to D; escalation from C (SyncPull -> SyncPush or scope:*) fails closed.
    let escalate_auth = run(&[
        "sync",
        "cap",
        "delegate",
        c_str,
        "--token",
        cap_bc_path.to_str().unwrap(),
        "--peer",
        &node_d,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-push",
    ]);
    assert!(!escalate_auth.status.success());

    let escalate_scope = run(&[
        "sync",
        "cap",
        "delegate",
        c_str,
        "--token",
        cap_bc_path.to_str().unwrap(),
        "--peer",
        &node_d,
        "--scope",
        "scope:*",
        "--authority",
        "read-only",
    ]);
    assert!(!escalate_scope.status.success());

    let delegate_cd = run(&[
        "sync",
        "cap",
        "delegate",
        c_str,
        "--token",
        cap_bc_path.to_str().unwrap(),
        "--peer",
        &node_d,
        "--scope",
        "project:cedar",
        "--authority",
        "read-only",
        "--ttl-secs",
        "300",
        "--out",
        cap_cd_ro_path.to_str().unwrap(),
    ]);
    assert!(
        delegate_cd.status.success(),
        "delegate_cd stderr: {}",
        stderr(&delegate_cd)
    );

    // 4. Spawn `mneme sync serve` on source (with empty PeerAllowlist).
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

    // 5. D with ReadOnly token fails closed on `sync pull`.
    let pull_ro = run(&[
        "sync",
        "pull",
        d_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--cap",
        cap_cd_ro_path.to_str().unwrap(),
        "--peer-addr",
        &peer_addr,
        "--discovery",
        "offline",
    ]);
    assert!(!pull_ro.status.success());

    // 6. C with delegated SyncPull token succeeds WITHOUT allowlist and passes verify.
    let pull_c = run(&[
        "sync",
        "pull",
        c_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--cap",
        cap_bc_path.to_str().unwrap(),
        "--peer-addr",
        &peer_addr,
        "--discovery",
        "offline",
    ]);
    assert!(
        pull_c.status.success(),
        "pull_c stderr: {}",
        stderr(&pull_c)
    );
    let pull_c_json: serde_json::Value = serde_json::from_str(&stdout(&pull_c)).unwrap();
    assert_eq!(pull_c_json["disposition"], "restored");
    assert_eq!(pull_c_json["verifyHealthy"], true);

    stop_server(&mut serve);

    // 7. Source revokes root token offline and exports revocations; list shows revoked=true.
    let revoke = run(&[
        "sync",
        "cap",
        "revoke",
        source_str,
        "--token-id",
        &root_token_id,
        "--reason",
        "device retired",
        "--out",
        rev_export_path.to_str().unwrap(),
    ]);
    assert!(
        revoke.status.success(),
        "revoke stderr: {}",
        stderr(&revoke)
    );
    let list_a = run(&["sync", "cap", "list", source_str]);
    assert!(list_a.status.success());
    let list_a_json: serde_json::Value = serde_json::from_str(&stdout(&list_a)).unwrap();
    assert_eq!(list_a_json["capabilities"][0]["revoked"], true);
    assert_eq!(list_a_json["revocationCount"], 1);

    // 8. Merge revocations into C offline; re-serving from source blocks C's delegated token.
    let merge_c = run(&[
        "sync",
        "cap",
        "merge-revocations",
        c_str,
        "--from",
        rev_export_path.to_str().unwrap(),
    ]);
    assert!(merge_c.status.success());
    let merge_c_json: serde_json::Value = serde_json::from_str(&stdout(&merge_c)).unwrap();
    assert_eq!(merge_c_json["revocationCount"], 1);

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
    let ready_2 = ready_json_2.expect("serve 2 ready");
    let peer_addr_2 = ready_2["addrs"]
        .as_array()
        .unwrap()
        .first()
        .unwrap()
        .as_str()
        .unwrap()
        .to_owned();

    let blocked_pull = run(&[
        "sync",
        "pull",
        c_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--cap",
        cap_bc_path.to_str().unwrap(),
        "--peer-addr",
        &peer_addr_2,
        "--discovery",
        "offline",
    ]);
    assert!(!blocked_pull.status.success());

    stop_server(&mut serve_2);
}

#[test]
fn cli_sync_normalized_flags_node_id_peer_addr_and_sigterm_shutdown() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    let dest = dir.path().join("dest");
    let ready_file = dir.path().join("serve-ready.json");
    let source_str = source.to_str().unwrap();
    let dest_str = dest.to_str().unwrap();

    init_populated_workspace(&source);

    let id_a = run(&["sync", "identity", source_str]);
    assert!(id_a.status.success(), "id_a stderr: {}", stderr(&id_a));
    let node_a = serde_json::from_str::<serde_json::Value>(&stdout(&id_a)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    let id_b = run(&["sync", "identity", dest_str]);
    assert!(id_b.status.success(), "id_b stderr: {}", stderr(&id_b));
    let node_b = serde_json::from_str::<serde_json::Value>(&stdout(&id_b)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    assert!(
        run(&[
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
        ])
        .status
        .success()
    );
    assert!(
        run(&[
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
        ])
        .status
        .success()
    );

    let source_identity = source.join("sync/identity.key");
    let dest_identity = dest.join("sync/identity.key");

    let serve = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            source_str,
            "--scope",
            "project:cedar",
            "--identity",
            source_identity.to_str().unwrap(),
            "--no-relay",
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
    let qualified_peer_addr = format!("{node_a}={peer_addr}");

    let pull = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--peer-addr",
        &qualified_peer_addr,
        "--identity",
        dest_identity.to_str().unwrap(),
        "--no-relay",
    ]);
    assert!(pull.status.success(), "pull stderr: {}", stderr(&pull));

    // Send SIGTERM to `sync serve` and assert graceful exit (status 0).
    let pid = rustix::process::Pid::from_raw(serve.id() as i32).expect("valid pid");
    rustix::process::kill_process(pid, rustix::process::Signal::TERM).expect("send SIGTERM");
    let output = serve.wait_with_output().expect("wait for sync serve");
    assert!(
        output.status.success(),
        "sync serve did not exit cleanly on SIGTERM: status={:?} stderr={}",
        output.status,
        stderr(&output)
    );
    let serve_stdout: serde_json::Value =
        serde_json::from_str(stdout(&output).trim()).expect("ready json on stdout");
    assert_eq!(serve_stdout["nodeId"], node_a);
}

const TEST_TOPIC_KEY_BYTES: usize = 32;
const READY_POLL_ATTEMPTS: usize = 200;
const READY_POLL_SLEEP_MS: u64 = 50;

fn write_private_key_file(path: &std::path::Path, bytes: &[u8]) {
    std::fs::write(path, bytes).expect("write key file");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).expect("chmod 600");
    }
}

fn wait_for_ready_json(path: &std::path::Path) -> serde_json::Value {
    let mut ready: Option<serde_json::Value> = None;
    for _ in 0..READY_POLL_ATTEMPTS {
        if let Ok(text) = std::fs::read_to_string(path)
            && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text)
        {
            ready = Some(parsed);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(READY_POLL_SLEEP_MS));
    }
    ready.expect("ready file written")
}

#[test]
fn cli_sync_private_rendezvous_end_to_end_serve_pull_and_verify() {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("source");
    let dest = dir.path().join("dest");
    let rv_ready_file = dir.path().join("rv-ready.json");
    let serve_ready_file = dir.path().join("serve-ready.json");
    let source_str = source.to_str().unwrap();
    let dest_str = dest.to_str().unwrap();

    // 1. Fail-closed: `mneme sync rendezvous` without `--topic-key-file` or `--allowlist` is refused.
    let unauthenticated = run(&["sync", "rendezvous", "--bind", "127.0.0.1:0"]);
    assert!(!unauthenticated.status.success());
    assert!(
        stderr(&unauthenticated).contains("--topic-key-file"),
        "stderr: {}",
        stderr(&unauthenticated)
    );

    let topic_hex = mneme_core::encode_hex_bytes(&[0x91_u8; TEST_TOPIC_KEY_BYTES]);
    let topic_key_file = dir.path().join("topic.key");
    write_private_key_file(&topic_key_file, format!("{topic_hex}\n").as_bytes());
    let wrong_topic_key_file = dir.path().join("wrong-topic.key");
    write_private_key_file(&wrong_topic_key_file, &[0x22_u8; TEST_TOPIC_KEY_BYTES]);

    // 2. Launch self-hosted `mneme sync rendezvous` on loopback.
    let rv_child = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "rendezvous",
            "--topic-key-file",
            topic_key_file.to_str().unwrap(),
            "--bind",
            "127.0.0.1:0",
            "--max-seconds",
            "30",
            "--ready-file",
            rv_ready_file.to_str().unwrap(),
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sync rendezvous");

    let rv_ready = wait_for_ready_json(&rv_ready_file);
    let rv_ready_text = std::fs::read_to_string(&rv_ready_file).expect("read rv ready");
    assert!(!rv_ready_text.contains(&topic_hex));
    let rv_id = rv_ready["nodeId"].as_str().unwrap().to_owned();
    let rv_addr = rv_ready["addrs"][0].as_str().unwrap().to_owned();

    // 3. Initialize source & dest workspaces with mutual allowlist.
    init_populated_workspace(&source);
    let id_a = run(&["sync", "identity", source_str]);
    assert!(id_a.status.success(), "id_a stderr: {}", stderr(&id_a));
    let node_a = serde_json::from_str::<serde_json::Value>(&stdout(&id_a)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    let id_b = run(&["sync", "identity", dest_str]);
    assert!(id_b.status.success(), "id_b stderr: {}", stderr(&id_b));
    let node_b = serde_json::from_str::<serde_json::Value>(&stdout(&id_b)).unwrap()["nodeId"]
        .as_str()
        .unwrap()
        .to_owned();

    assert!(
        run(&[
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
        ])
        .status
        .success()
    );
    assert!(
        run(&[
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
        ])
        .status
        .success()
    );

    // 4. Launch `mneme sync serve` announcing via private rendezvous (zero public DHT/mDNS).
    let mut serve = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "sync",
            "serve",
            source_str,
            "--scope",
            "project:cedar",
            "--discovery",
            "private-rendezvous",
            "--topic-key-file",
            topic_key_file.to_str().unwrap(),
            "--rendezvous-peer",
            &rv_id,
            "--rendezvous-addr",
            &rv_addr,
            "--max-seconds",
            "30",
            "--ready-file",
            serve_ready_file.to_str().unwrap(),
        ])
        .current_dir(repository())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn sync serve with private-rendezvous");

    let serve_ready = wait_for_ready_json(&serve_ready_file);
    assert_eq!(serve_ready["nodeId"], node_a);

    // 5. Wrong topic key fails closed on pull (never discovers or falls back to public DHT).
    let wrong_pull = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        wrong_topic_key_file.to_str().unwrap(),
        "--rendezvous-peer",
        &rv_id,
        "--rendezvous-addr",
        &rv_addr,
    ]);
    assert!(!wrong_pull.status.success());

    // 6. Pull with matching topic key and NO `--peer-addr`: discovers source strictly via rendezvous!
    let pull = run(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--discovery",
        "private-rendezvous",
        "--topic-key-file",
        topic_key_file.to_str().unwrap(),
        "--rendezvous-peer",
        &rv_id,
        "--rendezvous-addr",
        &rv_addr,
    ]);
    assert!(pull.status.success(), "pull stderr: {}", stderr(&pull));
    let pull_json: serde_json::Value = serde_json::from_str(&stdout(&pull)).unwrap();
    assert_eq!(pull_json["disposition"], "restored");
    assert_eq!(pull_json["verifyHealthy"], true);

    // 7. Verify synced destination workspace.
    let verify = run(&["workspace", "verify", dest_str]);
    assert!(
        verify.status.success(),
        "verify stderr: {}",
        stderr(&verify)
    );
    let verify_json: serde_json::Value = serde_json::from_str(&stdout(&verify)).unwrap();
    assert_eq!(verify_json["healthy"], true);

    stop_server(&mut serve);

    // 8. Graceful SIGTERM shutdown of `mneme sync rendezvous` exits 0 without leaking key.
    let rv_pid = rustix::process::Pid::from_raw(rv_child.id() as i32).expect("valid rv pid");
    rustix::process::kill_process(rv_pid, rustix::process::Signal::TERM).expect("send SIGTERM");
    let rv_output = rv_child.wait_with_output().expect("wait for rv");
    assert!(
        rv_output.status.success(),
        "rendezvous server failed on SIGTERM: status={:?} stderr={}",
        rv_output.status,
        stderr(&rv_output)
    );
    let rv_stdout = stdout(&rv_output);
    assert!(!rv_stdout.contains(&topic_hex));
    let rv_stdout_json: serde_json::Value =
        serde_json::from_str(rv_stdout.trim()).expect("rv ready json");
    assert_eq!(rv_stdout_json["nodeId"], rv_id);
}
