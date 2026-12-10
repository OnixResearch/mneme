//! End-to-end tests for the Aspen Unix-socket relay: signed exchange
//! (`mneme.aspen-exchange-envelope.v1`) and the query, curator and barrier RPC
//! (`mneme.aspen-query-rpc.v1`) against live `mneme exchange aspen-serve` processes.
// Test fixtures fail by panic at the fixture boundary, never on a production path.
#![allow(unknown_lints, no_unwrap, clippy::expect_used)]

use std::io::{BufRead as _, Write as _};

const ORACLE_SCOPE: &str = "project:oracle-lab";
const LAB_AUTHORITY: &str = "ucan:oracle-lab-read";
const ENVELOPE: &str = "mneme.aspen-exchange-envelope.v1";

fn mneme() -> std::process::Command {
    std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
}

fn serve_args<'a>(
    socket: &'a std::path::Path,
    store: &'a std::path::Path,
    extra: &[&'a str],
) -> Vec<&'a str> {
    let mut args = vec![
        "exchange",
        "aspen-serve",
        "--socket",
        path_text(socket),
        "--store",
        path_text(store),
    ];
    args.extend_from_slice(extra);
    args
}

/// A relay that must refuse to start; returns its stderr.
fn serve_refusal(socket: &std::path::Path, store: &std::path::Path, extra: &[&str]) -> String {
    refusal(&serve_args(socket, store, extra))
}

/// This test process's user id, as the relay's `SO_PEERCRED` check sees it.
fn my_uid() -> u32 {
    use std::os::unix::fs::MetadataExt as _;
    let probe = tempfile::tempfile().expect("probe file");
    probe.metadata().expect("probe metadata").uid()
}

/// A grant for the test user (`uid=relay`: relay and tests share it).
struct Grant<'a> {
    reference: &'a str,
    ops: &'a str,
    scopes: &'a str,
}

fn grant(spec: Grant<'_>) -> String {
    format!(
        "ref={};uid=relay;ops={};scopes={}",
        spec.reference, spec.ops, spec.scopes
    )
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
    /// Start a relay, first initializing `store` when it does not exist yet
    /// (serving never initializes a store itself).
    fn start(socket: &std::path::Path, store: &std::path::Path, extra: &[&str]) -> Self {
        if !store.exists() {
            report(&["exchange", "aspen-init-store", "--store", path_text(store)]);
        }
        let child = mneme()
            .args(serve_args(socket, store, extra))
            .spawn()
            .expect("spawn aspen-serve");
        let relay = Self {
            child,
            socket: socket.to_path_buf(),
        };
        relay.await_health();
        relay
    }

    /// Poll the health RPC 250 times at 20ms until the relay answers.
    fn await_health(&self) {
        let health = serde_json::json!({ "schema": ENVELOPE, "op": "health" }).to_string();
        for _ in 0..249 {
            if self.try_text(&health).is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.try_text(&health)
            .expect("aspen relay did not answer health");
    }

    fn socket(&self) -> &str {
        path_text(&self.socket)
    }

    fn try_text(&self, line: &str) -> Option<serde_json::Value> {
        let mut stream = std::os::unix::net::UnixStream::connect(&self.socket).ok()?;
        stream.write_all(format!("{line}\n").as_bytes()).ok()?;
        let mut response = String::new();
        std::io::BufReader::new(stream)
            .read_line(&mut response)
            .ok()?;
        serde_json::from_str(&response).ok()
    }

    /// Send one raw request line verbatim and decode the one-line receipt.
    fn raw_text(&self, line: &str) -> serde_json::Value {
        self.try_text(line).expect("relay receipt")
    }

    /// Send one request and decode the one-line receipt.
    fn raw(&self, request: &serde_json::Value) -> serde_json::Value {
        self.raw_text(&request.to_string())
    }

    /// Send bytes with no terminating newline, then close the write side.
    fn unterminated(&self, bytes: &[u8]) -> serde_json::Value {
        let mut stream =
            std::os::unix::net::UnixStream::connect(&self.socket).expect("connect relay");
        stream.write_all(bytes).expect("write");
        stream
            .shutdown(std::net::Shutdown::Write)
            .expect("shutdown write");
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

/// A human label for a seeded entity, a typed role beside the ids.
struct Label<'a>(&'a str);

/// A one-entity workspace command in `scope` (as `class`, `local`).
fn entity_command(
    base_revision: &str,
    (class, local): (&str, &str),
    (record, revision): (&str, &str),
    label: Label<'_>,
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
                    { "t": "entry", "key": { "t": "symbol", "v": "label" }, "value": { "t": "string", "v": label.0 } },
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

/// One Aspen query-RPC operation the wire tests exercise.
struct QueryOp(&'static str);

const RECALL_LEXICAL: QueryOp = QueryOp("recall-lexical");
const QUERY_DATALOG: QueryOp = QueryOp("query-datalog");
const PUT_BARRIER: QueryOp = QueryOp("put-barrier");
const DROP_WORKSPACE: QueryOp = QueryOp("drop-workspace");

fn query_request(op: QueryOp, scope: &str, refs: &[&str]) -> serde_json::Value {
    serde_json::json!({
        "schema": "mneme.aspen-query-rpc.v1",
        "op": op.0,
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
            Label("Aspen Distributed Sync"),
        ),
        &dir.path().join("seed-a.json"),
    );
    let relay = Relay::start(
        &dir.path().join("aspen.sock"),
        &dir.path().join("aspen-store"),
        &["--legacy-unauthenticated-exchange"],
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
            Label("Sparse attention beats dense on 1M-token recall (private copy)"),
        ),
        &dir.path().join("other-seed.json"),
    );
    let revision = head_revision(&root);
    let lab_grant = grant(Grant {
        reference: LAB_AUTHORITY,
        ops: "query,pull,get-barrier",
        scopes: ORACLE_SCOPE,
    });
    let foreign_user = format!(
        "ref=ucan:other-user;uid={};ops=query;scopes={ORACLE_SCOPE}",
        my_uid().wrapping_add(1)
    );
    let relay = Relay::start(
        &dir.path().join("relay.sock"),
        &dir.path().join("relay-store"),
        &[
            "--workspace",
            path_text(&root),
            "--grant",
            &lab_grant,
            "--grant",
            &foreign_user,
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
    assert!(!hits.is_empty(), "{result}");
    assert!(hits.len() <= 4, "{result}");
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
    let mut missing = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[]);
    missing["query"] = "Sparse".into();
    assert_refused(&relay.raw(&missing), "missing authorityRefs");
    let mut mixed = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[LAB_AUTHORITY, "ucan:x"]);
    mixed["query"] = "Sparse".into();
    assert_refused(&relay.raw(&mixed), "ucan:x");
    let mut widened = query_request(QUERY_DATALOG, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    widened["relation"] = "falsified_under".into();
    widened["attach"] = "other=/tmp/elsewhere".into();
    assert_refused(&relay.raw(&widened), "unknown field");
    let mut foreign_field = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    foreign_field["query"] = "Sparse".into();
    foreign_field["relation"] = "falsified_under".into();
    assert_refused(&relay.raw(&foreign_field), "not accepted by recall-lexical");
    let mut oversized = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    oversized["query"] = "Sparse".into();
    oversized["limit"] = 100_000.into();
    assert_refused(&relay.raw(&oversized), "limit must be between");
    assert_refused(
        &relay.raw(&query_request(
            DROP_WORKSPACE,
            ORACLE_SCOPE,
            &[LAB_AUTHORITY],
        )),
        "unknown query operation",
    );
    // An operation-foreign field is refused even as an explicit null.
    let mut null_field = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    null_field["query"] = "Sparse".into();
    null_field["relation"] = serde_json::Value::Null;
    assert_refused(&relay.raw(&null_field), "not accepted by recall-lexical");
    // Duplicate keys never collapse into one value.
    let duplicated = format!(
        r#"{{"schema":"mneme.aspen-query-rpc.v1","op":"recall-lexical","scope":"{ORACLE_SCOPE}","authorityRefs":["{LAB_AUTHORITY}"],"query":"Sparse","query":"Other"}}"#
    );
    assert_refused(&relay.raw_text(&duplicated), "duplicate key");
    let mut nested = query_request(QUERY_DATALOG, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    nested["relation"] = "falsified_under".into();
    let nested = nested
        .to_string()
        .replacen('{', r#"{"rulesJson":{"a":1,"a":2},"#, 1);
    assert_refused(&relay.raw_text(&nested), "duplicate key");
    // A frame must end in its newline within the cap.
    let mut unterminated = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    unterminated["query"] = "Sparse".into();
    assert_refused(
        &relay.unterminated(unterminated.to_string().as_bytes()),
        "terminating newline",
    );
    // A reference grants only its operations, and only to its own user.
    let mut barrier = query_request(PUT_BARRIER, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    barrier["eligibilityGeneration"] = 9.into();
    barrier["headDigest"] = "a".repeat(64).into();
    assert_refused(&relay.raw(&barrier), "operation put-barrier is not granted");
    let mut other_user = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &["ucan:other-user"]);
    other_user["query"] = "Sparse".into();
    assert_refused(&relay.raw(&other_user), "not granted to this peer");
    // Exchange operations need a granted reference; legacy access is opt-in.
    let listed = relay.raw(&serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "list-bundles",
        "device": "node-x",
    }));
    assert_refused(&listed, "missing authorityRefs");
    let granted_listing = relay.raw(&serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "list-bundles",
        "device": "node-x",
        "authorityRefs": [LAB_AUTHORITY],
    }));
    assert_eq!(granted_listing["decision"], "admitted", "{granted_listing}");
    let foreign_listing = serde_json::json!({
        "schema": "mneme.aspen-exchange-envelope.v1",
        "op": "list-bundles",
        "device": "node-x",
        "relPath": serde_json::Value::Null,
        "authorityRefs": [LAB_AUTHORITY],
    });
    assert_refused(&relay.raw(&foreign_listing), "not accepted by list-bundles");
}

#[test]
fn aspen_relay_without_grants_refuses_query_rpc_even_with_legacy_exchange() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = oracle_workspace(dir.path());
    let relay = Relay::start(
        &dir.path().join("open.sock"),
        &dir.path().join("open-store"),
        &[
            "--workspace",
            path_text(&root),
            "--legacy-unauthenticated-exchange",
        ],
    );
    let mut request = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[LAB_AUTHORITY]);
    request["query"] = "Sparse".into();
    assert_refused(&relay.raw(&request), "not granted to this peer");
    let mut anonymous = query_request(RECALL_LEXICAL, ORACLE_SCOPE, &[]);
    anonymous["query"] = "Sparse".into();
    assert_refused(&relay.raw(&anonymous), "no grants");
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
    let curator_grant = grant(Grant {
        reference: LAB_AUTHORITY,
        ops: "curate",
        scopes: ORACLE_SCOPE,
    });
    let relay = Relay::start(
        &dir.path().join("curator.sock"),
        &dir.path().join("curator-store"),
        &["--workspace", path_text(&root), "--grant", &curator_grant],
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
            Label("Flash kernel"),
        ),
        &dir.path().join("advance.json"),
    );
    let advanced = head_revision(&root);
    let rerun = report(&curate)["result"].clone();
    assert_eq!(rerun["skipped"], false, "{rerun}");
    assert_eq!(rerun["baseRevision"], advanced.as_str());

    // The curator child refuses any head but the base the relay pinned.
    let moved = refusal(&[
        "memory",
        "discover-relations",
        path_text(&root),
        "--scope",
        ORACLE_SCOPE,
        "--expected-base",
        &base,
    ]);
    assert!(moved.contains("is not the expected base"), "{moved}");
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
            Label("Barrier fenced note"),
        ),
        &dir.path().join("seed.json"),
    );
    let authority = "ucan:sync";
    // The relay trusts node-a's exchange key, which a first export creates.
    let identity = run_mneme_with_config(
        &cfg_a,
        &[
            "exchange",
            "export",
            path_text(&root_a),
            path_text(&dir.path().join("first-export")),
            "--device",
            "node-a",
            "--scope",
            "user:shared",
        ],
    )
    .expect("export");
    assert!(
        identity.status.success(),
        "{}",
        String::from_utf8_lossy(&identity.stderr)
    );
    let identity: serde_json::Value =
        serde_json::from_slice(&identity.stdout).expect("export json");
    let trusted = format!(
        "node-a={}",
        identity["publicKey"].as_str().expect("publicKey")
    );
    let sync_grant = grant(Grant {
        reference: authority,
        ops: "push,pull,barrier",
        scopes: "user:shared,user:other",
    });
    let relay = Relay::start(
        &dir.path().join("barrier.sock"),
        &dir.path().join("barrier-store"),
        &["--grant", &sync_grant, "--trusted-peer", &trusted],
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
    let bundle_rel = stored["relPath"].as_str().expect("relPath").to_owned();
    let original = relay.raw(&serde_json::json!({
        "schema": ENVELOPE,
        "op": "get-bundle",
        "device": "node-a",
        "relPath": bundle_rel,
        "authorityRefs": [authority],
    }));
    assert_eq!(original["decision"], "admitted", "{original}");
    let bundle_bytes = mneme_core::base64::decode(original["bytesBase64"].as_str().expect("bytes"))
        .expect("base64");
    let put = |op: &str, device: &str, rel: &str, bytes: &[u8]| {
        serde_json::json!({
            "schema": ENVELOPE,
            "op": op,
            "device": device,
            "relPath": rel,
            "sha256": sha256_hex(bytes),
            "bytesBase64": mneme_core::base64::encode(bytes),
            "authorityRefs": [authority],
        })
    };

    // Bundle and chunk names are disjoint and canonical, whatever the op.
    assert_refused(
        &relay.raw(&put("put-chunk", "node-a", &bundle_rel, &bundle_bytes)),
        "disjoint",
    );
    let as_chunk = serde_json::json!({
        "schema": ENVELOPE,
        "op": "get-chunk",
        "device": "node-a",
        "relPath": bundle_rel,
        "authorityRefs": [authority],
    });
    assert_refused(&relay.raw(&as_chunk), "disjoint");
    assert_refused(
        &relay.raw(&put(
            "put-bundle",
            "node-a",
            &format!("./{bundle_rel}"),
            &bundle_bytes,
        )),
        "invalid artifact name",
    );
    // A chunk no eligible manifest names is refused.
    let stray = format!("assets/{}/0.chunk", "c".repeat(64));
    assert_refused(
        &relay.raw(&put("put-chunk", "node-a", &stray, b"stray")),
        "not named by an eligible bundle manifest",
    );
    // A manifest must describe its bundle and be signed by the device key.
    let body = |device: &str, scope: &str, generation: u64| {
        format!(
            r#"{{"schema":"mneme.aspen-bundle-manifest.v1","device":"{device}","relPath":"{bundle_rel}","sha256":"{}","bytes":{},"scopeHeads":[{{"scope":"{scope}","eligibilityGeneration":{generation},"headDigest":"{}"}}],"chunks":[]}}"#,
            sha256_hex(&bundle_bytes),
            bundle_bytes.len(),
            "e".repeat(64),
        )
    };
    let signed_put = |device: &str, body: &str, signature: String| {
        let mut request = put("put-bundle", device, &bundle_rel, &bundle_bytes);
        request["manifest"] = serde_json::json!({
            "body": serde_json::from_str::<serde_json::Value>(body).expect("body"),
            "signature": signature,
        });
        request
    };
    let secret: [u8; 32] = std::fs::read(cfg_a.join("mneme/exchange/devices/node-a.key"))
        .expect("device key")
        .try_into()
        .expect("32-byte key");
    let sign = |body: &str| {
        use ed25519_dalek::Signer as _;
        let mut message = b"mneme.aspen-bundle-manifest.v1\0".to_vec();
        message.extend_from_slice(body.as_bytes());
        ed25519_dalek::SigningKey::from_bytes(&secret)
            .sign(&message)
            .to_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let honest = body("node-a", "user:shared", 1);
    let tampered = body("node-a", "user:shared", 99);
    assert_refused(
        &relay.raw(&signed_put("node-a", &tampered, sign(&honest))),
        "signature does not verify",
    );
    // Signed heads that do not cover the bundle's scopes are refused.
    let uncovered = body("node-a", "user:other", 99);
    assert_refused(
        &relay.raw(&signed_put("node-a", &uncovered, sign(&uncovered))),
        "not covered by its manifest",
    );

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
    assert_refused(
        &relay.raw(&put("put-bundle", "node-q", &bundle_rel, &bundle_bytes)),
        "needs a signed manifest",
    );
    // A manifest no trusted key verifies is refused to a scoped peer, however
    // current it claims to be.
    let unverifiable = body("node-q", "user:shared", 99);
    assert_refused(
        &relay.raw(&signed_put("node-q", &unverifiable, "0".repeat(128))),
        "not verified by a currently trusted device key",
    );

    // Reaching the barrier's generation number proves nothing: generation 3
    // with this workspace's digest is a conflicting head behind barrier
    // generation 3 with digest `a`, and is refused.
    report(&["workspace", "barrier", path_text(&root_a)]);
    report(&["workspace", "barrier", path_text(&root_a)]);
    let conflicting = run_mneme_with_config(&cfg_a, &push_args).expect("conflicting push");
    assert!(!conflicting.status.success());
    assert!(
        String::from_utf8_lossy(&conflicting.stderr).contains("verifiable descendant"),
        "{}",
        String::from_utf8_lossy(&conflicting.stderr)
    );
    // And a higher generation cannot advance a lineage-free barrier.
    let unproven = refusal(&with(
        &target,
        &["--generation", "4", "--head-digest", &digest_b],
    ));
    assert!(
        unproven.contains("not a verifiable descendant"),
        "{unproven}"
    );
    let relisted = relay.raw(&list);
    assert_eq!(
        relisted["entries"].as_array().map_or(0, Vec::len),
        0,
        "{relisted}"
    );
}

#[test]
fn aspen_barriers_admit_only_the_barrier_head_or_a_proven_descendant() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_a = dir.path().join("ws-a");
    let root_c = dir.path().join("ws-c");
    let cfg_a = dir.path().join("cfg-a");
    std::fs::create_dir_all(&cfg_a).expect("cfg a");
    for (root, record, label) in [
        (&root_a, "66666666666666666666666666666661", "Lineage A"),
        (&root_c, "66666666666666666666666666666662", "Lineage C"),
    ] {
        let genesis = init_workspace(root);
        commit(
            root,
            &entity_command(
                &genesis,
                ("user", "shared"),
                (record, "77777777777777777777777777777771"),
                Label(label),
            ),
            &dir.path().join("seed.json"),
        );
    }
    let trusted = export_identity(&cfg_a, &root_a, &dir.path().join("first-export"));
    let authority = "ucan:sync";
    let sync_grant = grant(Grant {
        reference: authority,
        ops: "push,pull,barrier",
        scopes: "user:shared",
    });
    let relay = Relay::start(
        &dir.path().join("lineage.sock"),
        &dir.path().join("lineage-store"),
        &["--grant", &sync_grant, "--trusted-peer", &trusted],
    );
    let push = |root: &std::path::Path| {
        run_mneme_with_config(
            &cfg_a,
            &[
                "exchange",
                "aspen-push",
                path_text(root),
                "--socket",
                relay.socket(),
                "--device",
                "node-a",
                "--scope",
                "user:shared",
                "--authority-ref",
                authority,
            ],
        )
        .expect("push")
    };
    let publish = |root: &std::path::Path| {
        run_mneme(&[
            "exchange",
            "aspen-barrier",
            "--socket",
            relay.socket(),
            "--scope",
            "user:shared",
            "--authority-ref",
            authority,
            "--workspace",
            path_text(root),
        ])
    };
    let succeeded = |output: std::process::Output| {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&output.stdout).expect("JSON report")
    };
    let refused_with = |output: std::process::Output, detail: &str| {
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(detail), "expected {detail:?} in {stderr}");
    };

    // The barrier is this workspace's own head, with its lineage; that exact
    // head is admitted.
    succeeded(publish(&root_a));
    succeeded(push(&root_a));

    // A later head of the same history proves it descends from the barrier,
    // and the barrier may advance to it.
    commit(
        &root_a,
        &entity_command(
            &head_revision(&root_a),
            ("user", "shared"),
            (
                "66666666666666666666666666666663",
                "77777777777777777777777777777773",
            ),
            Label("Lineage A, later"),
        ),
        &dir.path().join("advance.json"),
    );
    report(&["workspace", "barrier", path_text(&root_a)]);
    let descendant = succeeded(push(&root_a));
    assert_eq!(descendant["ancestryProofs"], 1, "{descendant}");
    let advanced = succeeded(publish(&root_a));
    assert_eq!(advanced["result"]["advanced"], true, "{advanced}");

    // Another history, signed by the same trusted device key and carrying a
    // higher generation, neither descends from the barrier nor moves it.
    for _ in 0..4 {
        report(&["workspace", "barrier", path_text(&root_c)]);
    }
    refused_with(push(&root_c), "verifiable descendant");
    refused_with(publish(&root_c), "not a verifiable descendant");

    // The first bundle is now behind the advanced barrier; only the
    // descendant, which is the barrier head, stays eligible.
    let listed = relay.raw(&serde_json::json!({
        "schema": ENVELOPE,
        "op": "list-bundles",
        "device": "node-z",
        "authorityRefs": [authority],
    }));
    assert_eq!(
        listed["entries"].as_array().map(Vec::len),
        Some(1),
        "{listed}"
    );
    assert_eq!(listed["withheld"], 1, "{listed}");
}

/// Run `exchange export` for `node-a` and return its successful output.
fn export_output(
    config: &std::path::Path,
    root: &std::path::Path,
    folder: &std::path::Path,
) -> std::process::Output {
    let args = [
        "exchange",
        "export",
        path_text(root),
        path_text(folder),
        "--device",
        "node-a",
        "--scope",
        "user:shared",
    ];
    let identity = run_mneme_with_config(config, &args).expect("export");
    assert!(
        identity.status.success(),
        "{}",
        String::from_utf8_lossy(&identity.stderr)
    );
    identity
}

/// Export once so the device key exists; returns `node-a=<public key>`.
fn export_identity(
    config: &std::path::Path,
    root: &std::path::Path,
    folder: &std::path::Path,
) -> String {
    let identity: serde_json::Value =
        serde_json::from_slice(&export_output(config, root, folder).stdout).expect("export json");
    format!(
        "node-a={}",
        identity["publicKey"].as_str().expect("publicKey")
    )
}

#[test]
fn aspen_barrier_receipts_report_the_committed_barrier_and_refuse_lineage_replays() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("ws-a");
    let genesis = init_workspace(&root);
    commit(
        &root,
        &entity_command(
            &genesis,
            ("user", "shared"),
            (
                "66666666666666666666666666666665",
                "77777777777777777777777777777775",
            ),
            Label("Barrier receipt"),
        ),
        &dir.path().join("seed.json"),
    );
    let authority = "ucan:sync";
    let sync_grant = grant(Grant {
        reference: authority,
        ops: "barrier",
        scopes: "user:shared,user:other",
    });
    let relay = Relay::start(
        &dir.path().join("receipt.sock"),
        &dir.path().join("receipt-store"),
        &["--grant", &sync_grant],
    );
    let target = |scope: &'static str| {
        vec![
            "exchange",
            "aspen-barrier",
            "--socket",
            relay.socket(),
            "--scope",
            scope,
            "--authority-ref",
            authority,
        ]
    };
    let workspace = ["--workspace", path_text(&root)];

    // A lineage-carrying barrier records its lineage; replaying its head
    // without that lineage is refused, and the barrier keeps it.
    let lineaged = report(&with(&target("user:other"), &workspace));
    assert_eq!(lineaged["result"]["advanced"], true, "{lineaged}");
    let tree_size = lineaged["result"]["lineageTreeSize"].clone();
    assert!(
        tree_size.as_u64().is_some_and(|size| size > 0),
        "{lineaged}"
    );
    let generation = lineaged["result"]["eligibilityGeneration"]
        .as_u64()
        .expect("generation")
        .to_string();
    let digest = lineaged["result"]["headDigest"]
        .as_str()
        .expect("headDigest")
        .to_owned();
    let exact_head = [
        "--generation",
        generation.as_str(),
        "--head-digest",
        digest.as_str(),
    ];
    let dropped = refusal(&with(&target("user:other"), &exact_head));
    assert!(dropped.contains("lineage (none) differs"), "{dropped}");
    let replayed = report(&with(&target("user:other"), &workspace));
    assert_eq!(replayed["result"]["advanced"], false, "{replayed}");
    assert_eq!(
        replayed["result"]["lineageTreeSize"], tree_size,
        "{replayed}"
    );
    let kept = report(&target("user:other"));
    assert_eq!(
        kept["result"]["barrier"]["lineage"]["treeSize"], tree_size,
        "{kept}"
    );

    // A lineage-free barrier at the very same head: an exact-head write that
    // now carries a lineage is refused rather than reported with a lineage
    // the relay never stored.
    let bare = report(&with(&target("user:shared"), &exact_head));
    assert_eq!(bare["result"]["advanced"], true, "{bare}");
    assert!(bare["result"]["lineageTreeSize"].is_null(), "{bare}");
    let upgraded = refusal(&with(&target("user:shared"), &workspace));
    assert!(upgraded.contains("conflicting barrier"), "{upgraded}");
    assert!(upgraded.contains("differs"), "{upgraded}");
    let repeated = report(&with(&target("user:shared"), &exact_head));
    assert_eq!(repeated["result"]["advanced"], false, "{repeated}");
    assert!(
        repeated["result"]["lineageTreeSize"].is_null(),
        "{repeated}"
    );
    let inspected = report(&target("user:shared"));
    assert!(
        inspected["result"]["barrier"]["lineage"].is_null(),
        "{inspected}"
    );
}

#[test]
fn aspen_relay_withdraws_bundles_whose_verifying_key_is_no_longer_trusted() {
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
                "66666666666666666666666666666664",
                "77777777777777777777777777777774",
            ),
            Label("Rotated key"),
        ),
        &dir.path().join("seed.json"),
    );
    let trusted = export_identity(&cfg_a, &root_a, &dir.path().join("first-export"));
    let authority = "ucan:sync";
    let sync_grant = grant(Grant {
        reference: authority,
        ops: "push,pull",
        scopes: "user:shared",
    });
    let socket = dir.path().join("trust.sock");
    let store = dir.path().join("trust-store");
    let list = serde_json::json!({
        "schema": ENVELOPE,
        "op": "list-bundles",
        "device": "node-z",
        "authorityRefs": [authority],
    });
    let (bundle_rel, bundle_bytes, scope_heads) = {
        let relay = Relay::start(
            &socket,
            &store,
            &["--grant", &sync_grant, "--trusted-peer", &trusted],
        );
        let pushed = run_mneme_with_config(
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
                authority,
            ],
        )
        .expect("push");
        assert!(
            pushed.status.success(),
            "{}",
            String::from_utf8_lossy(&pushed.stderr)
        );
        let pushed: serde_json::Value = serde_json::from_slice(&pushed.stdout).expect("push json");
        let listed = relay.raw(&list);
        assert_eq!(listed["entries"].as_array().map(Vec::len), Some(1));
        let bundle_rel = listed["entries"][0]["relPath"]
            .as_str()
            .expect("relPath")
            .to_owned();
        let fetched = relay.raw(&serde_json::json!({
            "schema": ENVELOPE,
            "op": "get-bundle",
            "device": "node-a",
            "relPath": bundle_rel,
            "authorityRefs": [authority],
        }));
        assert_eq!(fetched["decision"], "admitted", "{fetched}");
        let bytes = mneme_core::base64::decode(fetched["bytesBase64"].as_str().expect("bytes"))
            .expect("base64");
        (bundle_rel, bytes, pushed["scopeHeads"].clone())
    };
    // The same bytes re-uploaded under a keyless device entry, as explicit
    // legacy exchange allows for never-verified bundles.
    let keyless_reput = |device: &str| {
        serde_json::json!({
            "schema": ENVELOPE,
            "op": "put-bundle",
            "device": device,
            "relPath": bundle_rel,
            "sha256": sha256_hex(&bundle_bytes),
            "bytesBase64": mneme_core::base64::encode(&bundle_bytes),
            "manifest": {
                "body": {
                    "schema": "mneme.aspen-bundle-manifest.v1",
                    "device": device,
                    "relPath": bundle_rel,
                    "sha256": sha256_hex(&bundle_bytes),
                    "bytes": bundle_bytes.len(),
                    "scopeHeads": scope_heads,
                    "chunks": [],
                },
                "signature": "0".repeat(128),
            },
        })
    };
    let legacy_list = serde_json::json!({
        "schema": ENVELOPE,
        "op": "list-bundles",
        "device": "node-z",
    });
    // Restarted with the device key rotated, then removed: the bundle the old
    // key verified is withheld, never served on a stale verification, and
    // its bytes stay withdrawn under every other device entry too, even for
    // explicit legacy exchange.
    let rotated_key = ed25519_dalek::SigningKey::from_bytes(&[7_u8; 32])
        .verifying_key()
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let rotated = format!("node-a={rotated_key}");
    for extra in [
        vec![
            "--grant",
            sync_grant.as_str(),
            "--trusted-peer",
            &rotated,
            "--legacy-unauthenticated-exchange",
        ],
        vec![
            "--grant",
            sync_grant.as_str(),
            "--legacy-unauthenticated-exchange",
        ],
    ] {
        let relay = Relay::start(&socket, &store, &extra);
        let listed = relay.raw(&list);
        assert_eq!(
            listed["entries"].as_array().map_or(0, Vec::len),
            0,
            "{listed}"
        );
        assert_eq!(listed["withheld"], 1, "{listed}");
        for device in ["node-b", "node-c"] {
            assert_refused(&relay.raw(&keyless_reput(device)), "no longer trusts");
        }
        let legacy = relay.raw(&legacy_list);
        assert_eq!(
            legacy["entries"].as_array().map_or(0, Vec::len),
            0,
            "{legacy}"
        );
    }
    // Bytes no key ever verified remain the explicit legacy path.
    let relay = Relay::start(
        &socket,
        &store,
        &[
            "--grant",
            sync_grant.as_str(),
            "--legacy-unauthenticated-exchange",
        ],
    );
    let mut unrelated = keyless_reput("node-b");
    let other_bytes = b"never verified".to_vec();
    let other_rel = format!(
        "{}.json",
        mneme_core::ContentDigest::of_source_bytes(&other_bytes).to_hex()
    );
    unrelated["relPath"] = serde_json::json!(other_rel);
    unrelated["sha256"] = serde_json::json!(sha256_hex(&other_bytes));
    unrelated["bytesBase64"] = serde_json::json!(mneme_core::base64::encode(&other_bytes));
    unrelated["manifest"]["body"]["relPath"] = serde_json::json!(other_rel);
    unrelated["manifest"]["body"]["sha256"] = serde_json::json!(sha256_hex(&other_bytes));
    unrelated["manifest"]["body"]["bytes"] = serde_json::json!(other_bytes.len());
    let admitted = relay.raw(&unrelated);
    assert_eq!(admitted["decision"], "admitted", "{admitted}");
}

#[test]
fn aspen_relay_never_reinitializes_a_lost_store() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = dir.path().join("store");
    let socket = dir.path().join("relay.sock");
    drop(Relay::start(&socket, &store, &[]));
    std::fs::remove_dir_all(store.join(".aspen-relay")).expect("lose relay directory");
    let lost = serve_refusal(&socket, &store, &[]);
    assert!(lost.contains("not initialized"), "{lost}");
    assert!(!store.join(".aspen-relay").exists());
    let never = serve_refusal(&socket, &dir.path().join("never-initialized"), &[]);
    assert!(never.contains("aspen-init-store"), "{never}");
}

const LAB_INPUTS: &str = r#"{"schema":"memory-lab.inputs.v1","suite_id":"s1","target_repo":"OnixResearch/mneme","target_rev":"b274a31000000000000000000000000000000000"}"#;
const LAB_RESULTS: &str = r#"{"schema":"memory-lab.report.v1","suite_id":"s1","outcome":"verified","arms":[{"name":"a","passed":true}]}"#;

/// Write the lab run whose summary is large enough to travel as chunks.
fn write_lab_run(dir: &std::path::Path) -> std::path::PathBuf {
    let run = dir.join("lab-run");
    std::fs::create_dir_all(&run).expect("run dir");
    std::fs::write(run.join("inputs.json"), LAB_INPUTS).expect("inputs");
    std::fs::write(run.join("results.json"), LAB_RESULTS).expect("results");
    let summary = (0..45_000)
        .map(|line| format!("line {line} of filler text for an asset\n"))
        .collect::<String>();
    std::fs::write(run.join("summary.md"), format!("# big\n{summary}")).expect("summary");
    std::fs::write(run.join("COMPLETE"), "").expect("complete");
    run
}

/// Ingest a lab run whose summary is large enough to travel as chunks.
fn seed_large_asset(dir: &std::path::Path, root: &std::path::Path) {
    let run = write_lab_run(dir);
    let lock = dir.join("flake.lock");
    std::fs::write(&lock, r#"{"nodes":{"root":{}},"version":7}"#).expect("lock");
    report(&[
        "lab",
        "ingest",
        path_text(root),
        path_text(&run),
        "--lab",
        "memory-lab",
        "--flake-lock",
        path_text(&lock),
        "--scope",
        "user:shared",
    ]);
}

#[test]
fn aspen_chunks_travel_only_with_an_eligible_verified_bundle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_a = dir.path().join("ws-a");
    let root_b = dir.path().join("ws-b");
    let cfg_a = dir.path().join("cfg-a");
    let cfg_b = dir.path().join("cfg-b");
    std::fs::create_dir_all(&cfg_a).expect("cfg a");
    std::fs::create_dir_all(&cfg_b).expect("cfg b");
    init_workspace(&root_a);
    init_workspace(&root_b);
    seed_large_asset(dir.path(), &root_a);
    let identity = run_mneme_with_config(
        &cfg_a,
        &[
            "exchange",
            "export",
            path_text(&root_a),
            path_text(&dir.path().join("first-export")),
            "--device",
            "node-a",
            "--scope",
            "user:shared",
        ],
    )
    .expect("export");
    let identity: serde_json::Value =
        serde_json::from_slice(&identity.stdout).expect("export json");
    let public_key = identity["publicKey"]
        .as_str()
        .expect("publicKey")
        .to_owned();
    let authority = "ucan:sync";
    let sync_grant = grant(Grant {
        reference: authority,
        ops: "push,pull,barrier",
        scopes: "user:shared",
    });
    let trusted = format!("node-a={public_key}");
    let relay = Relay::start(
        &dir.path().join("chunks.sock"),
        &dir.path().join("chunks-store"),
        &["--grant", &sync_grant, "--trusted-peer", &trusted],
    );

    let pushed = run_mneme_with_config(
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
            authority,
        ],
    )
    .expect("push");
    assert!(
        pushed.status.success(),
        "{}",
        String::from_utf8_lossy(&pushed.stderr)
    );
    let pushed: serde_json::Value = serde_json::from_slice(&pushed.stdout).expect("push json");
    assert_eq!(pushed["bundlesPushed"], 1, "{pushed}");
    assert_eq!(pushed["chunksPushed"], 2, "{pushed}");
    let list = serde_json::json!({
        "schema": ENVELOPE,
        "op": "list-bundles",
        "device": "node-b",
        "authorityRefs": [authority],
    });
    let listed = relay.raw(&list);
    let entries = listed["entries"].as_array().expect("entries").clone();
    assert_eq!(entries.len(), 3, "{listed}");
    let chunk_rel = entries
        .iter()
        .filter_map(|entry| entry["relPath"].as_str())
        .find(|rel| rel.starts_with("assets/"))
        .expect("a chunk entry")
        .to_owned();
    // A manifest-named chunk with other bytes is not the named chunk.
    let forged = b"forged chunk";
    assert_refused(
        &relay.raw(&serde_json::json!({
            "schema": ENVELOPE,
            "op": "put-chunk",
            "device": "node-a",
            "relPath": chunk_rel,
            "sha256": sha256_hex(forged),
            "bytesBase64": mneme_core::base64::encode(forged),
            "authorityRefs": [authority],
        })),
        "not named by an eligible bundle manifest",
    );

    let trust = run_mneme_with_config(
        &cfg_b,
        &[
            "exchange",
            "trust",
            "--issuer",
            "node-a",
            "--public-key",
            &public_key,
            "--scope",
            "user:shared",
        ],
    )
    .expect("trust");
    assert!(
        trust.status.success(),
        "{}",
        String::from_utf8_lossy(&trust.stderr)
    );
    let pulled = run_mneme_with_config(
        &cfg_b,
        &[
            "exchange",
            "aspen-pull",
            path_text(&root_b),
            "--socket",
            relay.socket(),
            "--device",
            "node-b",
            "--authority-ref",
            authority,
        ],
    )
    .expect("pull");
    assert!(
        pulled.status.success(),
        "{}",
        String::from_utf8_lossy(&pulled.stderr)
    );
    let pulled: serde_json::Value = serde_json::from_slice(&pulled.stdout).expect("pull json");
    assert_eq!(pulled["filesFetched"], 3, "{pulled}");
    assert_eq!(
        pulled["import"]["pendingAssets"].as_array().map(Vec::len),
        Some(0),
        "{pulled}"
    );

    // Behind a newer barrier the bundle and both of its chunks are withheld.
    report(&[
        "exchange",
        "aspen-barrier",
        "--socket",
        relay.socket(),
        "--scope",
        "user:shared",
        "--authority-ref",
        authority,
        "--generation",
        "9",
        "--head-digest",
        &"a".repeat(64),
    ]);
    let fenced = relay.raw(&list);
    assert_eq!(
        fenced["entries"].as_array().map_or(0, Vec::len),
        0,
        "{fenced}"
    );
    assert_eq!(fenced["withheld"], 3, "{fenced}");
    assert_refused(
        &relay.raw(&serde_json::json!({
            "schema": ENVELOPE,
            "op": "get-chunk",
            "device": "node-a",
            "relPath": chunk_rel,
            "authorityRefs": [authority],
        })),
        "not named by an eligible bundle manifest",
    );
}

#[test]
fn aspen_relay_owns_its_store_and_socket_exclusively_and_never_forgets_state() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = dir.path().join("store");
    let socket = dir.path().join("relay.sock");
    let relay = Relay::start(&socket, &store, &[]);

    // A second relay may not share the store, nor take over a live socket.
    let shared_store = serve_refusal(&dir.path().join("other.sock"), &store, &[]);
    assert!(shared_store.contains("locked"), "{shared_store}");
    let live = serve_refusal(&socket, &dir.path().join("store-2"), &[]);
    assert!(live.contains("live relay"), "{live}");
    // Something that is not a socket is never removed to make room.
    let occupied = dir.path().join("occupied");
    std::fs::write(&occupied, b"keep me").expect("occupied file");
    let not_socket = serve_refusal(&occupied, &dir.path().join("store-3"), &[]);
    assert!(not_socket.contains("not a socket"), "{not_socket}");
    assert_eq!(std::fs::read(&occupied).expect("occupied"), b"keep me");

    // A stale socket of this user is replaced on restart.
    drop(relay);
    let restarted = Relay::start(&socket, &store, &[]);
    drop(restarted);

    // Losing the state document is refused, never read as "no barriers".
    std::fs::remove_file(store.join(".aspen-relay/state.json")).expect("remove state");
    let lost = serve_refusal(&socket, &store, &[]);
    assert!(lost.contains("lost"), "{lost}");
}

#[test]
fn aspen_relay_enforces_signed_bundle_workspace_head_commitment() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root_a = dir.path().join("ws-a");
    let cfg_a = dir.path().join("cfg-a");
    std::fs::create_dir_all(&cfg_a).expect("cfg a");
    let genesis_a = init_workspace(&root_a);
    commit(
        &root_a,
        &entity_command(
            &genesis_a,
            ("user", "shared"),
            (
                "88888888888888888888888888888881",
                "99999999999999999999999999999991",
            ),
            Label("Head-bound bundle record"),
        ),
        &dir.path().join("seed-head.json"),
    );

    // Export once through `exchange export` so we get the device identity and real signed bundle.
    let export_dir = dir.path().join("export-out");
    let exported = run_mneme_with_config(
        &cfg_a,
        &[
            "exchange",
            "export",
            path_text(&root_a),
            path_text(&export_dir),
            "--device",
            "node-a",
            "--scope",
            "user:shared",
        ],
    )
    .expect("export");
    assert!(
        exported.status.success(),
        "{}",
        String::from_utf8_lossy(&exported.stderr)
    );
    let export_json: serde_json::Value =
        serde_json::from_slice(&exported.stdout).expect("export json");
    let pubkey = export_json["publicKey"].as_str().expect("publicKey");
    let bundle_path = std::path::PathBuf::from(export_json["bundle"].as_str().expect("bundle"));
    let bundle_rel = bundle_path
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .expect("bundle filename")
        .to_owned();
    let bundle_bytes = std::fs::read(&bundle_path).expect("bundle bytes");
    let trusted = format!("node-a={pubkey}");
    let authority = "ucan:head-bind";
    let sync_grant = grant(Grant {
        reference: authority,
        ops: "push,pull,barrier",
        scopes: "user:shared",
    });
    let relay = Relay::start(
        &dir.path().join("head.sock"),
        &dir.path().join("head-store"),
        &["--grant", &sync_grant, "--trusted-peer", &trusted],
    );

    // Honest push through `aspen-push` succeeds with verified WorkspaceHeadCommitment.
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
            authority,
        ],
    )
    .expect("aspen-push");
    assert!(
        push.status.success(),
        "honest aspen-push failed: {}",
        String::from_utf8_lossy(&push.stderr)
    );

    // A device-signed manifest claiming a different headDigest or generation for
    // the genuine signed bundle must be refused because the bundle itself commits
    // to its real WorkspaceHeadCommitment.
    let secret: [u8; 32] = std::fs::read(cfg_a.join("mneme/exchange/devices/node-a.key"))
        .expect("device key")
        .try_into()
        .expect("32-byte key");
    let sign_manifest = |body: &str| {
        use ed25519_dalek::Signer as _;
        let mut message = b"mneme.aspen-bundle-manifest.v1\0".to_vec();
        message.extend_from_slice(body.as_bytes());
        ed25519_dalek::SigningKey::from_bytes(&secret)
            .sign(&message)
            .to_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let forged_body = format!(
        r#"{{"schema":"mneme.aspen-bundle-manifest.v1","device":"node-a","relPath":"{bundle_rel}","sha256":"{}","bytes":{},"scopeHeads":[{{"scope":"user:shared","eligibilityGeneration":99,"headDigest":"{}"}}],"chunks":[]}}"#,
        sha256_hex(&bundle_bytes),
        bundle_bytes.len(),
        "f".repeat(64),
    );
    let forged_put = serde_json::json!({
        "schema": ENVELOPE,
        "op": "put-bundle",
        "device": "node-a",
        "relPath": bundle_rel,
        "authorityRefs": [authority],
        "sha256": sha256_hex(&bundle_bytes),
        "bytesBase64": mneme_core::base64::encode(&bundle_bytes),
        "manifest": {
            "body": serde_json::from_str::<serde_json::Value>(&forged_body).expect("body json"),
            "signature": sign_manifest(&forged_body),
        },
    });
    assert_refused(&relay.raw(&forged_put), "workspace head commitment");
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest as _;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
