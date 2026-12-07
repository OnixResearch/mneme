//! End-to-end tests for the Aspen Unix-socket relay: signed exchange
//! (`mneme.aspen-exchange-envelope.v1`) and the query, curator and barrier RPC
//! (`mneme.aspen-query-rpc.v1`) against live `mneme exchange aspen-serve` processes.
#![allow(clippy::expect_used)] // test/fixture code fails by panic, not a production path

use std::io::{BufRead as _, Write as _};

const ORACLE_SCOPE: &str = "project:oracle-lab";
const LAB_AUTHORITY: &str = "ucan:oracle-lab-read";

fn mneme() -> std::process::Command {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
}

fn run_mneme_with_config(
    config_home: &std::path::Path,
    args: &[&str],
) -> std::io::Result<std::process::Output> {
    mneme()
        .env("XDG_CONFIG_HOME", config_home)
        .args(args)
        .output()
}

fn run_mneme(args: &[&str]) -> std::process::Output {
    mneme().args(args).output().expect("run mneme binary")
}

/// Run `mneme` and decode its successful JSON report.
fn report(args: &[&str]) -> serde_json::Value {
    let output = run_mneme(args);
    assert!(
        output.status.success(),
        "mneme {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("JSON report")
}

/// Run `mneme` expecting a refusal, returning its stderr.
fn refusal(args: &[&str]) -> String {
    let output = run_mneme(args);
    assert!(
        !output.status.success(),
        "mneme {args:?} unexpectedly succeeded: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn path_text(path: &std::path::Path) -> &str {
    path.to_str().expect("utf8 path")
}

fn fixture_id(number: u128) -> String {
    format!("{number:032x}")
}

/// A live relay process, killed when the test ends.
struct Relay {
    child: std::process::Child,
    socket: std::path::PathBuf,
}

impl Relay {
    fn start(socket: &std::path::Path, store: &std::path::Path, extra: &[&str]) -> Self {
        let mut args = vec![
            "exchange",
            "aspen-serve",
            "--socket",
            path_text(socket),
            "--store",
            path_text(store),
        ];
        args.extend_from_slice(extra);
        let child = mneme().args(&args).spawn().expect("spawn aspen-serve");
        for _ in 0..250 {
            if socket.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(socket.exists(), "aspen socket did not appear");
        Self {
            child,
            socket: socket.to_path_buf(),
        }
    }

    fn socket(&self) -> &str {
        path_text(&self.socket)
    }

    /// Send one raw request line and decode the one-line receipt.
    fn raw(&self, request: &serde_json::Value) -> serde_json::Value {
        let mut stream =
            std::os::unix::net::UnixStream::connect(&self.socket).expect("connect relay");
        let mut line = request.to_string();
        line.push('\n');
        stream.write_all(line.as_bytes()).expect("write request");
        let mut response = String::new();
        std::io::BufReader::new(stream)
            .read_line(&mut response)
            .expect("read receipt");
        serde_json::from_str(&response).expect("receipt JSON")
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        if let Err(error) = self.child.kill() {
            eprintln!("aspen-serve kill: {error}");
        }
        if let Err(error) = self.child.wait() {
            eprintln!("aspen-serve wait: {error}");
        }
    }
}

fn init_workspace(root: &std::path::Path) -> String {
    report(&["workspace", "init", path_text(root)])["revision"]
        .as_str()
        .expect("revision")
        .to_owned()
}

fn head_revision(root: &std::path::Path) -> String {
    report(&["workspace", "status", path_text(root)])["revision"]
        .as_str()
        .expect("revision")
        .to_owned()
}

fn commit(root: &std::path::Path, command: &serde_json::Value, file: &std::path::Path) {
    std::fs::write(file, command.to_string()).expect("command file");
    report(&["workspace", "commit", path_text(root), path_text(file)]);
}

/// A one-entity workspace command in `scope` (as `class`, `local`).
fn entity_command(
    base_revision: &str,
    (class, local): (&str, &str),
    (record, revision): (&str, &str),
    label: &str,
) -> serde_json::Value {
    serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base_revision,
        "actor": "aspen-test-author",
        "scope": { "class": class, "local": local },
        "idempotencyKey": format!("seed-{record}"),
        "records": [{
            "t": "record",
            "label": { "t": "symbol", "v": "mneme-record" },
            "fields": [
                { "t": "int", "v": "1" },
                { "t": "symbol", "v": "entity" },
                { "t": "record", "label": { "t": "symbol", "v": "record-id" }, "fields": [{ "t": "string", "v": record }] },
                { "t": "record", "label": { "t": "symbol", "v": "revision-id" }, "fields": [{ "t": "string", "v": revision }] },
                { "t": "symbol", "v": "none" },
                { "t": "record", "label": { "t": "symbol", "v": "scope" }, "fields": [{ "t": "symbol", "v": class }, { "t": "string", "v": local }] },
                { "t": "record", "label": { "t": "symbol", "v": "recorded-time" }, "fields": [
                    { "t": "record", "label": { "t": "symbol", "v": "instant" }, "fields": [{ "t": "int", "v": "1" }] },
                    { "t": "int", "v": "1" }
                ] },
                { "t": "dictionary", "entries": [
                    { "t": "entry", "key": { "t": "symbol", "v": "entity-type" }, "value": { "t": "symbol", "v": "topic" } },
                    { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": label } },
                    { "t": "entry", "key": { "t": "symbol", "v": "properties" }, "value": { "t": "dictionary", "entries": [] } }
                ] }
            ]
        }]
    })
}

/// A workspace seeded with the oracle-verdict fixture in `project:oracle-lab`.
fn oracle_workspace(dir: &std::path::Path) -> std::path::PathBuf {
    let root = dir.join("oracle-ws");
    let genesis = init_workspace(&root);
    let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut command: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            repository.join("fixtures/oracle-verdicts/workspace-command.json"),
        )
        .expect("fixture command"),
    )
    .expect("fixture JSON");
    command["baseRevision"] = serde_json::Value::String(genesis);
    commit(&root, &command, &dir.join("oracle-seed.json"));
    root
}

fn oracle_rules() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/oracle-verdict-rules.json")
}

fn lab_target(relay: &Relay) -> Vec<&str> {
    vec![
        "--socket",
        relay.socket(),
        "--scope",
        ORACLE_SCOPE,
        "--authority-ref",
        LAB_AUTHORITY,
    ]
}

fn with<'a>(base: &[&'a str], args: &[&'a str]) -> Vec<&'a str> {
    let mut all = base.to_vec();
    all.extend_from_slice(args);
    all
}

fn query_request(op: &str, scope: &str, refs: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "schema": "mneme.aspen-query-rpc.v1",
        "op": op,
        "scope": scope,
        "authorityRefs": refs,
    })
}

fn assert_refused(receipt: &serde_json::Value, detail: &str) {
    assert_eq!(receipt["decision"], "refused", "{receipt}");
    assert!(
        receipt["detail"]
            .as_str()
            .is_some_and(|text| text.contains(detail)),
        "expected {detail:?} in {receipt}"
    );
}

#[test]
fn aspen_push_and_pull_syncs_signed_records_between_two_workspaces() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_a = dir.path().join("ws-a");
    let root_b = dir.path().join("ws-b");
    let cfg_a = dir.path().join("cfg-a");
    let cfg_b = dir.path().join("cfg-b");
    std::fs::create_dir_all(&cfg_a).expect("cfg a");
    std::fs::create_dir_all(&cfg_b).expect("cfg b");
    let genesis_a = init_workspace(&root_a);
    init_workspace(&root_b);
    commit(
        &root_a,
        &entity_command(
            &genesis_a,
            ("user", "shared"),
            (
                "44444444444444444444444444444444",
                "55555555555555555555555555555555",
            ),
            "Aspen Distributed Sync",
        ),
        &dir.path().join("seed-a.json"),
    );
    let relay = Relay::start(
        &dir.path().join("aspen.sock"),
        &dir.path().join("aspen-store"),
        &[],
    );

    let push = run_mneme_with_config(
        &cfg_a,
        &[
            "exchange",
            "aspen-push",
            path_text(&root_a),
            "--socket",
            relay.socket(),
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
    assert_eq!(push_json["scopeHeads"][0]["scope"], "user:shared");
    let issuer = push_json["export"]["issuer"].as_str().expect("issuer");
    let pubkey = push_json["export"]["publicKey"]
        .as_str()
        .expect("publicKey");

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

    let pull = run_mneme_with_config(
        &cfg_b,
        &[
            "exchange",
            "aspen-pull",
            path_text(&root_b),
            "--socket",
            relay.socket(),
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

    let status_b = report(&["workspace", "status", path_text(&root_b)]);
    assert!(
        status_b["recordCount"].as_u64().unwrap_or(0) >= 1,
        "expected synced record in ws-b, got {status_b}"
    );
}

#[test]
fn aspen_relay_answers_granted_recall_and_datalog_and_refuses_everything_else() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = oracle_workspace(dir.path());
    // A same-named entity in an ungranted scope must never surface.
    commit(
        &root,
        &entity_command(
            &head_revision(&root),
            ("project", "other"),
            (
                "000000000000000000000000000000f1",
                "000000000000000000000000e00000f1",
            ),
            "Sparse attention beats dense on 1M-token recall (private copy)",
        ),
        &dir.path().join("other-seed.json"),
    );
    let revision = head_revision(&root);
    let relay = Relay::start(
        &dir.path().join("relay.sock"),
        &dir.path().join("relay-store"),
        &[
            "--workspace",
            path_text(&root),
            "--allowed-scope",
            ORACLE_SCOPE,
            "--authority",
            LAB_AUTHORITY,
        ],
    );
    let target = lab_target(&relay);

    let recalled = report(&with(
        &with(&["exchange", "aspen-recall"], &target),
        &["--query", "Sparse attention beats dense", "--limit", "4"],
    ));
    assert_eq!(recalled["decision"], "admitted", "{recalled}");
    let result = &recalled["result"];
    assert_eq!(result["scope"], ORACLE_SCOPE);
    assert_eq!(result["servedRevision"], revision.as_str());
    assert_eq!(result["eligibilityGeneration"], 1);
    assert_eq!(result["outOfScopeDropped"], 0);
    let hits = result["hits"].as_array().expect("hits");
    assert!(!hits.is_empty() && hits.len() <= 4, "{result}");
    assert_eq!(hits[0]["entity"], fixture_id(1).as_str(), "{result}");
    assert!(
        hits.iter()
            .all(|hit| hit["entity"] != "000000000000000000000000000000f1"),
        "ungranted scope leaked: {result}"
    );

    let queried = report(&with(
        &with(&["exchange", "aspen-query"], &target),
        &[
            "--rules",
            path_text(&oracle_rules()),
            "--relation",
            "falsified_under",
        ],
    ));
    let query = &queried["result"]["query"];
    assert_eq!(query["status"], "complete", "{query}");
    assert_eq!(query["exhaustive"], true, "{query}");
    assert_eq!(query["servedRevision"], revision.as_str());
    let rows = query["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            row["values"]
                .as_array()
                .expect("values")
                .iter()
                .map(|value| value["fields"][0]["v"].as_str().expect("id").to_owned())
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        rows,
        vec![
            vec![fixture_id(1), fixture_id(30)],
            vec![fixture_id(5), fixture_id(31)],
        ]
    );

    // Ungranted scope, missing or unknown authority: refused over the CLI.
    let other_scope = refusal(&[
        "exchange",
        "aspen-recall",
        "--socket",
        relay.socket(),
        "--scope",
        "project:other",
        "--authority-ref",
        LAB_AUTHORITY,
        "--query",
        "Sparse",
    ]);
    assert!(other_scope.contains("not granted"), "{other_scope}");
    let unknown_authority = refusal(&[
        "exchange",
        "aspen-recall",
        "--socket",
        relay.socket(),
        "--scope",
        ORACLE_SCOPE,
        "--authority-ref",
        "ucan:forged",
        "--query",
        "Sparse",
    ]);
    assert!(
        unknown_authority.contains("not granted"),
        "{unknown_authority}"
    );

    // And on the wire: every refusal is a `refused` receipt.
    let mut missing = query_request("recall-lexical", ORACLE_SCOPE, &[]);
    missing["query"] = "Sparse".into();
    assert_refused(&relay.raw(&missing), "missing authorityRefs");
    let mut mixed = query_request("recall-lexical", ORACLE_SCOPE, &[LAB_AUTHORITY, "ucan:x"]);
    mixed["query"] = "Sparse".into();
    assert_refused(&relay.raw(&mixed), "ucan:x");
    let mut widened = query_request("query-datalog", ORACLE_SCOPE, &[LAB_AUTHORITY]);
    widened["relation"] = "falsified_under".into();
    widened["attach"] = "other=/tmp/elsewhere".into();
    assert_refused(&relay.raw(&widened), "unknown field");
    let mut foreign_field = query_request("recall-lexical", ORACLE_SCOPE, &[LAB_AUTHORITY]);
    foreign_field["query"] = "Sparse".into();
    foreign_field["relation"] = "falsified_under".into();
    assert_refused(&relay.raw(&foreign_field), "not accepted by recall-lexical");
    let mut oversized = query_request("recall-lexical", ORACLE_SCOPE, &[LAB_AUTHORITY]);
    oversized["query"] = "Sparse".into();
    oversized["limit"] = 100_000.into();
    assert_refused(&relay.raw(&oversized), "limit must be between");
    assert_refused(
        &relay.raw(&query_request(
            "drop-workspace",
            ORACLE_SCOPE,
            &[LAB_AUTHORITY],
        )),
        "unknown query operation",
    );
    // Exchange operations need an allowlisted reference once one is configured.
    let listed = relay.raw(&serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "list-bundles",
        "device": "node-x",
    }));
    assert_refused(&listed, "missing authorityRefs");
}

#[test]
fn aspen_relay_without_an_authority_allowlist_refuses_query_rpc() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = oracle_workspace(dir.path());
    let relay = Relay::start(
        &dir.path().join("open.sock"),
        &dir.path().join("open-store"),
        &[
            "--workspace",
            path_text(&root),
            "--allowed-scope",
            ORACLE_SCOPE,
        ],
    );
    let mut request = query_request("recall-lexical", ORACLE_SCOPE, &[LAB_AUTHORITY]);
    request["query"] = "Sparse".into();
    assert_refused(&relay.raw(&request), "no authority allowlist");
}

#[test]
fn aspen_curator_dispatch_runs_once_per_workspace_revision() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = oracle_workspace(dir.path());
    std::fs::create_dir_all(root.join("working/docs")).expect("working docs");
    std::fs::write(
        root.join("working/docs/notes.adoc"),
        "= Kernel notes\n\nBlock-sparse attention needs a flash kernel; the INT4 KV cache quantizer drifts.\n",
    )
    .expect("note");
    report(&[
        "document",
        "import",
        path_text(&root),
        "docs/notes.adoc",
        "--scope",
        ORACLE_SCOPE,
        "--actor",
        "oracle-lab-author",
        "--idempotency-key",
        "kernel-notes",
    ]);
    let base = head_revision(&root);
    let relay = Relay::start(
        &dir.path().join("curator.sock"),
        &dir.path().join("curator-store"),
        &[
            "--workspace",
            path_text(&root),
            "--allowed-scope",
            ORACLE_SCOPE,
            "--authority",
            LAB_AUTHORITY,
        ],
    );
    let curate = with(&["exchange", "aspen-curate"], &lab_target(&relay));

    let first = report(&curate)["result"].clone();
    assert_eq!(first["skipped"], false, "{first}");
    assert_eq!(first["baseRevision"], base.as_str());
    assert_eq!(first["committed"], true, "{first}");
    assert_eq!(first["candidates"], 2, "{first}");
    let curated = first["revision"]
        .as_str()
        .expect("curated revision")
        .to_owned();
    assert_ne!(curated, base);
    assert_eq!(head_revision(&root), curated);

    let again = report(&curate)["result"].clone();
    assert_eq!(again["skipped"], true, "{again}");
    assert_eq!(again["revision"], curated.as_str());
    assert_eq!(
        head_revision(&root),
        curated,
        "a skipped dispatch must not commit"
    );

    commit(
        &root,
        &entity_command(
            &curated,
            ("project", "oracle-lab"),
            (
                "000000000000000000000000000000f2",
                "000000000000000000000000e00000f2",
            ),
            "Flash kernel",
        ),
        &dir.path().join("advance.json"),
    );
    let advanced = head_revision(&root);
    let rerun = report(&curate)["result"].clone();
    assert_eq!(rerun["skipped"], false, "{rerun}");
    assert_eq!(rerun["baseRevision"], advanced.as_str());
}

#[test]
fn aspen_barriers_only_advance_and_fence_stale_bundles() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_a = dir.path().join("ws-a");
    let cfg_a = dir.path().join("cfg-a");
    std::fs::create_dir_all(&cfg_a).expect("cfg a");
    let genesis = init_workspace(&root_a);
    commit(
        &root_a,
        &entity_command(
            &genesis,
            ("user", "shared"),
            (
                "66666666666666666666666666666666",
                "77777777777777777777777777777777",
            ),
            "Barrier fenced note",
        ),
        &dir.path().join("seed.json"),
    );
    let authority = "ucan:sync";
    let relay = Relay::start(
        &dir.path().join("barrier.sock"),
        &dir.path().join("barrier-store"),
        &["--allowed-scope", "user:shared", "--authority", authority],
    );
    let push_args = [
        "exchange",
        "aspen-push",
        path_text(&root_a),
        "--socket",
        relay.socket(),
        "--device",
        "node-a",
        "--scope",
        "user:shared",
        "--authority-ref",
        authority,
    ];
    let pushed = run_mneme_with_config(&cfg_a, &push_args).expect("push");
    assert!(
        pushed.status.success(),
        "{}",
        String::from_utf8_lossy(&pushed.stderr)
    );
    let pushed: serde_json::Value = serde_json::from_slice(&pushed.stdout).expect("push json");
    assert_eq!(pushed["scopeHeads"][0]["eligibilityGeneration"], 1);
    let list = serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "list-bundles",
        "device": "node-z",
        "authorityRefs": [authority],
    });
    let before = relay.raw(&list);
    let entries = before["entries"].as_array().expect("entries").clone();
    assert_eq!(entries.len(), 1, "{before}");
    let stored = &entries[0];

    let target = [
        "exchange",
        "aspen-barrier",
        "--socket",
        relay.socket(),
        "--scope",
        "user:shared",
        "--authority-ref",
        authority,
    ];
    let digest_a = "a".repeat(64);
    let digest_b = "b".repeat(64);
    let published = report(&with(
        &target,
        &["--generation", "3", "--head-digest", &digest_a],
    ));
    assert_eq!(published["result"]["advanced"], true, "{published}");
    let regression = refusal(&with(
        &target,
        &["--generation", "2", "--head-digest", &digest_a],
    ));
    assert!(regression.contains("barrier regression"), "{regression}");
    let conflict = refusal(&with(
        &target,
        &["--generation", "3", "--head-digest", &digest_b],
    ));
    assert!(conflict.contains("conflicting barrier"), "{conflict}");
    let repeated = report(&with(
        &target,
        &["--generation", "3", "--head-digest", &digest_a],
    ));
    assert_eq!(repeated["result"]["advanced"], false, "{repeated}");
    let inspected = report(&target);
    assert_eq!(
        inspected["result"]["barrier"]["eligibilityGeneration"], 3,
        "{inspected}"
    );

    // The bundle stored at generation 1 is now below the barrier: withheld
    // from listings and refused on fetch, so it cannot be re-imported.
    let after = relay.raw(&list);
    assert_eq!(after["decision"], "admitted", "{after}");
    // An empty listing omits `entries` from the receipt.
    assert_eq!(
        after["entries"].as_array().map_or(0, Vec::len),
        0,
        "{after}"
    );
    assert!(
        after["detail"]
            .as_str()
            .is_some_and(|text| text.contains("withheld 1")),
        "{after}"
    );
    let fetched = relay.raw(&serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "get-bundle",
        "device": stored["device"],
        "relPath": stored["relPath"],
        "sha256": stored["sha256"],
        "authorityRefs": [authority],
    }));
    assert_refused(&fetched, "stale bundle");

    // A stale peer cannot push at its old generation, nor without heads.
    let stale = run_mneme_with_config(&cfg_a, &push_args).expect("stale push");
    assert!(!stale.status.success());
    assert!(
        String::from_utf8_lossy(&stale.stderr).contains("stale bundle"),
        "{}",
        String::from_utf8_lossy(&stale.stderr)
    );
    let payload = b"{}";
    let undeclared = relay.raw(&serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "put-bundle",
        "device": "node-q",
        "relPath": "undeclared.json",
        "sha256": sha256_hex(payload),
        "bytesBase64": mneme_core::base64::encode(payload),
        "authorityRefs": [authority],
    }));
    assert_refused(&undeclared, "declares no scope heads");

    // Once the peer's own generation reaches the barrier it is admitted again.
    report(&["workspace", "barrier", path_text(&root_a)]);
    report(&["workspace", "barrier", path_text(&root_a)]);
    let current = run_mneme_with_config(&cfg_a, &push_args).expect("current push");
    assert!(
        current.status.success(),
        "{}",
        String::from_utf8_lossy(&current.stderr)
    );
    let current: serde_json::Value = serde_json::from_slice(&current.stdout).expect("push json");
    assert_eq!(current["scopeHeads"][0]["eligibilityGeneration"], 3);
    let relisted = relay.raw(&list);
    assert_eq!(
        relisted["entries"].as_array().map(Vec::len),
        Some(1),
        "{relisted}"
    );
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
