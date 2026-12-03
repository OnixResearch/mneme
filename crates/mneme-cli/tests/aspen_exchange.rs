//! End-to-end tests for Aspen Unix-socket distributed exchange (`mneme exchange aspen-*`).
#![allow(clippy::expect_used)] // test/fixture code fails by panic, not a production path

fn run_mneme_with_config(
    config_home: &std::path::Path,
    args: &[&str],
) -> std::io::Result<std::process::Output> {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .env("XDG_CONFIG_HOME", config_home)
        .args(args)
        .output()
}

#[test]
fn aspen_push_and_pull_syncs_signed_records_between_two_workspaces() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_a = dir.path().join("ws-a");
    let root_b = dir.path().join("ws-b");
    let cfg_a = dir.path().join("cfg-a");
    let cfg_b = dir.path().join("cfg-b");
    let store = dir.path().join("aspen-store");
    let sock = dir.path().join("aspen.sock");

    std::fs::create_dir_all(&cfg_a).expect("cfg a");
    std::fs::create_dir_all(&cfg_b).expect("cfg b");

    // 1) Initialize both workspaces
    for (cfg, ws) in [(&cfg_a, &root_a), (&cfg_b, &root_b)] {
        let init = run_mneme_with_config(cfg, &["workspace", "init", ws.to_str().expect("ws")])
            .expect("run mneme binary");
        assert!(
            init.status.success(),
            "init failed: {}",
            String::from_utf8_lossy(&init.stderr)
        );
    }

    // 2) Commit an entity record into ws-a
    let status_a = run_mneme_with_config(
        &cfg_a,
        &["workspace", "status", root_a.to_str().expect("ws-a")],
    )
    .expect("run mneme binary");
    let rev_a: serde_json::Value = serde_json::from_slice(&status_a.stdout).expect("status a");
    let base_rev = rev_a["revision"].as_str().expect("rev");

    let cmd_path = dir.path().join("seed-a.json");
    let cmd_doc = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_rev,
        "actor": "node-a-operator",
        "scope": { "class": "user", "local": "shared" },
        "idempotencyKey": "seed-entity-a",
        "records": [{
            "t": "record",
            "label": { "t": "symbol", "v": "mneme-record" },
            "fields": [
                { "t": "int", "v": "1" },
                { "t": "symbol", "v": "entity" },
                { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": "44444444444444444444444444444444" }] },
                { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": "55555555555555555555555555555555" }] },
                { "t": "symbol", "v": "none" },
                { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": "user" }, { "t": "string", "v": "shared" }] },
                { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                    { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": "1" }] },
                    { "t": "int", "v": "1" }
                ] },
                { "t": "dictionary", "entries": [
                    { "t": "entry", "key": { "t": "symbol", "v": "entity-type" }, "value": { "t": "symbol", "v": "topic" } },
                    { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": "Aspen Distributed Sync" } },
                    { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": [] } }
                ] }
            ]
        }]
    });
    std::fs::write(&cmd_path, serde_json::to_vec(&cmd_doc).expect("json")).expect("write seed");
    let committed = run_mneme_with_config(
        &cfg_a,
        &[
            "workspace",
            "commit",
            root_a.to_str().expect("ws-a"),
            cmd_path.to_str().expect("cmd"),
        ],
    )
    .expect("run mneme binary");
    assert!(
        committed.status.success(),
        "commit failed: {}",
        String::from_utf8_lossy(&committed.stderr)
    );

    // 3) Start Aspen exchange Unix-socket relay in background subprocess
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "exchange",
            "aspen-serve",
            "--socket",
            sock.to_str().expect("sock"),
            "--store",
            store.to_str().expect("store"),
        ])
        .spawn()
        .expect("spawn aspen-serve");

    for _ in 0..50 {
        if sock.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(sock.exists(), "aspen socket did not appear");

    // 4) Push signed bundle from ws-a over Aspen Unix socket
    let push = run_mneme_with_config(
        &cfg_a,
        &[
            "exchange",
            "aspen-push",
            root_a.to_str().expect("ws-a"),
            "--socket",
            sock.to_str().expect("sock"),
            "--device",
            "node-a",
            "--scope",
            "user:shared",
            "--authority-ref",
            "ucan:test-grant",
        ],
    )
    .expect("run mneme binary");
    assert!(
        push.status.success(),
        "aspen-push failed: {}",
        String::from_utf8_lossy(&push.stderr)
    );
    let push_json: serde_json::Value = serde_json::from_slice(&push.stdout).expect("push json");
    assert!(push_json["bundlesPushed"].as_u64().unwrap_or(0) >= 1);
    let issuer = push_json["export"]["issuer"]
        .as_str()
        .expect("issuer in export report");
    let pubkey = push_json["export"]["publicKey"]
        .as_str()
        .expect("publicKey in export report");

    // 5) Trust node-a's Ed25519 key on node-b
    let trust = run_mneme_with_config(
        &cfg_b,
        &[
            "exchange",
            "trust",
            "--issuer",
            issuer,
            "--public-key",
            pubkey,
            "--scope",
            "user:shared",
        ],
    )
    .expect("run mneme binary");
    assert!(
        trust.status.success(),
        "trust failed: {}",
        String::from_utf8_lossy(&trust.stderr)
    );

    // 6) Pull & import onto ws-b via Aspen Unix socket
    let pull = run_mneme_with_config(
        &cfg_b,
        &[
            "exchange",
            "aspen-pull",
            root_b.to_str().expect("ws-b"),
            "--socket",
            sock.to_str().expect("sock"),
            "--device",
            "node-b",
        ],
    )
    .expect("run mneme binary");
    assert!(
        pull.status.success(),
        "aspen-pull failed: {}",
        String::from_utf8_lossy(&pull.stderr)
    );
    let pull_json: serde_json::Value = serde_json::from_slice(&pull.stdout).expect("pull json");
    assert!(pull_json["filesFetched"].as_u64().unwrap_or(0) >= 1);

    // 7) Verify ws-b now holds the synced entity record
    let status_b = run_mneme_with_config(
        &cfg_b,
        &["workspace", "status", root_b.to_str().expect("ws-b")],
    )
    .expect("run mneme binary");
    let status_b_json: serde_json::Value =
        serde_json::from_slice(&status_b.stdout).expect("status b");
    assert!(
        status_b_json["recordCount"].as_u64().unwrap_or(0) >= 1,
        "expected synced record in ws-b, got {status_b_json}"
    );

    if let Err(error) = server.kill() {
        eprintln!("aspen-serve kill: {error}");
    }
    if let Err(error) = server.wait() {
        eprintln!("aspen-serve wait: {error}");
    }
}
