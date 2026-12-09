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
const WORKSPACE_PROPOSALS: [(&str, &str, &str, &str); 3] = [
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

fn cluster_query_default() -> mneme_desktop::model::cluster::surface::ExplorerQuery {
    mneme_desktop::model::cluster::surface::ExplorerQuery {
        mode: mneme_desktop::model::cluster::surface::ExplorerMode::Clusters,
        center: None,
        depth: mneme_desktop::model::cluster::CLUSTER_DEFAULT_DEPTH,
        max_nodes: mneme_desktop::model::cluster::CLUSTER_DEFAULT_NODES,
        max_edges: mneme_desktop::model::cluster::CLUSTER_DEFAULT_EDGES,
        filter_text: String::new(),
        relation_type: None,
        cluster_filter: None,
        grouping: mneme_desktop::model::cluster::ExplorerGrouping::Component,
        epistemic: mneme_desktop::model::cluster::EpistemicFilter::AllActive,
        leiden_resolution: mneme_desktop::model::leiden::types::CpmResolution::Balanced,
        show_coverage_overlay: false,
    }
}

fn seed_records() -> Vec<serde_json::Value> {
    mneme_core::fixtures::fixture_batch()
        .iter()
        .map(|record| mneme_core::encode_value(&record.to_value()))
        .collect()
}

fn seed_command(base: &str, records: Vec<serde_json::Value>, source: String) -> serde_json::Value {
    serde_json::json!({
        "format": "mneme.workspace-command",
        "version": 1,
        "baseRevision": base,
        "actor": "eval-sync",
        "scope": { "class": "project", "local": "cedar" },
        "idempotencyKey": "eval-sync-seed",
        "records": records,
        "sourceBlobs": [{ "bytes": source, "mediaType": "text/asciidoc" }],
    })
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
    let source = mneme_core::base64::encode(mneme_core::fixtures::SOURCE_TEXT.as_bytes());
    let cmd = seed_command(base, seed_records(), source);
    let cmd_file = temp_parent.join("seed-commit.json");
    let encoded = serde_json::to_string(&cmd).map_err(|error| error.to_string())?;
    std::fs::write(&cmd_file, encoded).map_err(|error| error.to_string())?;
    let _committed = run_cli_json(&["workspace", "commit", root_str, path_str(&cmd_file)?])?;
    Ok(())
}

fn init_workspace(root: &std::path::Path) -> Result<(), String> {
    let root_str = path_str(root)?;
    let _ = run_cli_json(&["workspace", "init", root_str])?;
    Ok(())
}

fn node_identity(root: &std::path::Path, missing: &str) -> Result<String, String> {
    let root_str = path_str(root)?;
    let identity = run_cli_json(&["sync", "identity", root_str])?;
    let node = identity["nodeId"]
        .as_str()
        .ok_or_else(|| missing.to_owned())?;
    Ok(node.to_owned())
}

struct ConcapNodes {
    root_a: std::path::PathBuf,
    root_b: std::path::PathBuf,
    root_c: std::path::PathBuf,
    node_b: String,
    node_c: String,
}

struct CapabilityRevocation<'a> {
    token_id: &'a str,
    reason: &'a str,
}

fn concap_init_nodes(dir: &std::path::Path) -> Result<ConcapNodes, String> {
    let root_a = dir.join("node-a");
    let root_b = dir.join("node-b");
    let root_c = dir.join("node-c");
    init_workspace(&root_a)?;
    init_workspace(&root_b)?;
    init_workspace(&root_c)?;
    let node_b = node_identity(&root_b, "missing nodeId for B")?;
    let node_c = node_identity(&root_c, "missing nodeId for C")?;
    Ok(ConcapNodes {
        root_a,
        root_b,
        root_c,
        node_b,
        node_c,
    })
}

fn concap_grant_root(
    nodes: &ConcapNodes,
    cap_ab: &std::path::Path,
) -> Result<serde_json::Value, String> {
    run_cli_json(&[
        "sync",
        "cap",
        "grant",
        path_str(&nodes.root_a)?,
        "--peer",
        &nodes.node_b,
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
        path_str(cap_ab)?,
    ])
}

fn capability_token(receipt: &serde_json::Value, missing: &str) -> Result<String, String> {
    let token = receipt["tokenId"]
        .as_str()
        .ok_or_else(|| missing.to_owned())?;
    Ok(token.to_owned())
}

fn concap_delegate(
    nodes: &ConcapNodes,
    cap_ab: &std::path::Path,
    cap_bc: &std::path::Path,
) -> Result<serde_json::Value, String> {
    run_cli_json(&[
        "sync",
        "cap",
        "delegate",
        path_str(&nodes.root_b)?,
        "--token",
        path_str(cap_ab)?,
        "--peer",
        &nodes.node_c,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-pull",
        "--ttl-secs",
        "300",
        "--max-depth",
        "1",
        "--out",
        path_str(cap_bc)?,
    ])
}

fn require_delegated_depth(delegated: &serde_json::Value) -> Result<(), String> {
    if delegated["depth"].as_u64() != Some(2) {
        return Err(format!("expected delegated depth 2, got {delegated}"));
    }
    Ok(())
}

fn concap_reject_authority_escalation(
    nodes: &ConcapNodes,
    cap_bc: &std::path::Path,
) -> Result<(), String> {
    let escalated = authority_escalation_attempt(nodes, cap_bc)?;
    if escalated.status.success() {
        return Err("authority escalation must fail closed".to_owned());
    }
    Ok(())
}

fn authority_escalation_attempt(
    nodes: &ConcapNodes,
    cap_bc: &std::path::Path,
) -> Result<std::process::Output, String> {
    run_cli_raw(&[
        "sync",
        "cap",
        "delegate",
        path_str(&nodes.root_c)?,
        "--token",
        path_str(cap_bc)?,
        "--peer",
        &nodes.node_b,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-push",
    ])
}

fn concap_reject_scope_escalation(
    nodes: &ConcapNodes,
    cap_bc: &std::path::Path,
) -> Result<(), String> {
    let escalated = scope_escalation_attempt(nodes, cap_bc)?;
    if escalated.status.success() {
        return Err("scope escalation must fail closed".to_owned());
    }
    Ok(())
}

fn scope_escalation_attempt(
    nodes: &ConcapNodes,
    cap_bc: &std::path::Path,
) -> Result<std::process::Output, String> {
    run_cli_raw(&[
        "sync",
        "cap",
        "delegate",
        path_str(&nodes.root_c)?,
        "--token",
        path_str(cap_bc)?,
        "--peer",
        &nodes.node_b,
        "--scope",
        "scope:*",
        "--authority",
        "read-only",
    ])
}

fn revoke_capability(
    root: &std::path::Path,
    revocation: CapabilityRevocation<'_>,
    out: &std::path::Path,
) -> Result<(), String> {
    let root_str = path_str(root)?;
    let out_str = path_str(out)?;
    let _revoked = run_cli_json(&[
        "sync",
        "cap",
        "revoke",
        root_str,
        "--token-id",
        revocation.token_id,
        "--reason",
        revocation.reason,
        "--out",
        out_str,
    ])?;
    Ok(())
}

fn require_root_revoked(root: &std::path::Path) -> Result<(), String> {
    let root_str = path_str(root)?;
    let list = run_cli_json(&["sync", "cap", "list", root_str])?;
    if list["capabilities"][0]["revoked"] != serde_json::Value::Bool(true) {
        return Err(format!("expected root token marked revoked, got {list}"));
    }
    Ok(())
}

fn merge_revocations(
    root: &std::path::Path,
    from: &std::path::Path,
) -> Result<serde_json::Value, String> {
    let root_str = path_str(root)?;
    let from_str = path_str(from)?;
    run_cli_json(&[
        "sync",
        "cap",
        "merge-revocations",
        root_str,
        "--from",
        from_str,
    ])
}

fn require_revocation_count(value: &serde_json::Value, context: &str) -> Result<(), String> {
    if value["revocationCount"].as_u64() != Some(1) {
        return Err(format!("{context}, got {value}"));
    }
    Ok(())
}

fn concap_run_delegation(
    nodes: &ConcapNodes,
    cap_ab: &std::path::Path,
    cap_bc: &std::path::Path,
) -> Result<String, String> {
    let grant = concap_grant_root(nodes, cap_ab)?;
    let root_token_id = capability_token(&grant, "grant missing tokenId")?;
    let delegated = concap_delegate(nodes, cap_ab, cap_bc)?;
    require_delegated_depth(&delegated)?;
    concap_reject_authority_escalation(nodes, cap_bc)?;
    concap_reject_scope_escalation(nodes, cap_bc)?;
    Ok(root_token_id)
}

fn concap_run_revocation(
    nodes: &ConcapNodes,
    rev_export: &std::path::Path,
    token_id: &str,
) -> Result<(), String> {
    let revocation = CapabilityRevocation {
        token_id,
        reason: "eval revocation check",
    };
    revoke_capability(&nodes.root_a, revocation, rev_export)?;
    require_root_revoked(&nodes.root_a)?;
    let merged = merge_revocations(&nodes.root_c, rev_export)?;
    require_revocation_count(&merged, "expected revocationCount 1 after CRDT merge")?;
    let merged_again = merge_revocations(&nodes.root_c, rev_export)?;
    require_revocation_count(
        &merged_again,
        "re-merging identical revocations must be idempotent",
    )?;
    Ok(())
}

fn concap_grant_delegate_revoke_and_merge() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let nodes = concap_init_nodes(dir.path())?;
    let cap_ab = dir.path().join("cap-ab.json");
    let cap_bc = dir.path().join("cap-bc.json");
    let rev_export = dir.path().join("revocations.json");
    let root_token_id = concap_run_delegation(&nodes, &cap_ab, &cap_bc)?;
    concap_run_revocation(&nodes, &rev_export, &root_token_id)
}

fn spawn_sync_serve(
    source_str: &str,
    ready_file: &std::path::Path,
) -> Result<std::process::Child, String> {
    std::process::Command::new(super::metamorphic::codeindex::cli_binary()?)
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
        .map_err(|error| format!("failed to spawn sync serve: {error}"))
}

fn read_ready_addr(ready_file: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(ready_file).ok()?;
    let parsed = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let addr = parsed["addrs"].as_array()?.first()?.as_str()?;
    Some(addr.to_owned())
}

fn await_ready_addr(ready_file: &std::path::Path) -> Result<String, String> {
    for _ in 0..READY_POLL_ATTEMPTS {
        if let Some(addr) = read_ready_addr(ready_file) {
            return Ok(addr);
        }
        std::thread::sleep(std::time::Duration::from_millis(READY_POLL_SLEEP_MS));
    }
    Err("sync serve did not write ready file within timeout".to_owned())
}

fn abort_unready_sync_serve(child: &mut std::process::Child, error: &str) -> Result<(), String> {
    if let Err(stop_error) = child.kill() {
        return Err(format!("{error}; failed to stop server: {stop_error}"));
    }
    if let Err(reap_error) = child.wait() {
        return Err(format!("{error}; failed to reap server: {reap_error}"));
    }
    Ok(())
}

fn spawn_offline_sync_server(
    source_str: &str,
    ready_file: &std::path::Path,
) -> Result<(std::process::Child, String), String> {
    let mut child = spawn_sync_serve(source_str, ready_file)?;
    match await_ready_addr(ready_file) {
        Ok(addr) => Ok((child, addr)),
        Err(error) => {
            abort_unready_sync_serve(&mut child, &error)?;
            Err(error)
        }
    }
}

fn stop_sync_server(child: &mut std::process::Child, phase: &str) -> Result<(), String> {
    child
        .kill()
        .map_err(|error| format!("failed to stop {phase} sync server: {error}"))?;
    child
        .wait()
        .map_err(|error| format!("failed to reap {phase} sync server: {error}"))?;
    Ok(())
}

struct LoopbackNodes {
    source: std::path::PathBuf,
    dest: std::path::PathBuf,
    node_a: String,
    node_b: String,
}

#[derive(Clone, Copy)]
struct PullEndpoint<'a> {
    node: &'a str,
    address: &'a str,
}

fn loopback_workspaces(dir: &std::path::Path) -> Result<LoopbackNodes, String> {
    let source = dir.join("source");
    let dest = dir.join("dest");
    init_populated_workspace(&source, dir)?;
    init_workspace(&dest)?;
    let node_a = node_identity(&source, "missing source nodeId")?;
    let node_b = node_identity(&dest, "missing dest nodeId")?;
    Ok(LoopbackNodes {
        source,
        dest,
        node_a,
        node_b,
    })
}

fn require_pull_denied(dest: &std::path::Path, node_a: &str) -> Result<(), String> {
    let dest_str = path_str(dest)?;
    let denied = run_cli_raw(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        node_a,
        "--scope",
        "project:cedar",
        "--discovery",
        "offline",
    ])?;
    if denied.status.success() {
        return Err("sync pull without authorization must fail closed".to_owned());
    }
    Ok(())
}

fn grant_pull_capability(
    source: &std::path::Path,
    node_b: &str,
    cap_path: &std::path::Path,
) -> Result<serde_json::Value, String> {
    run_cli_json(&[
        "sync",
        "cap",
        "grant",
        path_str(source)?,
        "--peer",
        node_b,
        "--scope",
        "project:cedar",
        "--authority",
        "sync-pull",
        "--ttl-secs",
        "300",
        "--max-depth",
        "0",
        "--out",
        path_str(cap_path)?,
    ])
}

fn pull_once(
    dest: &std::path::Path,
    endpoint: PullEndpoint<'_>,
    cap_path: &std::path::Path,
) -> Result<serde_json::Value, String> {
    let dest_str = path_str(dest)?;
    let cap = path_str(cap_path)?;
    run_cli_json(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        endpoint.node,
        "--scope",
        "project:cedar",
        "--cap",
        cap,
        "--peer-addr",
        endpoint.address,
        "--discovery",
        "offline",
    ])
}

fn pull_once_raw(
    dest: &std::path::Path,
    endpoint: PullEndpoint<'_>,
    cap_path: &std::path::Path,
) -> Result<std::process::Output, String> {
    let dest_str = path_str(dest)?;
    let cap = path_str(cap_path)?;
    run_cli_raw(&[
        "sync",
        "pull",
        dest_str,
        "--peer",
        endpoint.node,
        "--scope",
        "project:cedar",
        "--cap",
        cap,
        "--peer-addr",
        endpoint.address,
        "--discovery",
        "offline",
    ])
}

fn require_initial_pull_healthy(pull: &serde_json::Value) -> Result<(), String> {
    if pull["verifyHealthy"] != serde_json::Value::Bool(true) {
        return Err(format!("initial sync pull not healthy: {pull}"));
    }
    Ok(())
}

fn require_pull_converged(pull: &serde_json::Value) -> Result<(), String> {
    if pull["disposition"].as_str() != Some("already-up-to-date") {
        return Err(format!(
            "second sync pull should converge as already-up-to-date, got {pull}"
        ));
    }
    Ok(())
}

fn run_healthy_loopback_pull(
    dir: &std::path::Path,
    nodes: &LoopbackNodes,
    cap_path: &std::path::Path,
) -> Result<(), String> {
    let ready = dir.join("ready-1.json");
    let (mut serve, addr) = spawn_offline_sync_server(path_str(&nodes.source)?, &ready)?;
    let endpoint = PullEndpoint {
        node: &nodes.node_a,
        address: &addr,
    };
    let pull_1 = pull_once(&nodes.dest, endpoint, cap_path);
    let pull_2 = pull_once(&nodes.dest, endpoint, cap_path);
    stop_sync_server(&mut serve, "first")?;
    require_initial_pull_healthy(&pull_1?)?;
    require_pull_converged(&pull_2?)
}

fn revoke_pull_token(
    dir: &std::path::Path,
    nodes: &LoopbackNodes,
    token_id: &str,
) -> Result<(), String> {
    let rev_file = dir.join("revoked.json");
    let revocation = CapabilityRevocation {
        token_id,
        reason: "revoke-eval",
    };
    revoke_capability(&nodes.source, revocation, &rev_file)
}

fn require_revoked_pull_blocked(
    dir: &std::path::Path,
    nodes: &LoopbackNodes,
    cap_path: &std::path::Path,
) -> Result<(), String> {
    let ready = dir.join("ready-2.json");
    let (mut serve, addr) = spawn_offline_sync_server(path_str(&nodes.source)?, &ready)?;
    let endpoint = PullEndpoint {
        node: &nodes.node_a,
        address: &addr,
    };
    let blocked = pull_once_raw(&nodes.dest, endpoint, cap_path);
    stop_sync_server(&mut serve, "second")?;
    let blocked_out = blocked?;
    if blocked_out.status.success() {
        return Err("revoked capability token must be rejected during sync pull".to_owned());
    }
    Ok(())
}

fn run_revoked_loopback_pull(
    dir: &std::path::Path,
    nodes: &LoopbackNodes,
    cap_path: &std::path::Path,
    token_id: &str,
) -> Result<(), String> {
    revoke_pull_token(dir, nodes, token_id)?;
    require_revoked_pull_blocked(dir, nodes, cap_path)
}

fn iroh_loopback_sync_and_rbsr() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let nodes = loopback_workspaces(dir.path())?;
    require_pull_denied(&nodes.dest, &nodes.node_a)?;
    let cap_path = dir.path().join("cap-pull.json");
    let grant = grant_pull_capability(&nodes.source, &nodes.node_b, &cap_path)?;
    let token_id = capability_token(&grant, "cap grant missing tokenId")?;
    run_healthy_loopback_pull(dir.path(), &nodes, &cap_path)?;
    run_revoked_loopback_pull(dir.path(), &nodes, &cap_path, &token_id)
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

fn init_code_repo(repo: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(repo.join("src")).map_err(|error| error.to_string())?;
    let _ = run_git(repo, &["init", "-q"])?;
    let _ = run_git(repo, &["config", "user.email", "eval@mneme.local"])?;
    let _ = run_git(repo, &["config", "user.name", "Mneme Eval"])?;
    std::fs::write(
        repo.join("src/lib.rs"),
        "pub fn alpha_entry() -> u32 {\n    beta_helper()\n}\n\nfn beta_helper() -> u32 {\n    42\n}\n",
    )
    .map_err(|error| error.to_string())?;
    let _ = run_git(repo, &["add", "."])?;
    let _ = run_git(repo, &["commit", "-q", "-m", "initial"])?;
    Ok(())
}

fn replace_code_helper(repo: &std::path::Path) -> Result<(), String> {
    std::fs::write(
        repo.join("src/lib.rs"),
        "pub fn alpha_entry() -> u32 {\n    gamma_helper()\n}\n\nfn gamma_helper() -> u32 {\n    99\n}\n",
    )
    .map_err(|error| error.to_string())?;
    let _ = run_git(repo, &["add", "."])?;
    let _ = run_git(repo, &["commit", "-q", "-m", "replace helper"])?;
    Ok(())
}

fn live_entity_labels(
    vault: &std::path::Path,
) -> Result<std::collections::BTreeSet<String>, String> {
    let ws = mneme_store::Workspace::open(vault, fixed_clock_config())
        .map_err(|error| error.to_string())?;
    let snap = ws.snapshot().map_err(|error| error.to_string())?;
    let labels = snap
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
    Ok(labels)
}

fn require_incremental_symbols(labels: &std::collections::BTreeSet<String>) -> Result<(), String> {
    if !labels.contains("alpha_entry") || !labels.contains("gamma_helper") {
        return Err(format!(
            "incremental code index missing expected symbols: {labels:?}"
        ));
    }
    if labels.contains("beta_helper") {
        return Err(format!(
            "incremental code index failed to retire removed symbol beta_helper: {labels:?}"
        ));
    }
    Ok(())
}

fn code_index_symbols_and_incremental() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let repo = dir.path().join("repo");
    let vault = dir.path().join("vault");
    init_code_repo(&repo)?;
    init_workspace(&vault)?;
    let _idx1 = run_code_index(&vault, &repo)?;
    // Modify file: remove beta_helper, add gamma_helper, commit, and run incremental index.
    replace_code_helper(&repo)?;
    let _idx2 = run_code_index(&vault, &repo)?;
    let labels = live_entity_labels(&vault)?;
    require_incremental_symbols(&labels)
}

struct MockHttpResponse {
    status: &'static str,
    content_type: &'static str,
    body: &'static [u8],
}

fn ingest_fixture_response(req_path: &str) -> MockHttpResponse {
    match req_path {
        "/api/query?id_list=2611.18859" => MockHttpResponse {
            status: "200 OK",
            content_type: "application/atom+xml",
            body: ARXIV_ATOM_XML.as_bytes(),
        },
        "/pdf/2611.18859.pdf" => MockHttpResponse {
            status: "200 OK",
            content_type: "application/pdf",
            body: b"%PDF-1.4\n%offline-eval\n",
        },
        _ => MockHttpResponse {
            status: "404 Not Found",
            content_type: "text/plain",
            body: b"not found",
        },
    }
}

fn emit_http_response(stream: &mut std::net::TcpStream, response: MockHttpResponse) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        response.status,
        response.content_type,
        response.body.len()
    );
    if stream.write_all(header.as_bytes()).is_err() {
        return;
    }
    stream.write_all(response.body).ok();
}

fn respond_to_ingest(stream: &mut std::net::TcpStream, req_path: &str) -> bool {
    if req_path == "/shutdown" {
        // The request itself is the shutdown signal; a client that
        // closed early simply sees the connection end.
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .ok();
        return false;
    }
    emit_http_response(stream, ingest_fixture_response(req_path));
    true
}

fn serve_ingest_request(stream: &mut std::net::TcpStream) -> bool {
    let mut buf = [0_u8; MOCK_HTTP_BUF_BYTES];
    let Ok(read_len) = stream.read(&mut buf) else {
        return true;
    };
    let req = String::from_utf8_lossy(&buf[..read_len]);
    let req_path = req
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    respond_to_ingest(stream, req_path)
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
            if !serve_ingest_request(&mut stream) {
                break;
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

fn open_system_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, String> {
    mneme_store::Workspace::open(
        root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| error.to_string())
}

fn require_ingest_receipts(
    first: &serde_json::Value,
    second: &serde_json::Value,
) -> Result<(), String> {
    if first["committed"] != serde_json::Value::Bool(true)
        || first["replayed"] != serde_json::Value::Bool(false)
        || first["citekey"].as_str() != Some("quek2026memo")
    {
        return Err(format!("unexpected first ingest receipt: {first}"));
    }
    if second["replayed"] != serde_json::Value::Bool(true) {
        return Err(format!(
            "second identical ingest must replay idempotently, got {second}"
        ));
    }
    Ok(())
}

fn derived_document_policy() -> mneme_doc::DocumentPolicy {
    mneme_doc::DocumentPolicy {
        allowed_roots: vec![String::new()],
        max_depth: 8,
        max_inputs: 64,
        max_total_source_bytes: 4 * 1024 * 1024,
        max_expanded_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn derived_render_config() -> mneme_doc::RenderConfig {
    mneme_doc::RenderConfig {
        version: mneme_doc::RENDER_CONFIG_VERSION.to_owned(),
        include_entity_metadata: true,
        max_output_bytes: 8 * 1024 * 1024,
        max_time_ms: 1_000,
    }
}

fn derived_import_request(
    scope: mneme_core::ScopeId,
    base_revision: mneme_core::WorkspaceRevisionId,
) -> mneme_doc::ImportRequest {
    mneme_doc::ImportRequest {
        actor: "eval-converter".to_owned(),
        scope,
        base_revision,
        idempotency_key: "derived-provenance-check".to_owned(),
        document_id: None,
        path: "derived/memo.adoc".to_owned(),
        title: Some("Derived Memo".to_owned()),
        policy: derived_document_policy(),
        render_config: derived_render_config(),
    }
}

fn save_derived_document(
    workspace: &mut mneme_store::Workspace,
    origin_pin: mneme_core::SourcePin,
) -> Result<mneme_doc::DocumentRevision, String> {
    let derivation = mneme_core::DerivedAcquisition::new(origin_pin, "eval-converter", "1.0.0")
        .map_err(|error| error.to_owned())?;
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::User, "papers")
        .map_err(|error| error.to_string())?;
    let base_rev = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    let request = derived_import_request(scope, base_rev);
    let mut docs = mneme_doc::Documents::new(workspace);
    docs.save_derived_source(
        request,
        b"= Derived Memo\n\nDerived from captured PDF.\n",
        &derivation,
    )
    .map_err(|error| error.to_string())
}

fn identifier_ingest_and_derived_source() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir.path().join("vault");
    init_workspace(&root)?;
    let (base_url, handle) = spawn_local_ingest_fixture_server()?;
    let first = ingest_arxiv_pdf(&root, &base_url);
    let second = ingest_arxiv_pdf(&root, &base_url);
    shutdown_local_server(&base_url, handle)?;
    require_ingest_receipts(&first?, &second?)?;
    // Exercise `Documents::save_derived_source` directly with `DerivedAcquisition` provenance.
    let mut ws = open_system_workspace(&root)?;
    let origin_pin = ingested_source_pin(&ws)?;
    let derived_rev = save_derived_document(&mut ws, origin_pin)?;
    assert_derived_source(&mut ws, &derived_rev, origin_pin)
}

fn escape_pdf_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn pdf_content_stream(lines: &[&str]) -> String {
    let mut stream = String::from("BT\n/F1 12 Tf\n72 720 Td\n");
    for (idx, line) in lines.iter().enumerate() {
        if idx > 0 {
            stream.push_str("0 -18 Td\n");
        }
        let escaped = escape_pdf_text(line);
        stream.push_str(&format!("({escaped}) Tj\n"));
    }
    stream.push_str("ET\n");
    stream
}

fn pdf_objects(title: &str, stream: String) -> Vec<String> {
    let escaped_title = escape_pdf_text(title);
    vec![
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
    ]
}

fn append_xref(pdf: &mut Vec<u8>, offsets: &[usize]) {
    let table_count = offsets.len().saturating_add(1);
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
}

fn build_synthetic_pdf(title: &str, lines: &[&str]) -> Vec<u8> {
    let stream = pdf_content_stream(lines);
    let objects = pdf_objects(title, stream);
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for obj in &objects {
        offsets.push(pdf.len());
        pdf.extend_from_slice(obj.as_bytes());
    }
    append_xref(&mut pdf, &offsets);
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

fn synthetic_pdf_bytes() -> Vec<u8> {
    build_synthetic_pdf(
        "Synthetic Paper Title",
        &[
            "TECHNICAL NOTE",
            "1. Overview",
            "Mneme preserves immutable originals during deterministic PDF conversion.",
        ],
    )
}

fn synthetic_pdf_pin() -> mneme_core::SourcePin {
    mneme_core::SourcePin::new(
        mneme_core::RecordId::from_bytes([PDF_SOURCE_SEED; 16]),
        mneme_core::RevisionId::from_bytes([PDF_SOURCE_SEED.wrapping_add(1); 16]),
    )
}

fn seed_synthetic_pdf(
    root: &std::path::Path,
    pdf_pin: mneme_core::SourcePin,
    pdf_bytes: &[u8],
) -> Result<(), String> {
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_string())?;
    let mut ws = mneme_store::Workspace::create(root, fixed_clock_config())
        .map_err(|error| error.to_string())?;
    let (record, blob) = captured_pdf_source(&scope, pdf_bytes, pdf_pin)?;
    let base = ws.current_revision().map_err(|error| error.to_string())?;
    commit_pdf_seed(&mut ws, base, &scope, record, blob)?;
    drop(ws);
    Ok(())
}

fn convert_synthetic_pdf(
    root: &std::path::Path,
    out_dir: &std::path::Path,
    pdf_pin: mneme_core::SourcePin,
) -> Result<serde_json::Value, String> {
    run_cli_json(&[
        "pages",
        "convert",
        path_str(root)?,
        "--scope",
        "project:cedar",
        "--source",
        &format!(
            "{}/{}",
            pdf_pin.source().to_hex(),
            pdf_pin.revision().to_hex()
        ),
        "--format",
        "both",
        "--backend",
        "pdftotext",
        "--out",
        path_str(out_dir)?,
    ])
}

fn require_derived_link(
    root: &std::path::Path,
    converted: &serde_json::Value,
    pdf_pin: mneme_core::SourcePin,
) -> Result<(), String> {
    let (ds_id, ds_rev) = derived_source_pin(converted)?;
    let mut reopened = mneme_store::Workspace::open(root, fixed_clock_config())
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

fn pages_convert_synthetic_pdf() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir.path().join("vault");
    let out_dir = dir.path().join("out");
    let pdf_pin = synthetic_pdf_pin();
    let pdf_bytes = synthetic_pdf_bytes();
    seed_synthetic_pdf(&root, pdf_pin, &pdf_bytes)?;
    let converted = convert_synthetic_pdf(&root, &out_dir, pdf_pin)?;
    assert_preserved_original(&converted)?;
    assert_converted_outputs(&converted)?;
    require_derived_link(&root, &converted, pdf_pin)
}

#[derive(Clone, Copy)]
struct MinerRefs {
    entity: mneme_core::RecordId,
    source: mneme_core::RecordId,
    assertion: mneme_core::RecordId,
    evidence: mneme_core::RecordId,
}

type MinerFields<const N: usize> = [(mneme_core::Symbol, mneme_core::Value); N];

struct MinerProposal<'a> {
    cursor: &'a str,
    records: Vec<serde_json::Value>,
    file_path: &'a str,
}

fn miner_refs() -> MinerRefs {
    MinerRefs {
        entity: mneme_core::RecordId::from_bytes([MINER_ENTITY_SEED; 16]),
        source: mneme_core::RecordId::from_bytes([MINER_SOURCE_SEED; 16]),
        assertion: mneme_core::RecordId::from_bytes([MINER_ASSERTION_SEED; 16]),
        evidence: mneme_core::RecordId::from_bytes([MINER_EVIDENCE_SEED; 16]),
    }
}

fn miner_timestamp() -> Result<mneme_core::RecordedTime, String> {
    let parsed =
        mneme_core::Timestamp::parse("2026-11-26T00:00:00Z").map_err(|error| error.to_string())?;
    Ok(mneme_core::RecordedTime::new(parsed, 1))
}

fn miner_revision(seed: u8) -> mneme_core::RevisionId {
    mneme_core::RevisionId::from_bytes([seed.wrapping_add(MINER_REV_OFFSET); 16])
}

/// One symbol-valued payload field in a miner fixture record.
fn symbol_field(field: (&str, &str)) -> (mneme_core::Symbol, mneme_core::Value) {
    (
        mneme_core::Symbol::from(field.0),
        mneme_core::Value::symbol(field.1),
    )
}

/// One string-valued payload field in a miner fixture record.
fn string_field(field: (&str, &str)) -> (mneme_core::Symbol, mneme_core::Value) {
    (
        mneme_core::Symbol::from(field.0),
        mneme_core::Value::string(field.1.to_owned()),
    )
}

fn miner_entity(
    scope: &mneme_core::ScopeId,
    ts: mneme_core::RecordedTime,
    refs: MinerRefs,
) -> mneme_core::RecordEnvelope {
    let payload = miner_entity_payload();
    mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: refs.entity,
        revision_id: miner_revision(MINER_ENTITY_SEED),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload,
    }
}

fn miner_entity_payload() -> mneme_core::Payload {
    mneme_core::Payload::new([
        symbol_field(("entity-type", "note")),
        string_field(("label", "miner-eval-target")),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary([]),
        ),
    ])
}

fn miner_source(
    scope: &mneme_core::ScopeId,
    ts: mneme_core::RecordedTime,
    refs: MinerRefs,
    retained: mneme_core::RetainedSource,
) -> mneme_core::RecordEnvelope {
    let payload = miner_source_payload(retained);
    mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::SourceRevision,
        record_id: refs.source,
        revision_id: miner_revision(MINER_SOURCE_SEED),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload,
    }
}

fn miner_source_payload(retained: mneme_core::RetainedSource) -> mneme_core::Payload {
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("content"),
            mneme_core::SourceContent::Retained(retained).to_value(),
        ),
        (
            mneme_core::Symbol::from("acquisition"),
            mneme_core::Acquisition::Imported.to_value(),
        ),
    ])
}

fn miner_assertion_core(refs: MinerRefs) -> MinerFields<3> {
    let subject =
        mneme_core::Reference::local(refs.entity, mneme_core::RecordKind::Entity).to_value();
    [
        (mneme_core::Symbol::from("subject"), subject),
        (
            mneme_core::Symbol::from("predicate"),
            mneme_core::Value::symbol("claims"),
        ),
        (
            mneme_core::Symbol::from("value"),
            mneme_core::Value::string("miner-proposal"),
        ),
    ]
}

fn miner_assertion_meta(refs: MinerRefs) -> MinerFields<6> {
    let evidence =
        mneme_core::Reference::local(refs.evidence, mneme_core::RecordKind::Evidence).to_value();
    [
        symbol_field(("stance", "affirm")),
        symbol_field(("lifecycle", "proposed")),
        symbol_field(("origin", "model-extraction")),
        string_field(("asserted-by", "eval-miner")),
        (
            mneme_core::Symbol::from("valid-time"),
            mneme_core::ValidTime::Unknown.to_value(),
        ),
        (
            mneme_core::Symbol::from("evidence"),
            mneme_core::Value::set([evidence]),
        ),
    ]
}

fn miner_assertion(
    scope: &mneme_core::ScopeId,
    ts: mneme_core::RecordedTime,
    refs: MinerRefs,
) -> mneme_core::RecordEnvelope {
    let payload = mneme_core::Payload::new(
        miner_assertion_core(refs)
            .into_iter()
            .chain(miner_assertion_meta(refs)),
    );
    mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Assertion,
        record_id: refs.assertion,
        revision_id: miner_revision(MINER_ASSERTION_SEED),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload,
    }
}

fn miner_evidence_links(refs: MinerRefs, span: mneme_core::SourceSpan) -> MinerFields<3> {
    let assertion =
        mneme_core::Reference::local(refs.assertion, mneme_core::RecordKind::Assertion).to_value();
    let source = mneme_core::Reference::local(refs.source, mneme_core::RecordKind::SourceRevision)
        .to_value();
    [
        (mneme_core::Symbol::from("assertion"), assertion),
        (mneme_core::Symbol::from("source"), source),
        (mneme_core::Symbol::from("span"), span.to_value()),
    ]
}

fn miner_evidence_trail(refs: MinerRefs, quote: &str) -> MinerFields<4> {
    let ancestry =
        mneme_core::Reference::local(refs.source, mneme_core::RecordKind::SourceRevision)
            .to_value();
    [
        symbol_field(("relation", "supports")),
        symbol_field(("origin", "model-extraction")),
        (
            mneme_core::Symbol::from("ancestry"),
            mneme_core::Value::set([ancestry]),
        ),
        string_field(("quote", quote)),
    ]
}

fn miner_evidence(
    scope: &mneme_core::ScopeId,
    ts: mneme_core::RecordedTime,
    refs: MinerRefs,
    span: mneme_core::SourceSpan,
    quote: &str,
) -> mneme_core::RecordEnvelope {
    let payload = mneme_core::Payload::new(
        miner_evidence_links(refs, span)
            .into_iter()
            .chain(miner_evidence_trail(refs, quote)),
    );
    mneme_core::RecordEnvelope {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Evidence,
        record_id: refs.evidence,
        revision_id: miner_revision(MINER_EVIDENCE_SEED),
        predecessor: None,
        scope: scope.clone(),
        recorded: ts,
        payload,
    }
}

fn miner_quote_span(quote: &str) -> Result<mneme_core::SourceSpan, String> {
    let quote_len = u64::try_from(quote.len()).map_err(|_| "quote length overflow".to_owned())?;
    let end = quote_len
        .checked_sub(1)
        .ok_or_else(|| "quote must be non-empty".to_owned())?;
    mneme_core::SourceSpan::new(0, end).map_err(|error| error.to_owned())
}

fn miner_source_records(
    scope: &mneme_core::ScopeId,
    ts: mneme_core::RecordedTime,
    refs: MinerRefs,
    source_bytes: &[u8],
    quote: &str,
) -> Result<Vec<mneme_core::RecordEnvelope>, String> {
    let digest = mneme_core::ContentDigest::of_source_bytes(source_bytes);
    let source_len = u64::try_from(source_bytes.len()).map_err(|_| "length overflow".to_owned())?;
    let retained = mneme_core::RetainedSource::new(digest, source_len, "text/plain")
        .map_err(|error| error.to_string())?;
    let span = miner_quote_span(quote)?;
    Ok(vec![
        miner_entity(scope, ts, refs),
        miner_source(scope, ts, refs, retained),
        miner_assertion(scope, ts, refs),
        miner_evidence(scope, ts, refs, span, quote),
    ])
}

fn miner_quoted_records(
    scope: &mneme_core::ScopeId,
    source_bytes: &[u8],
    quote: &str,
) -> Result<Vec<serde_json::Value>, String> {
    let ts = miner_timestamp()?;
    let records = miner_source_records(scope, ts, miner_refs(), source_bytes, quote)?;
    Ok(records
        .into_iter()
        .map(|rec| mneme_core::encode_value(&rec.to_value()))
        .collect())
}

fn prepare_miner_workspace(
    root: &std::path::Path,
    quote: &str,
) -> Result<std::path::PathBuf, String> {
    let working = root.join(mneme_store::payload::WORKING_DIRECTORY);
    std::fs::create_dir_all(&working).map_err(|error| error.to_string())?;
    let source = working.join("source.txt");
    std::fs::write(&source, quote.as_bytes()).map_err(|error| error.to_string())?;
    Ok(source)
}

fn write_miner_script(temp: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let script = temp.join("eval-miner.sh");
    let script_body = "#!/bin/sh\nset -eu\nreq=$(cat)\nbase=$(printf '%s' \"$req\" | sed -n 's/.*\"baseRevision\":\"\\([^\"]*\\)\".*/\\1/p')\nsed \"s/__BASE__/$base/g\" \"$1\"\n";
    std::fs::write(&script, script_body).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    {
        let mut perms = std::fs::metadata(&script)
            .map_err(|error| error.to_string())?
            .permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).map_err(|error| error.to_string())?;
    }
    Ok(script)
}

fn write_miner_proposal(path: &std::path::Path, proposal: MinerProposal<'_>) -> Result<(), String> {
    let body = serde_json::json!({
        "format": "mneme.miner-proposal",
        "version": 1,
        "minerId": "eval-miner",
        "minerVersion": "0.1.0",
        "baseRevision": "__BASE__",
        "newCursor": proposal.cursor,
        "records": proposal.records,
        "sourceBlobs": [{ "filePath": proposal.file_path, "mediaType": "text/plain" }],
        "diagnostics": []
    });
    let encoded = serde_json::to_string(&body).map_err(|error| error.to_string())?;
    std::fs::write(path, encoded).map_err(|error| error.to_string())
}

fn miner_run_args<'a>(
    root: &'a std::path::Path,
    miner: &'a std::path::Path,
    proposal: &'a std::path::Path,
    max_records: Option<&'a str>,
) -> Result<Vec<&'a str>, String> {
    let root_str = path_str(root)?;
    let miner_str = path_str(miner)?;
    let proposal_str = path_str(proposal)?;
    let mut args = vec!["miner", "run", root_str, "--scope", "project:cedar"];
    if let Some(limit) = max_records {
        args.extend(["--max-records", limit]);
    }
    args.extend(["--exec", miner_str, "--", proposal_str]);
    Ok(args)
}

fn miner_run_raw(
    root: &std::path::Path,
    miner: &std::path::Path,
    proposal: &std::path::Path,
    max_records: Option<&str>,
) -> Result<std::process::Output, String> {
    run_cli_raw(&miner_run_args(root, miner, proposal, max_records)?)
}

fn miner_run_json(
    root: &std::path::Path,
    miner: &std::path::Path,
    proposal: &std::path::Path,
) -> Result<serde_json::Value, String> {
    run_cli_json(&miner_run_args(root, miner, proposal, None)?)
}

fn require_path_escape_rejected(
    root: &std::path::Path,
    miner: &std::path::Path,
    temp: &std::path::Path,
) -> Result<(), String> {
    let outside_secret = temp.join("outside-secret.txt");
    std::fs::write(&outside_secret, b"OUTSIDE_SECRET_DATA").map_err(|error| error.to_string())?;
    let escape_prop = temp.join("escape.json");
    let proposal = MinerProposal {
        cursor: "cursor-escape",
        records: Vec::new(),
        file_path: path_str(&outside_secret)?,
    };
    write_miner_proposal(&escape_prop, proposal)?;
    let escape_out = miner_run_raw(root, miner, &escape_prop, None)?;
    if escape_out.status.success() {
        return Err("miner path escape outside workspace must fail closed".to_owned());
    }
    Ok(())
}

fn write_valid_proposal(
    temp: &std::path::Path,
    scope: &mneme_core::ScopeId,
    allowed_file: &std::path::Path,
    quote: &str,
) -> Result<std::path::PathBuf, String> {
    let records = miner_quoted_records(scope, quote.as_bytes(), quote)?;
    let proposal_path = temp.join("valid.json");
    let proposal = MinerProposal {
        cursor: "cursor-valid-1",
        records,
        file_path: path_str(allowed_file)?,
    };
    write_miner_proposal(&proposal_path, proposal)?;
    Ok(proposal_path)
}

fn require_over_budget_rejected(over_budget: &std::process::Output) -> Result<(), String> {
    if over_budget.status.success() {
        return Err("miner proposal exceeding --max-records must fail closed".to_owned());
    }
    Ok(())
}

fn require_accepted_proposal(ok_json: &serde_json::Value) -> Result<(), String> {
    if ok_json["committed"] != serde_json::Value::Bool(true)
        || ok_json["recordCount"].as_u64() != Some(4)
    {
        return Err(format!("expected 4 committed miner records, got {ok_json}"));
    }
    Ok(())
}

fn require_proposed_assertion(root: &std::path::Path) -> Result<(), String> {
    let ws = mneme_store::Workspace::open(root, fixed_clock_config())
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

fn miner_run_and_budget_enforcement() -> Result<(), String> {
    let temp = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = temp.path().join("workspace");
    init_workspace(&root)?;
    let quote = "Deterministic miner evidence quote";
    let allowed_file = prepare_miner_workspace(&root, quote)?;
    let miner_script = write_miner_script(temp.path())?;
    // 1. Path-escape `filePath` outside workspace MUST fail closed.
    require_path_escape_rejected(&root, &miner_script, temp.path())?;
    // 2. Valid proposal inside working/ with 4 records: refused under --max-records 1, accepted under default.
    let scope = mneme_core::ScopeId::new(mneme_core::ScopeClass::Project, "cedar")
        .map_err(|error| error.to_string())?;
    let valid_prop = write_valid_proposal(temp.path(), &scope, &allowed_file, quote)?;
    let over_budget = miner_run_raw(&root, &miner_script, &valid_prop, Some("1"))?;
    require_over_budget_rejected(&over_budget)?;
    let ok_json = miner_run_json(&root, &miner_script, &valid_prop)?;
    require_accepted_proposal(&ok_json)?;
    // Verify committed assertion stayed `proposed`.
    require_proposed_assertion(&root)
}

struct WorkspaceProposal<'a> {
    file: &'a str,
    digest: &'a str,
    claim_text: &'a str,
    subject: &'a str,
}

fn write_workspace_proposal(
    dir: &std::path::Path,
    proposal: WorkspaceProposal<'_>,
) -> Result<std::path::PathBuf, String> {
    let path = dir.join(proposal.file);
    let body = serde_json::json!({
        "source_digest": proposal.digest,
        "session_id": "eval-gw-session",
        "surprise_score": 0.9,
        "claim_text": proposal.claim_text,
        "scope": "project:demo",
        "evidence_refs": ["episode-1/step-1"],
        "subject": proposal.subject,
        "predicate": "tls-policy"
    });
    let encoded = serde_json::to_vec(&body).map_err(|error| error.to_string())?;
    std::fs::write(&path, encoded).map_err(|error| error.to_string())?;
    Ok(path)
}

fn propose_consolidation(
    root: &std::path::Path,
    path: &std::path::Path,
    at: &str,
) -> Result<serde_json::Value, String> {
    let root_str = path_str(root)?;
    run_cli_json(&[
        "memory",
        "propose-consolidation",
        root_str,
        "--input",
        path_str(path)?,
        "--at",
        at,
    ])
}

fn require_not_promoted(receipt: &serde_json::Value) -> Result<(), String> {
    if receipt["promoted"] != serde_json::Value::Bool(false) {
        return Err("provisional consolidation must not auto-promote".to_owned());
    }
    Ok(())
}

fn proposal_id(receipt: &serde_json::Value) -> Result<String, String> {
    let id = receipt["proposal_id"]
        .as_str()
        .ok_or_else(|| "missing proposal_id".to_owned())?;
    Ok(id.to_owned())
}

fn seed_workspace_proposals(
    dir: &std::path::Path,
    root: &std::path::Path,
    at: &str,
) -> Result<Vec<String>, String> {
    let mut proposal_ids = Vec::with_capacity(WORKSPACE_PROPOSALS.len());
    for (file, digest, claim_text, subject) in WORKSPACE_PROPOSALS {
        let proposal = WorkspaceProposal {
            file,
            digest,
            claim_text,
            subject,
        };
        let path = write_workspace_proposal(dir, proposal)?;
        let receipt = propose_consolidation(root, &path, at)?;
        require_not_promoted(&receipt)?;
        proposal_ids.push(proposal_id(&receipt)?);
    }
    Ok(proposal_ids)
}

fn before_promotion_query(
    root: &std::path::Path,
    query_at: &str,
) -> Result<serde_json::Value, String> {
    run_cli_json(&[
        "memory",
        "workspace-query",
        path_str(root)?,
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
    ])
}

fn require_before_promotion(root: &std::path::Path, query_at: &str) -> Result<(), String> {
    let before = before_promotion_query(root, query_at)?;
    if before["items"].as_array().map(Vec::len) != Some(0)
        || before["epistemic_summary"]["provisional_excluded"].as_u64() != Some(3)
    {
        return Err(format!(
            "before promotion, expected 0 active items and 3 provisional_excluded, got {before}"
        ));
    }
    Ok(())
}

fn promote_proposals(
    root: &std::path::Path,
    proposal_ids: &[String],
    at: &str,
) -> Result<(), String> {
    let root_str = path_str(root)?;
    for pid in proposal_ids {
        let _ = run_cli_json(&[
            "memory",
            "review-consolidation",
            root_str,
            "--proposal",
            pid,
            "--action",
            "promote",
            "--at",
            at,
        ])?;
    }
    Ok(())
}

fn bounded_workspace_query(
    root: &std::path::Path,
    query_at: &str,
) -> Result<std::process::Output, String> {
    let root_str = path_str(root)?;
    run_cli_raw(&[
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
    ])
}

fn require_query_succeeded(output: &std::process::Output) -> Result<(), String> {
    if !output.status.success() {
        return Err(format!(
            "bounded workspace-query failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(())
}

fn bounded_query_json(output: &std::process::Output) -> Result<serde_json::Value, String> {
    if output.stdout.len() > GW_MAX_BYTES_CEILING {
        return Err(format!(
            "workspace-query stdout ({}) exceeded --max-bytes {GW_MAX_BYTES_CEILING}",
            output.stdout.len()
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

fn require_bounded_items(bounded_json: &serde_json::Value) -> Result<(), String> {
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

fn require_bounded_query(output: &std::process::Output) -> Result<(), String> {
    require_query_succeeded(output)?;
    require_bounded_items(&bounded_query_json(output)?)
}

fn global_workspace_budgets() -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|error| error.to_string())?;
    let root = dir.path().join("ws");
    init_workspace(&root)?;
    let at = "2026-11-24T18:00:00Z";
    let query_at = "2026-11-24T18:05:00Z";
    let proposal_ids = seed_workspace_proposals(dir.path(), &root, at)?;
    // Before promotion, workspace-query must exclude all 3 provisional proposals.
    require_before_promotion(&root, query_at)?;
    // Promote all 3 proposals explicitly.
    promote_proposals(&root, &proposal_ids, query_at)?;
    // Query with --max-items 2 and --max-bytes 4096: hard cap at <= 2 items and <= 4096 stdout bytes.
    require_bounded_query(&bounded_workspace_query(&root, query_at)?)
}

struct ClusterSeed {
    records: Vec<mneme_store::RecordDraft>,
    ids: Vec<mneme_core::RecordId>,
    proposed_edge: mneme_core::RecordId,
}

fn bounded_index(idx: usize, message: &str) -> Result<u8, String> {
    u8::try_from(idx).map_err(|_| message.to_owned())
}

fn topic_payload(idx: usize) -> mneme_core::Payload {
    mneme_core::Payload::new([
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
    ])
}

fn topic_entity_draft(
    id: mneme_core::RecordId,
    seed: u8,
    scope: &mneme_core::ScopeId,
    idx: usize,
) -> mneme_store::RecordDraft {
    mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Entity,
        record_id: id,
        revision_id: mneme_core::RevisionId::from_bytes([seed.wrapping_add(REVISION_OFFSET); 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: topic_payload(idx),
    }
}

fn cluster_entity_records(
    scope: &mneme_core::ScopeId,
    records: &mut Vec<mneme_store::RecordDraft>,
) -> Result<Vec<mneme_core::RecordId>, String> {
    let mut ids = Vec::with_capacity(CLUSTER_ENTITY_COUNT);
    for idx in 0..CLUSTER_ENTITY_COUNT {
        let index_byte = bounded_index(idx, "index overflow")?;
        let seed = CLUSTER_ENTITY_BASE.wrapping_add(index_byte);
        let id = mneme_core::RecordId::from_bytes([seed; 16]);
        ids.push(id);
        records.push(topic_entity_draft(id, seed, scope, idx));
    }
    Ok(ids)
}

fn relation_properties(
    idx: usize,
    edge_id: mneme_core::RecordId,
) -> (
    Vec<(mneme_core::Value, mneme_core::Value)>,
    Option<mneme_core::RecordId>,
) {
    if idx == 0 {
        (
            vec![(
                mneme_core::Value::symbol("status"),
                mneme_core::Value::symbol("proposed"),
            )],
            Some(edge_id),
        )
    } else {
        (Vec::new(), None)
    }
}

fn relation_payload(
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    properties: Vec<(mneme_core::Value, mneme_core::Value)>,
) -> mneme_core::Payload {
    let from_ref = mneme_core::Reference::local(from, mneme_core::RecordKind::Entity).to_value();
    let to_ref = mneme_core::Reference::local(to, mneme_core::RecordKind::Entity).to_value();
    mneme_core::Payload::new([
        (
            mneme_core::Symbol::from("relation-type"),
            mneme_core::Value::symbol("related_to"),
        ),
        (mneme_core::Symbol::from("from"), from_ref),
        (mneme_core::Symbol::from("to"), to_ref),
        (
            mneme_core::Symbol::from("properties"),
            mneme_core::Value::dictionary(properties),
        ),
    ])
}

fn topic_relation_draft(
    scope: &mneme_core::ScopeId,
    from: mneme_core::RecordId,
    to: mneme_core::RecordId,
    seed: u8,
    idx: usize,
) -> (mneme_store::RecordDraft, Option<mneme_core::RecordId>) {
    let edge_id = mneme_core::RecordId::from_bytes([seed; 16]);
    let (properties, proposed_edge) = relation_properties(idx, edge_id);
    let draft = mneme_store::RecordDraft {
        schema_version: RECORD_SCHEMA_VERSION,
        kind: mneme_core::RecordKind::Relation,
        record_id: edge_id,
        revision_id: mneme_core::RevisionId::from_bytes([seed.wrapping_add(REVISION_OFFSET); 16]),
        predecessor: None,
        scope: scope.clone(),
        payload: relation_payload(from, to, properties),
    };
    (draft, proposed_edge)
}

fn cluster_relation_records(
    scope: &mneme_core::ScopeId,
    ids: &[mneme_core::RecordId],
    records: &mut Vec<mneme_store::RecordDraft>,
) -> Result<mneme_core::RecordId, String> {
    let mut proposed_edge = mneme_core::RecordId::from_bytes([CLUSTER_REL_BASE; 16]);
    for idx in 0..(CLUSTER_ENTITY_COUNT - 1) {
        let index_byte = bounded_index(idx, "edge index overflow")?;
        let seed = CLUSTER_REL_BASE.wrapping_add(index_byte);
        let (draft, proposed) =
            topic_relation_draft(scope, ids[idx], ids[idx.saturating_add(1)], seed, idx);
        if let Some(edge_id) = proposed {
            proposed_edge = edge_id;
        }
        records.push(draft);
    }
    Ok(proposed_edge)
}

fn cluster_seed(scope: &mneme_core::ScopeId) -> Result<ClusterSeed, String> {
    let mut records = Vec::with_capacity(CLUSTER_ENTITY_COUNT.saturating_mul(2));
    let ids = cluster_entity_records(scope, &mut records)?;
    let proposed_edge = cluster_relation_records(scope, &ids, &mut records)?;
    Ok(ClusterSeed {
        records,
        ids,
        proposed_edge,
    })
}

fn commit_cluster_seed(
    workspace: &mut mneme_store::Workspace,
    scope: mneme_core::ScopeId,
    records: Vec<mneme_store::RecordDraft>,
) -> Result<(), String> {
    let base = workspace
        .current_revision()
        .map_err(|error| error.to_string())?;
    workspace
        .commit(mneme_store::CommitCommand {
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
    Ok(())
}

fn capped_cluster_query() -> mneme_desktop::model::cluster::surface::ExplorerQuery {
    mneme_desktop::model::cluster::surface::ExplorerQuery {
        max_nodes: CLUSTER_CAP_NODES,
        max_edges: CLUSTER_CAP_EDGES,
        ..cluster_query_default()
    }
}

fn full_cluster_query() -> mneme_desktop::model::cluster::surface::ExplorerQuery {
    mneme_desktop::model::cluster::surface::ExplorerQuery {
        max_nodes: CLUSTER_FULL_NODES,
        max_edges: CLUSTER_FULL_EDGES,
        ..cluster_query_default()
    }
}

fn cluster_caps() -> Result<(usize, usize), String> {
    let cap_nodes =
        usize::try_from(CLUSTER_CAP_NODES).map_err(|_| "node cap conversion".to_owned())?;
    let cap_edges =
        usize::try_from(CLUSTER_CAP_EDGES).map_err(|_| "edge cap conversion".to_owned())?;
    Ok((cap_nodes, cap_edges))
}

fn require_graph_caps(
    capped: &mneme_desktop::model::cluster::surface::ExplorerGraph,
    caps: (usize, usize),
) -> Result<(), String> {
    let (cap_nodes, cap_edges) = caps;
    if capped.nodes.len() > cap_nodes || capped.edges.len() > cap_edges {
        return Err(format!(
            "cluster graph exceeded declared caps: nodes={} (max {}), edges={} (max {})",
            capped.nodes.len(),
            cap_nodes,
            capped.edges.len(),
            cap_edges
        ));
    }
    Ok(())
}

fn require_truncation_disclosure(
    capped: &mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> Result<(), String> {
    if !capped.coverage.node_limit_reached && !capped.coverage.edge_limit_reached {
        return Err("expected cluster graph coverage to flag reached cap".to_owned());
    }
    if !capped
        .coverage_label()
        .contains("omitted nodes/edges are not evidence of absence")
    {
        return Err("cluster graph coverage label omitted non-absence disclosure".to_owned());
    }
    Ok(())
}

fn require_capped_graph(
    capped: &mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> Result<(), String> {
    require_graph_caps(capped, cluster_caps()?)?;
    require_truncation_disclosure(capped)
}

fn require_full_graph(
    full: &mneme_desktop::model::cluster::surface::ExplorerGraph,
) -> Result<(), String> {
    if full.nodes.len() < CLUSTER_ENTITY_COUNT || full.edges.len() < CLUSTER_ENTITY_COUNT - 1 {
        return Err(format!(
            "expected all seeded entities and relations in uncapped graph, got {} nodes / {} edges",
            full.nodes.len(),
            full.edges.len()
        ));
    }
    Ok(())
}

fn require_node_inspection(
    vault: &mneme_desktop::notes::Vault,
    full: &mneme_desktop::model::cluster::surface::ExplorerGraph,
    ids: &[mneme_core::RecordId],
) -> Result<(), String> {
    let node_info = vault
        .inspect_cluster_node(full, ids[0])
        .map_err(|error| error.to_string())?;
    if node_info.node.canonical != ids[0] {
        return Err("inspect_cluster_node returned unexpected canonical id".to_owned());
    }
    Ok(())
}

fn require_edge_inspection(
    vault: &mneme_desktop::notes::Vault,
    full: &mneme_desktop::model::cluster::surface::ExplorerGraph,
    proposed_edge: mneme_core::RecordId,
) -> Result<(), String> {
    let edge_info = vault
        .inspect_cluster_edge(full, proposed_edge)
        .map_err(|error| error.to_string())?;
    if edge_info.edge.status != mneme_desktop::model::cluster::EdgeEpistemicStatus::Proposed {
        return Err(format!(
            "inspecting proposed edge must keep Proposed status, got {:?}",
            edge_info.edge.status
        ));
    }
    Ok(())
}

fn cluster_graph_bounds_and_inspection() -> Result<(), String> {
    let (_temp, root, vault) = super::ui::fresh_vault()?;
    let scope = vault.scope().clone();
    let mut ws = open_system_workspace(&root)?;
    let seed = cluster_seed(&scope)?;
    commit_cluster_seed(&mut ws, scope, seed.records)?;
    drop(ws);
    // 1. Bounded query enforces strict node/edge caps and reports truncation honestly.
    let capped = vault
        .cluster_graph(&capped_cluster_query())
        .map_err(|error| error.to_string())?;
    require_capped_graph(&capped)?;
    // 2. Full bounded query inspects node and proposed edge without promoting it.
    let full = vault
        .cluster_graph(&full_cluster_query())
        .map_err(|error| error.to_string())?;
    require_full_graph(&full)?;
    require_node_inspection(&vault, &full, &seed.ids)?;
    require_edge_inspection(&vault, &full, seed.proposed_edge)
}

#[cfg(test)]
mod tests {
    #[derive(Clone, Copy)]
    struct RegisteredSuite<'a> {
        suite: &'a str,
        relative: &'a str,
    }

    fn fixture_root() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/evaluation")
    }

    fn registered_fixture(registered: RegisteredSuite<'_>) -> crate::cases::ResolvedFixture {
        let root = fixture_root();
        let path = root.join(registered.relative);
        crate::cases::ResolvedFixture {
            entry: crate::cases::FixtureEntry {
                id: registered.suite.replace('/', "-"),
                suite: registered.suite.to_owned(),
                path: registered.relative.to_owned(),
                description: String::new(),
            },
            path,
        }
    }

    fn run_registered(registered: RegisteredSuite<'_>, runner: super::super::Executor) {
        let suite = registered.suite;
        let root = fixture_root();
        let outcome = runner(&root, &[registered_fixture(registered)]).expect("suite executes");
        assert_eq!(
            outcome.status,
            crate::summary::Status::Passed,
            "suite {suite} failed: {:?}",
            outcome.cases
        );
        assert!(!outcome.cases.is_empty(), "suite {suite} ran zero cases");
    }

    #[test]
    fn sync_p2p_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "sync/p2p",
                relative: "sync/p2p.json",
            },
            super::sync_p2p,
        );
    }

    #[test]
    fn code_indexing_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "code/indexing",
                relative: "code/indexing.json",
            },
            super::code_indexing,
        );
    }

    #[test]
    fn ingest_acquisition_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "ingest/acquisition",
                relative: "ingest/acquisition.json",
            },
            super::ingest_acquisition,
        );
    }

    #[test]
    fn miner_contract_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "workspace/miner",
                relative: "workspace/miner.json",
            },
            super::miner_contract,
        );
    }

    #[test]
    fn global_workspace_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "memory/global-workspace",
                relative: "memory/global-workspace.json",
            },
            super::global_workspace,
        );
    }

    #[test]
    fn cluster_graph_suite_passes() {
        run_registered(
            RegisteredSuite {
                suite: "ui/cluster-graph",
                relative: "ui/cluster-graph.json",
            },
            super::cluster_graph,
        );
    }
}
