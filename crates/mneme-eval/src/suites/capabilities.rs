//! Deterministic offline acceptance suites for sync/RBSR/concap, code-indexing,
//! identifier-ingest/derived-acquisition/pages-convert, miner contract,
//! Global-Workspace budgets, and Cluster Graph Explorer bounds.

use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

const FIXED_TIME_NANOS: i64 = 30_000;
const RECORD_SCHEMA_VERSION: u32 = 5;
const REVISION_OFFSET: u8 = 0x40;
const READY_POLL_ATTEMPTS: usize = 120;
const READY_POLL_SLEEP_MS: u64 = 50;
const SERVE_MAX_SECONDS: &str = "15";
const MOCK_HTTP_BUF_BYTES: usize = 4096;
const PDF_SOURCE_SEED: u8 = 0xa1;
const MINER_SOURCE_SEED: u8 = 40;
const MINER_ENTITY_SEED: u8 = 41;
const MINER_ASSERTION_SEED: u8 = 42;
const MINER_EVIDENCE_SEED: u8 = 43;
const MINER_REV_OFFSET: u8 = 10;
const CLUSTER_ENTITY_COUNT: usize = 6;
const CLUSTER_CAP_NODES: u32 = 3;
const CLUSTER_CAP_EDGES: u32 = 2;
const CLUSTER_FULL_NODES: u32 = 20;
const CLUSTER_FULL_EDGES: u32 = 20;
const CLUSTER_ENTITY_BASE: u8 = 0xb1;
const CLUSTER_REL_BASE: u8 = 0xc1;
const GW_MAX_ITEMS_TIGHT: usize = 2;
const GW_MAX_BYTES_CEILING: usize = 4096;
const ZIP_MAGIC_PREFIX: &[u8; 4] = b"PK\x03\x04";

const ARXIV_ATOM_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
  <entry>
    <id>http://arxiv.org/abs/2611.18859v1</id>
    <published>2026-11-24T18:00:00Z</published>
    <title>Memo: Deterministic Memory &amp; Recall</title>
    <summary>We present Memo, a deterministic memory system.</summary>
    <author><name>Alice Quek</name></author>
    <author><name>Bob Smith</name></author>
    <link title="pdf" href="https://arxiv.org/pdf/2611.18859v1" rel="related" type="application/pdf"/>
  </entry>
</feed>"#;

/// Execute `sync/p2p` covering `concap` delegation/attenuation/revocation CRDTs,
/// loopback Iroh sync, and RBSR reconciliation convergence.
pub fn sync_p2p(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "sync/p2p", "iroh-p2p-sync", |case| {
        match case.id.as_str() {
            "concap-grant-delegate-revoke-and-merge" => concap_grant_delegate_revoke_and_merge(),
            "iroh-loopback-sync-and-rbsr-convergence" => iroh_loopback_sync_and_rbsr(),
            other => Err(format!("unknown sync/p2p case {other}")),
        }
    })
}

/// Execute `code/indexing` covering tree-sitter symbol/relation extraction and
/// incremental `git diff` indexing confluence.
pub fn code_indexing(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "code/indexing",
        "code-indexing",
        |case| match case.id.as_str() {
            "code-index-extracts-symbols-and-incremental-diff" => {
                code_index_symbols_and_incremental()
            }
            other => Err(format!("unknown code/indexing case {other}")),
        },
    )
}

/// Execute `ingest/acquisition` covering offline identifier ingest,
/// `derived` acquisition provenance, and `pages convert`.
pub fn ingest_acquisition(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "ingest/acquisition",
        "identifier-ingest",
        |case| match case.id.as_str() {
            "identifier-ingest-offline-derived-provenance" => {
                identifier_ingest_and_derived_source()
            }
            "pages-convert-synthetic-pdf-derived-provenance" => pages_convert_synthetic_pdf(),
            other => Err(format!("unknown ingest/acquisition case {other}")),
        },
    )
}

/// Execute `workspace/miner` covering the external miner proposal contract,
/// non-promotion, path containment, and record-count budgets.
pub fn miner_contract(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "workspace/miner",
        "miner-contract",
        |case| match case.id.as_str() {
            "miner-run-commits-proposed-and-enforces-budgets" => miner_run_and_budget_enforcement(),
            other => Err(format!("unknown workspace/miner case {other}")),
        },
    )
}

/// Execute `memory/global-workspace` covering provisional consolidation
/// isolation, explicit promotion, and hard item/byte ceilings.
pub fn global_workspace(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "memory/global-workspace",
        "global-workspace",
        |case| match case.id.as_str() {
            "global-workspace-query-respects-claim-and-byte-budgets" => global_workspace_budgets(),
            other => Err(format!("unknown memory/global-workspace case {other}")),
        },
    )
}

/// Execute `ui/cluster-graph` covering Cluster Graph Explorer node/edge caps,
/// honest coverage reporting, and read-only node/edge inspection.
pub fn cluster_graph(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(
        fixtures,
        "ui/cluster-graph",
        "cluster-graph-explorer",
        |case| match case.id.as_str() {
            "cluster-graph-bounds-and-inspection" => cluster_graph_bounds_and_inspection(),
            other => Err(format!("unknown ui/cluster-graph case {other}")),
        },
    )
}

fn path_str(path: &std::path::Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("non-utf8 path: {}", path.display()))
}

fn run_cli_raw(args: &[&str]) -> Result<std::process::Output, String> {
    let bin = super::metamorphic::codeindex::cli_binary()?;
    std::process::Command::new(bin)
        .args(args)
        .output()
        .map_err(|error| format!("failed to run mneme {}: {error}", args.join(" ")))
}

fn run_cli_json(args: &[&str]) -> Result<serde_json::Value, String> {
    let output = run_cli_raw(args)?;
    if !output.status.success() {
        return Err(format!(
            "mneme {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("invalid JSON from mneme {}: {error}", args.join(" ")))
}

fn run_git(repo: &std::path::Path, args: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|error| format!("git {} failed: {error}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "git {} exited with error: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn cluster_query_default() -> mneme_desktop::model::cluster::ClusterQuery {
    mneme_desktop::model::cluster::ClusterQuery {
        mode: mneme_desktop::model::cluster::ClusterMode::Clusters,
        center: None,
        depth: mneme_desktop::model::cluster::CLUSTER_DEFAULT_DEPTH,
        max_nodes: mneme_desktop::model::cluster::CLUSTER_DEFAULT_NODES,
        max_edges: mneme_desktop::model::cluster::CLUSTER_DEFAULT_EDGES,
        filter_text: String::new(),
        relation_type: None,
        cluster_filter: None,
        grouping: mneme_desktop::model::cluster::ClusterGrouping::Component,
        epistemic: mneme_desktop::model::cluster::EpistemicFilter::AllActive,
        leiden_resolution: mneme_desktop::model::leiden::LeidenResolution::Balanced,
    }
}

fn init_populated_workspace(
    root: &std::path::Path,
    temp_parent: &std::path::Path,
) -> Result<(), String> {
    let root_str = path_str(root)?;
    let init = run_cli_json(&["workspace", "init", root_str])?;
    let base = init["revision"]
        .as_str()
        .ok_or_else(|| "workspace init missing revision".to_owned())?;
    let records: Vec<serde_json::Value> = mneme_core::fixtures::fixture_batch()
        .iter()
        .map(|record| mneme_core::encode_value(&record.to_value()))
        .collect();
    let source = mneme_core::base64::encode(mneme_core::fixtures::SOURCE_TEXT.as_bytes());
    let cmd = serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base,
        "actor": "eval-sync",
        "scope": { "class": "project", "local": "cedar" },
        "idempotencyKey": "eval-sync-seed",
        "records": records,
        "sourceBlobs": [{ "bytes": source, "mediaType": "text/asciidoc" }],
    });
    let cmd_file = temp_parent.join("seed-commit.json");
    let encoded = serde_json::to_string(&cmd).map_err(|error| error.to_string())?;
    std::fs::write(&cmd_file, encoded).map_err(|error| error.to_string())?;
    let _committed = run_cli_json(&["workspace", "commit", root_str, path_str(&cmd_file)?])?;
    Ok(())
}

fn concap_grant_delegate_revoke_and_merge() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root_a = dir.path().join("node-a");
    let root_b = dir.path().join("node-b");
    let root_c = dir.path().join("node-c");
    let a_str = path_str(&root_a)?;
    let b_str = path_str(&root_b)?;
    let c_str = path_str(&root_c)?;

    let _ = run_cli_json(&["workspace", "init", a_str])?;
    let _ = run_cli_json(&["workspace", "init", b_str])?;
    let _ = run_cli_json(&["workspace", "init", c_str])?;

    let id_b = run_cli_json(&["sync", "identity", b_str])?;
    let node_b = id_b["nodeId"]
        .as_str()
        .ok_or_else(|| "missing nodeId for B".to_owned())?
        .to_owned();
    let id_c = run_cli_json(&["sync", "identity", c_str])?;
    let node_c = id_c["nodeId"]
        .as_str()
        .ok_or_else(|| "missing nodeId for C".to_owned())?
        .to_owned();

    let cap_ab = dir.path().join("cap-ab.json");
    let cap_bc = dir.path().join("cap-bc.json");
    let rev_export = dir.path().join("revocations.json");

    let grant = run_cli_json(&[
        "sync",
        "cap",
        "grant",
        a_str,
        "--peer",
        &node_b,
        "--scope",
        "scope:*",
        "--authority",
        "sync-push",
        "--ttl-secs",
        "600",
        "--max-depth",
        "2",
        "--label",
        "eval-root",
        "--out",
        path_str(&cap_ab)?,
    ])?;
    let root_token_id = grant["tokenId"]
        .as_str()
        .ok_or_else(|| "grant missing tokenId".to_owned())?
        .to_owned();

    // B attenuates capability to SyncPull on project:cedar for C.
    let delegated = run_cli_json(&[
        "sync",
        "cap",
        "delegate",
        b_str,
        "--token",
        path_str(&cap_ab)?,
        "--peer",
        &node_c,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-pull",
        "--ttl-secs",
        "300",
        "--max-depth",
        "1",
        "--out",
        path_str(&cap_bc)?,
    ])?;
    if delegated["depth"].as_u64() != Some(2) {
        return Err(format!("expected delegated depth 2, got {delegated}"));
    }

    // Escalation attempts (SyncPull -> SyncPush or project:cedar -> scope:*) MUST fail closed.
    let esc_auth = run_cli_raw(&[
        "sync",
        "cap",
        "delegate",
        c_str,
        "--token",
        path_str(&cap_bc)?,
        "--peer",
        &node_b,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-push",
    ])?;
    if esc_auth.status.success() {
        return Err("authority escalation must fail closed".to_owned());
    }
    let esc_scope = run_cli_raw(&[
        "sync",
        "cap",
        "delegate",
        c_str,
        "--token",
        path_str(&cap_bc)?,
        "--peer",
        &node_b,
        "--scope",
        "scope:*",
        "--authority",
        "read-only",
    ])?;
    if esc_scope.status.success() {
        return Err("scope escalation must fail closed".to_owned());
    }

    // Revoke root token on A, export tombstones, and merge into C deterministically.
    let _revoked = run_cli_json(&[
        "sync",
        "cap",
        "revoke",
        a_str,
        "--token-id",
        &root_token_id,
        "--reason",
        "eval revocation check",
        "--out",
        path_str(&rev_export)?,
    ])?;
    let list_a = run_cli_json(&["sync", "cap", "list", a_str])?;
    if list_a["capabilities"][0]["revoked"] != serde_json::Value::Bool(true) {
        return Err(format!("expected root token marked revoked, got {list_a}"));
    }
    let merged = run_cli_json(&[
        "sync",
        "cap",
        "merge-revocations",
        c_str,
        "--from",
        path_str(&rev_export)?,
    ])?;
    if merged["revocationCount"].as_u64() != Some(1) {
        return Err(format!(
            "expected revocationCount 1 after CRDT merge, got {merged}"
        ));
    }
    // Idempotent re-merge keeps count at 1.
    let merged_again = run_cli_json(&[
        "sync",
        "cap",
        "merge-revocations",
        c_str,
        "--from",
        path_str(&rev_export)?,
    ])?;
    if merged_again["revocationCount"].as_u64() != Some(1) {
        return Err(format!(
            "re-merging identical revocations must be idempotent, got {merged_again}"
        ));
    }
    Ok(())
}

fn spawn_offline_sync_server(
    source_str: &str,
    ready_file: &std::path::Path,
) -> Result<(std::process::Child, String), String> {
    let bin = super::metamorphic::codeindex::cli_binary()?;
    let mut child = std::process::Command::new(bin)
        .args([
            "sync",
            "serve",
            source_str,
            "--scope",
            "project:cedar",
            "--discovery",
            "offline",
            "--max-seconds",
            SERVE_MAX_SECONDS,
            "--ready-file",
            path_str(ready_file)?,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("failed to spawn sync serve: {error}"))?;

    for _ in 0..READY_POLL_ATTEMPTS {
        if let Ok(text) = std::fs::read_to_string(ready_file)
            && let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(addr) = parsed["addrs"]
                .as_array()
                .and_then(|arr| arr.first())
                .and_then(serde_json::Value::as_str)
        {
            return Ok((child, addr.to_owned()));
        }
        std::thread::sleep(std::time::Duration::from_millis(READY_POLL_SLEEP_MS));
    }
    if let Err(error) = child.kill() {
        return Err(format!(
            "sync serve did not write ready file within timeout; failed to stop server: {error}"
        ));
    }
    if let Err(error) = child.wait() {
        return Err(format!(
            "sync serve did not write ready file within timeout; failed to reap server: {error}"
        ));
    }
    Err("sync serve did not write ready file within timeout".to_owned())
}

fn iroh_loopback_sync_and_rbsr() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let source = dir.path().join("source");
    let dest = dir.path().join("dest");
    let source_str = path_str(&source)?;
    let dest_str = path_str(&dest)?;

    init_populated_workspace(&source, dir.path())?;
    let _ = run_cli_json(&["workspace", "init", dest_str])?;

    let id_a = run_cli_json(&["sync", "identity", source_str])?;
    let node_a = id_a["nodeId"]
        .as_str()
        .ok_or_else(|| "missing source nodeId".to_owned())?
        .to_owned();
    let id_b = run_cli_json(&["sync", "identity", dest_str])?;
    let node_b = id_b["nodeId"]
        .as_str()
        .ok_or_else(|| "missing dest nodeId".to_owned())?
        .to_owned();

    // Deny-by-default before capability grant or allowlist.
    let denied = run_cli_raw(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ])?;
    if denied.status.success() {
        return Err("sync pull without authorization must fail closed".to_owned());
    }

    let cap_path = dir.path().join("cap-pull.json");
    let grant = run_cli_json(&[
        "sync",
        "cap",
        "grant",
        source_str,
        "--peer",
        &node_b,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-pull",
        "--ttl-secs",
        "300",
        "--max-depth",
        "0",
        "--out",
        path_str(&cap_path)?,
    ])?;
    let token_id = grant["tokenId"]
        .as_str()
        .ok_or_else(|| "cap grant missing tokenId".to_owned())?
        .to_owned();

    let ready_1 = dir.path().join("ready-1.json");
    let (mut serve_1, addr_1) = spawn_offline_sync_server(source_str, &ready_1)?;

    let pull_1 = run_cli_json(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--cap",
        path_str(&cap_path)?,
        "--peer-addr",
        &addr_1,
        "--discovery",
        "offline",
    ]);
    let pull_2 = run_cli_json(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--cap",
        path_str(&cap_path)?,
        "--peer-addr",
        &addr_1,
        "--discovery",
        "offline",
    ]);
    serve_1
        .kill()
        .map_err(|error| format!("failed to stop first sync server: {error}"))?;
    serve_1
        .wait()
        .map_err(|error| format!("failed to reap first sync server: {error}"))?;

    let pull_1_json = pull_1?;
    if pull_1_json["verifyHealthy"] != serde_json::Value::Bool(true) {
        return Err(format!("initial sync pull not healthy: {pull_1_json}"));
    }
    let pull_2_json = pull_2?;
    if pull_2_json["disposition"].as_str() != Some("already-up-to-date") {
        return Err(format!(
            "second sync pull should converge as already-up-to-date, got {pull_2_json}"
        ));
    }

    // Revoke token and verify subsequent loopback pull is blocked.
    let rev_file = dir.path().join("revoked.json");
    let _ = run_cli_json(&[
        "sync",
        "cap",
        "revoke",
        source_str,
        "--token-id",
        &token_id,
        "--reason",
        "revoke-eval",
        "--out",
        path_str(&rev_file)?,
    ])?;
    let ready_2 = dir.path().join("ready-2.json");
    let (mut serve_2, addr_2) = spawn_offline_sync_server(source_str, &ready_2)?;
    let blocked = run_cli_raw(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        &node_a,
        "--scope",
        "project:cedar",
        "--cap",
        path_str(&cap_path)?,
        "--peer-addr",
        &addr_2,
        "--discovery",
        "offline",
    ]);
    serve_2
        .kill()
        .map_err(|error| format!("failed to stop second sync server: {error}"))?;
    serve_2
        .wait()
        .map_err(|error| format!("failed to reap second sync server: {error}"))?;
    let blocked_out = blocked?;
    if blocked_out.status.success() {
        return Err("revoked capability token must be rejected during sync pull".to_owned());
    }
    Ok(())
}

fn run_code_index(
    vault: &std::path::Path,
    repo: &std::path::Path,
) -> Result<serde_json::Value, String> {
    run_cli_json(&[
        "code",
        "index",
        path_str(vault)?,
        path_str(repo)?,
        "--scope",
        "project:code",
        "--repo",
        "eval-code-repo",
    ])
}

fn code_index_symbols_and_incremental() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let repo = dir.path().join("repo");
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(repo.join("src")).map_err(|error| error.to_string())?;

    let _ = run_git(&repo, &["init", "-q"])?;
    let _ = run_git(&repo, &["config", "user.email", "eval@mneme.local"])?;
    let _ = run_git(&repo, &["config", "user.name", "Mneme Eval"])?;

    std::fs::write(
        repo.join("src/lib.rs"),
        "pub fn alpha_entry() -> u32 {\n    beta_helper()\n}\n\nfn beta_helper() -> u32 {\n    42\n}\n",
    )
    .map_err(|error| error.to_string())?;
    let _ = run_git(&repo, &["add", "."])?;
    let _ = run_git(&repo, &["commit", "-q", "-m", "initial"])?;

    let vault_str = path_str(&vault)?;
    let _ = run_cli_json(&["workspace", "init", vault_str])?;
    let _idx1 = run_code_index(&vault, &repo)?;

    // Modify file: remove beta_helper, add gamma_helper, commit, and run incremental index.
    std::fs::write(
        repo.join("src/lib.rs"),
        "pub fn alpha_entry() -> u32 {\n    gamma_helper()\n}\n\nfn gamma_helper() -> u32 {\n    99\n}\n",
    )
    .map_err(|error| error.to_string())?;
    let _ = run_git(&repo, &["add", "."])?;
    let _ = run_git(&repo, &["commit", "-q", "-m", "replace helper"])?;

    let _idx2 = run_code_index(&vault, &repo)?;

    let ws = mneme_store::Workspace::open(
        &vault,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(FIXED_TIME_NANOS),
            )),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let snap = ws.snapshot().map_err(|error| error.to_string())?;
    let live_labels: std::collections::BTreeSet<String> = snap
        .records
        .iter()
        .filter(|rec| rec.kind == mneme_core::RecordKind::Entity)
        .filter_map(|rec| {
            rec.payload
                .get("label")
                .and_then(mneme_core::Value::as_string)
                .map(str::to_owned)
        })
        .collect();
    if !live_labels.contains("alpha_entry") || !live_labels.contains("gamma_helper") {
        return Err(format!(
            "incremental code index missing expected symbols: {live_labels:?}"
        ));
    }
    if live_labels.contains("beta_helper") {
        return Err(format!(
            "incremental code index failed to retire removed symbol beta_helper: {live_labels:?}"
        ));
    }
    Ok(())
}

fn spawn_local_ingest_fixture_server() -> Result<(String, std::thread::JoinHandle<()>), String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|error| error.to_string())?;
    let addr = listener.local_addr().map_err(|error| error.to_string())?;
    let base_url = format!("http://{addr}");
    let handle = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                break;
            };
            let mut buf = [0_u8; MOCK_HTTP_BUF_BYTES];
            let Ok(read_len) = stream.read(&mut buf) else {
                continue;
            };
            let req = String::from_utf8_lossy(&buf[..read_len]);
            let req_path = req
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            if req_path == "/shutdown" {
                // The request itself is the shutdown signal; a client that
                // closed early simply sees the connection end.
                stream
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                    .ok();
                break;
            }
            let (status, content_type, body): (&str, &str, &[u8]) = match req_path {
                "/api/query?id_list=2611.18859" => {
                    ("200 OK", "application/atom+xml", ARXIV_ATOM_XML.as_bytes())
                }
                "/pdf/2611.18859.pdf" => {
                    ("200 OK", "application/pdf", b"%PDF-1.4\n%offline-eval\n")
                }
                _ => ("404 Not Found", "text/plain", b"not found"),
            };
            let header = format!(
                "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            if stream.write_all(header.as_bytes()).is_err() {
                continue;
            }
            if stream.write_all(body).is_err() {
                continue;
            }
        }
    });
    Ok((base_url, handle))
}

fn shutdown_local_server(
    base_url: &str,
    handle: std::thread::JoinHandle<()>,
) -> Result<(), String> {
    if let Some(host_port) = base_url.strip_prefix("http://")
        && let Ok(mut stream) = std::net::TcpStream::connect(host_port)
    {
        // The shutdown request is best effort; the join below still waits for
        // the listener thread if the client side could not be reached.
        stream
            .write_all(b"GET /shutdown HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .ok();
    }
    handle
        .join()
        .map_err(|_| "local ingest fixture server thread panicked".to_owned())
}

fn ingest_arxiv_pdf(root: &std::path::Path, base_url: &str) -> Result<serde_json::Value, String> {
    let (api, pdf) = (format!("{base_url}/api/query"), format!("{base_url}/pdf"));
    run_cli_json(&[
        "ingest",
        path_str(root)?,
        "--arxiv",
        "2611.18859",
        "--scope",
        "user:papers",
        "--retain-pdf",
        "--arxiv-api-base",
        &api,
        "--arxiv-pdf-base",
        &pdf,
    ])
}

fn assert_derived_source(
    workspace: &mut mneme_store::Workspace,
    derived: &mneme_doc::DocumentRevision,
    origin: mneme_core::SourcePin,
) -> Result<(), String> {
    let view = mneme_memory::Engine::new(workspace, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let source = view
        .source_at(derived.source.source, derived.source.revision)
        .map_err(|error| error.to_string())?;
    if source.acquisition != mneme_core::Acquisition::Derived || source.derived_from != Some(origin)
    {
        return Err("derived source did not record Derived acquisition and origin pin".to_owned());
    }
    Ok(())
}

fn ingested_source_pin(
    workspace: &mneme_store::Workspace,
) -> Result<mneme_core::SourcePin, String> {
    let snap = workspace.snapshot().map_err(|error| error.to_string())?;
    let pdf_rec = snap
        .records
        .iter()
        .find(|rec| rec.kind == mneme_core::RecordKind::SourceRevision)
        .ok_or_else(|| "expected ingested SourceRevision in workspace".to_owned())?;
    Ok(mneme_core::SourcePin::new(
        pdf_rec.record_id,
        pdf_rec.revision_id,
    ))
}

fn identifier_ingest_and_derived_source() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir.path().join("vault");
    let root_str = path_str(&root)?;
    let _ = run_cli_json(&["workspace", "init", root_str])?;

    let (base_url, handle) = spawn_local_ingest_fixture_server()?;
    let first = ingest_arxiv_pdf(&root, &base_url);
    let second = ingest_arxiv_pdf(&root, &base_url);
    shutdown_local_server(&base_url, handle)?;

    let first_json = first?;
    if first_json["committed"] != serde_json::Value::Bool(true)
        || first_json["replayed"] != serde_json::Value::Bool(false)
        || first_json["citekey"].as_str() != Some("quek2026memo")
    {
        return Err(format!("unexpected first ingest receipt: {first_json}"));
    }
    let second_json = second?;
    if second_json["replayed"] != serde_json::Value::Bool(true) {
        return Err(format!(
            "second identical ingest must replay idempotently, got {second_json}"
        ));
    }

    // Exercise `Documents::save_derived_source` directly with `DerivedAcquisition` provenance.
    let mut ws = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let origin_pin = ingested_source_pin(&ws)?;
    let derivation = mneme_core::DerivedAcquisition::new(origin_pin, "eval-converter", "1.0.0")
        .map_err(|error| error.to_owned())?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "papers")
        .map_err(|error| error.to_string())?;
    let base_rev = ws.current_revision().map_err(|error| error.to_string())?;
    let mut docs = mneme_doc::Documents::new(&mut ws);
    let derived_rev = docs
        .save_derived_source(
            mneme_doc::ImportRequest {
                actor: "eval-converter".to_owned(),
                scope,
                base_revision: base_rev,
                idempotency_key: "derived-provenance-check".to_owned(),
                document_id: None,
                path: "derived/memo.adoc".to_owned(),
                title: Some("Derived Memo".to_owned()),
                policy: mneme_doc::DocumentPolicy {
                    allowed_roots: vec![String::new()],
                    max_depth: 8,
                    max_inputs: 64,
                    max_total_source_bytes: 4 * 1024 * 1024,
                    max_expanded_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
                render_config: mneme_doc::RenderConfig {
                    version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
                    include_entity_metadata: true,
                    max_output_bytes: 8 * 1024 * 1024,
                    max_time_ms: 1_000,
                },
            },
            b"= Derived Memo\n\nDerived from captured PDF.\n",
            &derivation,
        )
        .map_err(|error| error.to_string())?;

    assert_derived_source(&mut ws, &derived_rev, origin_pin)
}

fn build_synthetic_pdf(title: &str, lines: &[&str]) -> Vec<u8> {
    let mut stream = String::from("BT\n/F1 12 Tf\n72 720 Td\n");
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            stream.push_str("0 -18 Td\n");
        }
        let escaped = line
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        stream.push_str(&format!("({escaped}) Tj\n"));
    }
    stream.push_str("ET\n");
    let escaped_title = title
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)");
    let objects = vec![
        "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_owned(),
        "2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_owned(),
        "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n".to_owned(),
        "4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_owned(),
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            stream
        ),
        format!("6 0 obj\n<< /Title ({escaped_title}) /Author (Eval Author) >>\nendobj\n"),
    ];
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    let object_count = objects.len();
    let table_count = object_count.saturating_add(1);
    let xref_offset_bytes = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {table_count}\n").as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets {
        pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Info 6 0 R /Root 1 0 R >>\nstartxref\n{xref_offset_bytes}\n%%EOF\n",
            table_count
        )
        .as_bytes(),
    );
    pdf
}

fn fixed_clock_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::FixedClock::new(
            mneme_core::Timestamp::from_nanos(FIXED_TIME_NANOS),
        )),
        Box::new(mneme_store::NoFaults),
    )
}

fn captured_pdf_source(
    scope: &mneme_core::ScopeId,
    pdf_bytes: &[u8],
    pdf_pin: mneme_core::SourcePin,
) -> Result<(mneme_store::RecordDraft, mneme_store::SourceBlobDraft), String> {
    mneme_memory::build_captured_source(
        pdf_pin.source(),
        pdf_pin.revision(),
        scope,
        mneme_memory::SourceOptions {
            bytes: pdf_bytes,
            media_type: "application/pdf",
            entity: None,
            path_hint: Some("synthetic.pdf"),
        },
        mneme_core::MediaExtent::Pages { page_count: 1 },
    )
    .map_err(|error| error.to_string())
}

fn commit_pdf_seed(
    workspace: &mut mneme_store::Workspace,
    base: mneme_core::WorkspaceRevisionId,
    scope: &mneme_core::ScopeId,
    record: mneme_store::RecordDraft,
    blob: mneme_store::SourceBlobDraft,
) -> Result<(), String> {
    workspace
        .commit(mneme_store::CommitCommand {
            base,
            actor: "eval-pages".to_owned(),
            scope: scope.clone(),
            idempotency_key: "pdf-seed".to_owned(),
            records: vec![record],
            source_blobs: vec![blob],
            publications: Vec::new(),
            import_candidates: Vec::new(),
            retention: None,
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn assert_preserved_original(converted: &serde_json::Value) -> Result<(), String> {
    if converted["original-preserved"] != serde_json::Value::Bool(true) {
        return Err(format!(
            "pages convert did not preserve original: {converted}"
        ));
    }
    Ok(())
}

fn assert_converted_outputs(converted: &serde_json::Value) -> Result<(), String> {
    let adoc_path = converted["adoc"]["out-path"]
        .as_str()
        .ok_or_else(|| "missing adoc out-path".to_owned())?;
    let adoc_text = std::fs::read_to_string(adoc_path).map_err(|error| error.to_string())?;
    if !adoc_text.contains("Mneme preserves immutable originals") {
        return Err("converted AsciiDoc missing expected PDF text".to_owned());
    }
    let epub_path = converted["epub"]["out-path"]
        .as_str()
        .ok_or_else(|| "missing epub out-path".to_owned())?;
    let epub_bytes = std::fs::read(epub_path).map_err(|error| error.to_string())?;
    if epub_bytes.len() < ZIP_MAGIC_PREFIX.len()
        || &epub_bytes[0..ZIP_MAGIC_PREFIX.len()] != ZIP_MAGIC_PREFIX
    {
        return Err("converted EPUB3 missing ZIP magic header".to_owned());
    }
    Ok(())
}

fn derived_source_pin(
    converted: &serde_json::Value,
) -> Result<(mneme_core::RecordId, mneme_core::RevisionId), String> {
    let derived_pin = converted["adoc"]["source"]
        .as_str()
        .ok_or_else(|| "missing derived adoc source pin".to_owned())?;
    let (id_hex, rev_hex) = derived_pin
        .split_once('/')
        .ok_or_else(|| format!("malformed derived source pin {derived_pin}"))?;
    let id = mneme_core::RecordId::from_hex(id_hex).map_err(|error| error.to_string())?;
    let rev = mneme_core::RevisionId::from_hex(rev_hex).map_err(|error| error.to_string())?;
    Ok((id, rev))
}

fn pages_convert_synthetic_pdf() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir.path().join("vault");
    let out_dir = dir.path().join("out");
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_string())?;

    let pdf_bytes = build_synthetic_pdf(
        "Synthetic Paper Title",
        &[
            "TECHNICAL NOTE",
            "1. Overview",
            "Mneme preserves immutable originals during deterministic PDF conversion.",
        ],
    );
    let mut ws = mneme_store::Workspace::create(&root, fixed_clock_config())
        .map_err(|error| error.to_string())?;

    let pdf_pin = mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([PDF_SOURCE_SEED; 16]),
        mneme_core::RevisionId::from_bytes([PDF_SOURCE_SEED.wrapping_add(1); 16]),
    );
    let (record, blob) = captured_pdf_source(&scope, &pdf_bytes, pdf_pin)?;
    let base = ws.current_revision().map_err(|error| error.to_string())?;
    commit_pdf_seed(&mut ws, base, &scope, record, blob)?;
    drop(ws);

    let source_arg = format!(
        "{}/{}",
        pdf_pin.source().to_hex(),
        pdf_pin.revision().to_hex()
    );
    let converted = run_cli_json(&[
        "pages",
        "convert",
        path_str(&root)?,
        "--scope",
        "project:cedar",
        "--source",
        &source_arg,
        "--format",
        "both",
        "--backend",
        "pdftotext",
        "--out",
        path_str(&out_dir)?,
    ])?;
    assert_preserved_original(&converted)?;
    assert_converted_outputs(&converted)?;

    let (ds_id, ds_rev) = derived_source_pin(&converted)?;

    let mut reopened = mneme_store::Workspace::open(&root, fixed_clock_config())
        .map_err(|error| error.to_string())?;
    let view = mneme_memory::Engine::new(&mut reopened, mneme_memory::Access::Operator)
        .view()
        .map_err(|error| error.to_string())?;
    let source = view
        .source_at(ds_id, ds_rev)
        .map_err(|error| error.to_string())?;
    if source.acquisition != mneme_core::Acquisition::Derived
        || source.derived_from != Some(pdf_pin)
    {
        return Err(
            "pages convert did not record Derived acquisition linked to PDF pin".to_owned(),
        );
    }
    Ok(())
}

fn miner_quoted_records(
    scope: &mneme_core::ScopeId,
    source_bytes: &[u8],
    quote: &str,
) -> Result<Vec<serde_json::Value>, String> {
    let ts = mneme_core::RecordedTime::new(
        mneme_core::Timestamp::parse("2026-11-26T00:00:00Z").map_err(|error| error.to_string())?,
        1,
    );
    let digest = mneme_core::ContentDigest::of_source_bytes(source_bytes);
    let source_len = u64::try_from(source_bytes.len()).map_err(|_| "length overflow".to_owned())?;
    let source_id = mneme_core::RecordId::from_bytes([MINER_SOURCE_SEED; 16]);
    let entity_id = mneme_core::RecordId::from_bytes([MINER_ENTITY_SEED; 16]);
    let assertion_id = mneme_core::RecordId::from_bytes([MINER_ASSERTION_SEED; 16]);
    let evidence_id = mneme_core::RecordId::from_bytes([MINER_EVIDENCE_SEED; 16]);

    let entity = mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: entity_id,
        revision_id: mneme_core::RevisionId::from_bytes(
            [MINER_ENTITY_SEED.wrapping_add(MINER_REV_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("entity-type"),
                mneme_core::Value::symbol("note"),
            ),
            (
                mneme_core::Symbol::from("label"),
                mneme_core::Value::string("miner-eval-target"),
            ),
            (
                mneme_core::Symbol::from("properties"),
                mneme_core::Value::dictionary([]),
            ),
        ]),
    };
    let retained = mneme_core::RetainedSource::new(digest, source_len, "text/plain")
        .map_err(|error| error.to_string())?;
    let source = mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: source_id,
        revision_id: mneme_core::RevisionId::from_bytes(
            [MINER_SOURCE_SEED.wrapping_add(MINER_REV_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("content"),
                mneme_core::SourceContent::Retained(retained).to_value(),
            ),
            (
                mneme_core::Symbol::from("acquisition"),
                mneme_core::Acquisition::Imported.to_value(),
            ),
        ]),
    };
    let assertion = mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Assertion,
        record_id: assertion_id,
        revision_id: mneme_core::RevisionId::from_bytes(
            [MINER_ASSERTION_SEED.wrapping_add(MINER_REV_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("subject"),
                mneme_core::Reference::local(entity_id, mneme_core::RecordKind::Entity).to_value(),
            ),
            (
                mneme_core::Symbol::from("predicate"),
                mneme_core::Value::symbol("claims"),
            ),
            (
                mneme_core::Symbol::from("value"),
                mneme_core::Value::string("miner-proposal"),
            ),
            (
                mneme_core::Symbol::from("stance"),
                mneme_core::Value::symbol("affirm"),
            ),
            (
                mneme_core::Symbol::from("lifecycle"),
                mneme_core::Value::symbol("proposed"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("model-extraction"),
            ),
            (
                mneme_core::Symbol::from("asserted-by"),
                mneme_core::Value::string("eval-miner"),
            ),
            (
                mneme_core::Symbol::from("valid-time"),
                mneme_core::ValidTime::Unknown.to_value(),
            ),
            (
                mneme_core::Symbol::from("evidence"),
                mneme_core::Value::set([mneme_core::Reference::local(
                    evidence_id,
                    mneme_core::RecordKind::Evidence,
                )
                .to_value()]),
            ),
        ]),
    };
    let quote_len = u64::try_from(quote.len()).map_err(|_| "quote length overflow".to_owned())?;
    let end = quote_len
        .checked_sub(1)
        .ok_or_else(|| "quote must be non-empty".to_owned())?;
    let span = mneme_core::SourceSpan::new(0, end).map_err(|error| error.to_owned())?;
    let evidence = mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Evidence,
        record_id: evidence_id,
        revision_id: mneme_core::RevisionId::from_bytes(
            [MINER_EVIDENCE_SEED.wrapping_add(MINER_REV_OFFSET); 16],
        ),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload: mneme_core::Payload::new([
            (
                mneme_core::Symbol::from("assertion"),
                mneme_core::Reference::local(assertion_id, mneme_core::RecordKind::Assertion)
                    .to_value(),
            ),
            (
                mneme_core::Symbol::from("source"),
                mneme_core::Reference::local(source_id, mneme_core::RecordKind::SourceRevision)
                    .to_value(),
            ),
            (mneme_core::Symbol::from("span"), span.to_value()),
            (
                mneme_core::Symbol::from("relation"),
                mneme_core::Value::symbol("supports"),
            ),
            (
                mneme_core::Symbol::from("origin"),
                mneme_core::Value::symbol("model-extraction"),
            ),
            (
                mneme_core::Symbol::from("ancestry"),
                mneme_core::Value::set([mneme_core::Reference::local(
                    source_id,
                    mneme_core::RecordKind::SourceRevision,
                )
                .to_value()]),
            ),
            (
                mneme_core::Symbol::from("quote"),
                mneme_core::Value::string(quote.to_owned()),
            ),
        ]),
    };
    Ok([entity, source, assertion, evidence]
        .into_iter()
        .map(|rec| mneme_core::encode_value(&rec.to_value()))
        .collect())
}

fn miner_run_and_budget_enforcement() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join("workspace");
    let root_str = path_str(&root)?;
    let _ = run_cli_json(&["workspace", "init", root_str])?;

    let working = root.join(mneme_store::payload::WORKING_DIRECTORY);
    std::fs::create_dir_all(&working).map_err(|error| error.to_string())?;
    let quote = "Deterministic miner evidence quote";
    let allowed_file = working.join("source.txt");
    std::fs::write(&allowed_file, quote.as_bytes()).map_err(|error| error.to_string())?;

    let outside_secret = temp.path().join("outside-secret.txt");
    std::fs::write(&outside_secret, b"OUTSIDE_SECRET_DATA").map_err(|error| error.to_string())?;

    let miner_script = temp.path().join("eval-miner.sh");
    let script_body = "#!/bin/sh\nset -eu\nreq=$(cat)\nbase=$(printf '%s' \"$req\" | sed -n 's/.*\"baseRevision\":\"\\([^\"]*\\)\".*/\\1/p')\nsed \"s/__BASE__/$base/g\" \"$1\"\n";
    std::fs::write(&miner_script, script_body).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        let mut perms = std::fs::metadata(&miner_script)
            .map_err(|error| error.to_string())?
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&miner_script, perms).map_err(|error| error.to_string())?;
    }
    let miner_str = path_str(&miner_script)?;

    // 1. Path-escape `filePath` outside workspace MUST fail closed.
    let escape_prop = temp.path().join("escape.json");
    let escape_json = serde_json::json!({
        "format": "mneme.miner-proposal",
        "version": 1,
        "minerId": "eval-miner",
        "minerVersion": "0.1.0",
        "baseRevision": "__BASE__",
        "newCursor": "cursor-escape",
        "records": [],
        "sourceBlobs": [{ "filePath": path_str(&outside_secret)?, "mediaType": "text/plain" }],
        "diagnostics": []
    });
    std::fs::write(
        &escape_prop,
        serde_json::to_string(&escape_json).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let escape_out = run_cli_raw(&[
        "miner",
        "run",
        root_str,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        path_str(&escape_prop)?,
    ])?;
    if escape_out.status.success() {
        return Err("miner path escape outside workspace must fail closed".to_owned());
    }

    // 2. Valid proposal inside working/ with 4 records: refused under --max-records 1, accepted under default.
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_string())?;
    let records = miner_quoted_records(&scope, quote.as_bytes(), quote)?;
    let valid_prop = temp.path().join("valid.json");
    let valid_json = serde_json::json!({
        "format": "mneme.miner-proposal",
        "version": 1,
        "minerId": "eval-miner",
        "minerVersion": "0.1.0",
        "baseRevision": "__BASE__",
        "newCursor": "cursor-valid-1",
        "records": records,
        "sourceBlobs": [{ "filePath": path_str(&allowed_file)?, "mediaType": "text/plain" }],
        "diagnostics": []
    });
    std::fs::write(
        &valid_prop,
        serde_json::to_string(&valid_json).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;

    let over_budget = run_cli_raw(&[
        "miner",
        "run",
        root_str,
        "--scope",
        "project:cedar",
        "--max-records",
        "1",
        "--exec",
        miner_str,
        "--",
        path_str(&valid_prop)?,
    ])?;
    if over_budget.status.success() {
        return Err("miner proposal exceeding --max-records must fail closed".to_owned());
    }

    let ok_json = run_cli_json(&[
        "miner",
        "run",
        root_str,
        "--scope",
        "project:cedar",
        "--exec",
        miner_str,
        "--",
        path_str(&valid_prop)?,
    ])?;
    if ok_json["committed"] != serde_json::Value::Bool(true)
        || ok_json["recordCount"].as_u64() != Some(4)
    {
        return Err(format!("expected 4 committed miner records, got {ok_json}"));
    }

    // Verify committed assertion stayed `proposed`.
    let ws = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::FixedClock::new(
                mneme_core::Timestamp::from_nanos(FIXED_TIME_NANOS),
            )),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;
    let snap = ws.snapshot().map_err(|error| error.to_string())?;
    let has_proposed = snap.records.iter().any(|rec| {
        rec.kind == mneme_core::RecordKind::Assertion
            && rec
                .payload
                .get("lifecycle")
                .and_then(mneme_core::Value::as_symbol)
                .map(mneme_core::Symbol::as_str)
                == Some("proposed")
    });
    if !has_proposed {
        return Err("miner assertion must commit strictly as proposed".to_owned());
    }
    Ok(())
}

fn global_workspace_budgets() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir.path().join("ws");
    let root_str = path_str(&root)?;
    let _ = run_cli_json(&["workspace", "init", root_str])?;

    let at = "2026-11-24T18:00:00Z";
    let query_at = "2026-11-24T18:05:00Z";
    let proposals = [
        (
            "p1.json",
            "sha256:1111111111111111111111111111111111111111111111111111111111111111",
            "Service alpha requires TLS 1.3 transport security",
            "service-alpha",
        ),
        (
            "p2.json",
            "sha256:2222222222222222222222222222222222222222222222222222222222222222",
            "Service beta requires TLS 1.3 transport rotation",
            "service-beta",
        ),
        (
            "p3.json",
            "sha256:3333333333333333333333333333333333333333333333333333333333333333",
            "Service gamma requires TLS 1.3 transport auditing",
            "service-gamma",
        ),
    ];
    let mut proposal_ids = Vec::with_capacity(proposals.len());
    for (file, digest, claim_text, subject) in proposals {
        let path = dir.path().join(file);
        let body = serde_json::json!({
            "source_digest": digest,
            "session_id": "eval-gw-session",
            "surprise_score": 0.9,
            "claim_text": claim_text,
            "scope": "project:demo",
            "evidence_refs": ["episode-1/step-1"],
            "subject": subject,
            "predicate": "tls-policy"
        });
        std::fs::write(
            &path,
            serde_json::to_vec(&body).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let receipt = run_cli_json(&[
            "memory",
            "propose-consolidation",
            root_str,
            "--input",
            path_str(&path)?,
            "--at",
            at,
        ])?;
        if receipt["promoted"] != serde_json::Value::Bool(false) {
            return Err("provisional consolidation must not auto-promote".to_owned());
        }
        let pid = receipt["proposal_id"]
            .as_str()
            .ok_or_else(|| "missing proposal_id".to_owned())?
            .to_owned();
        proposal_ids.push(pid);
    }

    // Before promotion, workspace-query must exclude all 3 provisional proposals.
    let before = run_cli_json(&[
        "memory",
        "workspace-query",
        root_str,
        "--query",
        "TLS 1.3 transport",
        "--scope",
        "project:demo",
        "--at",
        query_at,
        "--max-items",
        "5",
        "--max-bytes",
        "4096",
    ])?;
    if before["items"].as_array().map(Vec::len) != Some(0)
        || before["epistemic_summary"]["provisional_excluded"].as_u64() != Some(3)
    {
        return Err(format!(
            "before promotion, expected 0 active items and 3 provisional_excluded, got {before}"
        ));
    }

    // Promote all 3 proposals explicitly.
    for pid in &proposal_ids {
        let _ = run_cli_json(&[
            "memory",
            "review-consolidation",
            root_str,
            "--proposal",
            pid,
            "--action",
            "promote",
            "--at",
            query_at,
        ])?;
    }

    // Query with --max-items 2 and --max-bytes 4096: hard cap at <= 2 items and <= 4096 stdout bytes.
    let bounded_out = run_cli_raw(&[
        "memory",
        "workspace-query",
        root_str,
        "--query",
        "TLS 1.3 transport",
        "--scope",
        "project:demo",
        "--at",
        query_at,
        "--max-items",
        "2",
        "--max-bytes",
        "4096",
    ])?;
    if !bounded_out.status.success() {
        return Err(format!(
            "bounded workspace-query failed: {}",
            String::from_utf8_lossy(&bounded_out.stderr)
        ));
    }
    if bounded_out.stdout.len() > GW_MAX_BYTES_CEILING {
        return Err(format!(
            "workspace-query stdout ({}) exceeded --max-bytes {GW_MAX_BYTES_CEILING}",
            bounded_out.stdout.len()
        ));
    }
    let bounded_json: serde_json::Value =
        serde_json::from_slice(&bounded_out.stdout).map_err(|error| error.to_string())?;
    let item_count = bounded_json["items"]
        .as_array()
        .map(Vec::len)
        .ok_or_else(|| "missing items array".to_owned())?;
    if item_count == 0 || item_count > GW_MAX_ITEMS_TIGHT {
        return Err(format!(
            "expected 1..={GW_MAX_ITEMS_TIGHT} bounded items, got {item_count}"
        ));
    }
    Ok(())
}

fn cluster_graph_bounds_and_inspection() -> Result<(), String> {
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    let scope = vault.scope().clone();
    let mut ws = mneme_store::Workspace::open(
        &root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())?;

    // One entity draft per cluster entity plus one relation draft per edge.
    let mut records = Vec::with_capacity(CLUSTER_ENTITY_COUNT.saturating_mul(2));
    let mut ids = Vec::with_capacity(CLUSTER_ENTITY_COUNT);
    for idx in 0..CLUSTER_ENTITY_COUNT {
        let index_byte = u8::try_from(idx).map_err(|_| "index overflow".to_owned())?;
        let seed = CLUSTER_ENTITY_BASE.wrapping_add(index_byte);
        let id = mneme_core::RecordId::from_bytes([seed; 16]);
        ids.push(id);
        records.push(mneme_store::RecordDraft {
            schema_version: RECORD_SCHEMA_VERSION,
            kind: mneme_core::RecordKind::Entity,
            record_id: id,
            revision_id: mneme_core::RevisionId::from_bytes(
                [seed.wrapping_add(REVISION_OFFSET); 16],
            ),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("entity-type"),
                    mneme_core::Value::symbol("topic"),
                ),
                (
                    mneme_core::Symbol::from("label"),
                    mneme_core::Value::string(format!("Topic-{idx}")),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary([]),
                ),
            ]),
        });
    }

    let mut proposed_edge_id = mneme_core::RecordId::from_bytes([CLUSTER_REL_BASE; 16]);
    for idx in 0..(CLUSTER_ENTITY_COUNT - 1) {
        let index_byte = u8::try_from(idx).map_err(|_| "edge index overflow".to_owned())?;
        let seed = CLUSTER_REL_BASE.wrapping_add(index_byte);
        let edge_id = mneme_core::RecordId::from_bytes([seed; 16]);
        let mut props = Vec::new();
        if idx == 0 {
            proposed_edge_id = edge_id;
            props.push((
                mneme_core::Value::symbol("status"),
                mneme_core::Value::symbol("proposed"),
            ));
        }
        records.push(mneme_store::RecordDraft {
            schema_version: RECORD_SCHEMA_VERSION,
            kind: mneme_core::RecordKind::Relation,
            record_id: edge_id,
            revision_id: mneme_core::RevisionId::from_bytes(
                [seed.wrapping_add(REVISION_OFFSET); 16],
            ),
            predecessor: None,
            scope: scope.clone(),
            payload: mneme_core::Payload::new([
                (
                    mneme_core::Symbol::from("relation-type"),
                    mneme_core::Value::symbol("related_to"),
                ),
                (
                    mneme_core::Symbol::from("from"),
                    mneme_core::Reference::local(ids[idx], mneme_core::RecordKind::Entity)
                        .to_value(),
                ),
                (
                    mneme_core::Symbol::from("to"),
                    mneme_core::Reference::local(
                        ids[idx.saturating_add(1)],
                        mneme_core::RecordKind::Entity,
                    )
                    .to_value(),
                ),
                (
                    mneme_core::Symbol::from("properties"),
                    mneme_core::Value::dictionary(props),
                ),
            ]),
        });
    }

    let base = ws.current_revision().map_err(|error| error.to_string())?;
    ws.commit(mneme_store::CommitCommand {
        base,
        actor: "eval-cluster".to_owned(),
        scope,
        idempotency_key: "cluster-seed".to_owned(),
        records,
        source_blobs: Vec::new(),
        publications: Vec::new(),
        import_candidates: Vec::new(),
        retention: None,
    })
    .map_err(|error| error.to_string())?;
    drop(ws);

    // 1. Bounded query enforces strict node/edge caps and reports truncation honestly.
    let capped = vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            max_nodes: CLUSTER_CAP_NODES,
            max_edges: CLUSTER_CAP_EDGES,
            ..cluster_query_default()
        })
        .map_err(|error| error.to_string())?;
    let cap_nodes_usize =
        usize::try_from(CLUSTER_CAP_NODES).map_err(|_| "node cap conversion".to_owned())?;
    let cap_edges_usize =
        usize::try_from(CLUSTER_CAP_EDGES).map_err(|_| "edge cap conversion".to_owned())?;
    if capped.nodes.len() > cap_nodes_usize || capped.edges.len() > cap_edges_usize {
        return Err(format!(
            "cluster graph exceeded declared caps: nodes={} (max {}), edges={} (max {})",
            capped.nodes.len(),
            cap_nodes_usize,
            capped.edges.len(),
            cap_edges_usize
        ));
    }
    if !capped.coverage.node_limit_reached && !capped.coverage.edge_limit_reached {
        return Err("expected cluster graph coverage to flag reached cap".to_owned());
    }
    if !capped
        .coverage_label()
        .contains("omitted nodes/edges are not evidence of absence")
    {
        return Err("cluster graph coverage label omitted non-absence disclosure".to_owned());
    }

    // 2. Full bounded query inspects node and proposed edge without promoting it.
    let full = vault
        .cluster_graph(&mneme_desktop::model::cluster::ClusterQuery {
            max_nodes: CLUSTER_FULL_NODES,
            max_edges: CLUSTER_FULL_EDGES,
            ..cluster_query_default()
        })
        .map_err(|error| error.to_string())?;
    if full.nodes.len() < CLUSTER_ENTITY_COUNT || full.edges.len() < CLUSTER_ENTITY_COUNT - 1 {
        return Err(format!(
            "expected all seeded entities and relations in uncapped graph, got {} nodes / {} edges",
            full.nodes.len(),
            full.edges.len()
        ));
    }
    let node_info = vault
        .inspect_cluster_node(&full, ids[0])
        .map_err(|error| error.to_string())?;
    if node_info.node.canonical != ids[0] {
        return Err("inspect_cluster_node returned unexpected canonical id".to_owned());
    }
    let edge_info = vault
        .inspect_cluster_edge(&full, proposed_edge_id)
        .map_err(|error| error.to_string())?;
    if edge_info.edge.status != mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed {
        return Err(format!(
            "inspecting proposed edge must keep Proposed status, got {:?}",
            edge_info.edge.status
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    fn run_registered(suite: &str, relative: &str, runner: super::super::Executor) {
        let root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation");
        let fixture = crate::cases::ResolvedFixture {
            entry: crate::cases::FixtureEntry {
                id: suite.replace('/', "-"),
                suite: suite.to_owned(),
                path: relative.to_owned(),
                description: String::new(),
            },
            path: root.join(relative),
        };
        let outcome = runner(&root, &[fixture]).expect("suite executes");
        assert_eq!(
            outcome.status,
            crate::Status::Passed,
            "suite {suite} failed: {:?}",
            outcome.cases
        );
        assert!(!outcome.cases.is_empty(), "suite {suite} ran zero cases");
    }

    #[test]
    fn sync_p2p_suite_passes() {
        run_registered("sync/p2p", "sync/p2p.json", super::sync_p2p);
    }

    #[test]
    fn code_indexing_suite_passes() {
        run_registered("code/indexing", "code/indexing.json", super::code_indexing);
    }

    #[test]
    fn ingest_acquisition_suite_passes() {
        run_registered(
            "ingest/acquisition",
            "ingest/acquisition.json",
            super::ingest_acquisition,
        );
    }

    #[test]
    fn miner_contract_suite_passes() {
        run_registered(
            "workspace/miner",
            "workspace/miner.json",
            super::miner_contract,
        );
    }

    #[test]
    fn global_workspace_suite_passes() {
        run_registered(
            "memory/global-workspace",
            "memory/global-workspace.json",
            super::global_workspace,
        );
    }

    #[test]
    fn cluster_graph_suite_passes() {
        run_registered(
            "ui/cluster-graph",
            "ui/cluster-graph.json",
            super::cluster_graph,
        );
    }
}
