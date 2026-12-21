//! End-to-end two-node Iroh QUIC Streamable HTTP MCP tests for `mnemed` (issue #183).
//!
//! Exercises the real `mnemed` and `mneme` binaries alongside in-process
//! `mneme_sync::SyncNode` clients over real Iroh QUIC (`/mneme/mcp-http/1`):
//! - `mneme_recall`, `mneme_compile_context`, `mneme_capabilities`, `mneme_command`,
//!   `GET /health`, and `GET /events` SSE invalidation;
//! - strict scope isolation across `project:cedar` and `project:oak`;
//! - delegated attenuated capability chains (`SyncPush` -> `ReadOnly`, `scope:*` -> `project:cedar`);
//! - live `peers.json` and `revocations.json` enforcement without daemon restart;
//! - negative security proof that unauthenticated/non-allowlisted peers, wrong-presenter,
//!   untrusted-root, expired, revoked, cross-scope, write-escalating, oversized, chunked,
//!   duplicate-header, and slowloris requests are rejected BEFORE workspace reads or writes occur;
//! - `RelayPreference::PrivateOnly` confinement with zero public relay fallbacks.

use std::io::{BufRead as _, Write as _};
use std::str::FromStr as _;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const ALPN: &[u8] = b"/mneme/mcp-http/1";
const AT: &str = "1970-01-01T00:00:00.000002Z";
const CEDAR: &str = "project:cedar";
const OAK: &str = "project:oak";

fn fail(message: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    message.into().into()
}

fn scope(local: &str) -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        local,
    )?)
}

fn symbol(name: &str) -> mneme_core::Symbol {
    mneme_core::Symbol::from(name)
}

fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = usize::from(chunk[0]);
        let b1 = usize::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = usize::from(chunk.get(2).copied().unwrap_or(0));
        out.push(char::from(TABLE[b0 >> 2]));
        out.push(char::from(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)]));
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[b2 & 0x3f]));
        }
    }
    out
}

fn encode_capability(token: &mneme_sync::CapabilityToken) -> TestResult<String> {
    let bytes = serde_json::to_vec(token)?;
    Ok(base64url_encode(&bytes))
}

fn command(operation: &str, payload: mneme_core::Value) -> serde_json::Value {
    mneme_core::encode_document(&mneme_core::Value::symbol_dictionary([
        (
            symbol("format"),
            mneme_core::Value::string("mneme.agent-command"),
        ),
        (symbol("version"), mneme_core::Value::integer(1)),
        (
            symbol("request-id"),
            mneme_core::Value::string(format!("iroh-{operation}")),
        ),
        (symbol("operation"), mneme_core::Value::symbol(operation)),
        (symbol("payload"), payload),
    ]))
}

fn record_fixture(
    target_scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
) -> TestResult<serde_json::Value> {
    let source = mneme_core::fixtures::source_revision();
    let pinned = mneme_core::Reference::Pinned {
        target: source.record_id,
        revision: source.revision_id,
        kind: mneme_core::RecordKind::SourceRevision,
    }
    .to_value();
    let records = mneme_core::fixtures::fixture_batch()
        .into_iter()
        .map(|mut record| {
            record.scope = target_scope.clone();
            if record.kind == mneme_core::RecordKind::Evidence {
                record.payload.insert(symbol("source"), pinned.clone());
            }
            record.to_value()
        })
        .collect();
    let source_blob = mneme_core::Value::symbol_dictionary([
        (
            symbol("bytes"),
            mneme_core::Value::bytes(mneme_core::fixtures::SOURCE_TEXT.as_bytes().to_vec()),
        ),
        (
            symbol("media-type"),
            mneme_core::Value::string("text/asciidoc"),
        ),
    ]);
    Ok(command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), target_scope.to_value()),
            (symbol("base-revision"), base.to_value()),
            (
                symbol("idempotency-key"),
                mneme_core::Value::string(format!("seed-{target_scope}")),
            ),
            (symbol("records"), mneme_core::Value::sequence(records)),
            (
                symbol("sources"),
                mneme_core::Value::sequence(vec![source_blob]),
            ),
        ]),
    ))
}

fn record_checkpoint(
    target_scope: &mneme_core::ScopeId,
    base: mneme_core::WorkspaceRevisionId,
    goal: &str,
    tag: u8,
) -> serde_json::Value {
    let envelope = mneme_memory::build_checkpoint(
        mneme_core::RecordId::from_bytes([tag; 16]),
        mneme_core::RevisionId::from_bytes([tag.wrapping_add(1); 16]),
        target_scope,
        mneme_memory::CheckpointOptions {
            goal,
            state: "active",
            episodes: &[],
            verified_outcomes: &[],
            revision: base,
            note: None,
        },
    )
    .into_envelope(mneme_core::RecordedTime::new(
        mneme_core::Timestamp::from_nanos(10_000),
        10,
    ));
    command(
        "record",
        mneme_core::Value::symbol_dictionary([
            (symbol("scope"), target_scope.to_value()),
            (symbol("base-revision"), base.to_value()),
            (
                symbol("idempotency-key"),
                mneme_core::Value::string(format!("cp-{tag}")),
            ),
            (
                symbol("records"),
                mneme_core::Value::sequence(vec![envelope.to_value()]),
            ),
            (symbol("sources"), mneme_core::Value::sequence(Vec::new())),
        ]),
    )
}

fn tool_call(id: u64, name: &str, arguments: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments },
    })
}

struct TestVault {
    _temp: tempfile::TempDir,
    root: std::path::PathBuf,
    session: std::path::PathBuf,
    socket: std::path::PathBuf,
    state_dir: std::path::PathBuf,
    vault_id: String,
    genesis: mneme_core::WorkspaceRevisionId,
}

impl TestVault {
    fn new(scopes: &[&str]) -> TestResult<Self> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("workspace");
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let workspace = mneme_store::Workspace::create(&root, config)?;
        let genesis = workspace.genesis_revision()?;
        let vault_id = genesis.to_hex();
        drop(workspace);

        let session = temp.path().join("session.json");
        let session_doc = serde_json::json!({
            "format": "mneme.local-session",
            "version": 1,
            "principal": "iroh-test-operator",
            "workspace_root": root.display().to_string(),
            "scopes": scopes,
        });
        std::fs::write(&session, session_doc.to_string())?;

        let runtime_dir = temp.path().join("run");
        std::fs::create_dir_all(&runtime_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&runtime_dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let socket = runtime_dir.join("mnemed.sock");
        let state_dir = temp.path().join("sync");
        std::fs::create_dir_all(&state_dir)?;

        Ok(Self {
            _temp: temp,
            root,
            session,
            socket,
            state_dir,
            vault_id,
            genesis,
        })
    }

    fn sync_paths(&self) -> mneme_sync::SyncPaths {
        mneme_sync::SyncPaths::new(&self.state_dir)
    }

    fn current_revision(&self) -> TestResult<mneme_core::WorkspaceRevisionId> {
        let config = mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        );
        let ws = mneme_store::Workspace::open_read_only(&self.root, config)?;
        Ok(ws.current_revision()?)
    }
}

struct RunningDaemon {
    child: std::process::Child,
    announce: serde_json::Value,
}

impl RunningDaemon {
    fn spawn(vault: &TestVault, extra_args: &[&str]) -> TestResult<Self> {
        let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_mnemed"));
        cmd.arg("serve")
            .arg("--session")
            .arg(&vault.session)
            .arg("--socket")
            .arg(&vault.socket)
            .arg("--iroh")
            .arg("--iroh-state-dir")
            .arg(&vault.state_dir)
            .arg("--iroh-bind")
            .arg("127.0.0.1:0");
        for arg in extra_args {
            cmd.arg(arg);
        }
        cmd.stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| fail("daemon stdout missing"))?;
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        let read = reader.read_line(&mut line)?;
        if read == 0 {
            let output = child.wait_with_output()?;
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(fail(format!("mnemed exited before announcing: {stderr}")));
        }
        let announce: serde_json::Value = serde_json::from_str(&line)?;
        assert_eq!(announce["ready"], true, "{announce}");
        Ok(Self { child, announce })
    }

    fn iroh_addr(&self) -> TestResult<iroh::EndpointAddr> {
        let id_text = self.announce["iroh"]["endpointId"]
            .as_str()
            .ok_or_else(|| fail(format!("missing iroh.endpointId in {}", self.announce)))?;
        let peer = mneme_sync::parse_endpoint_id(id_text)?;
        let mut addr = iroh::EndpointAddr::new(peer);
        let addrs = self.announce["iroh"]["addrs"]
            .as_array()
            .ok_or_else(|| fail("missing iroh.addrs"))?;
        for item in addrs {
            let text = item.as_str().ok_or_else(|| fail("non-string addr"))?;
            addr = addr.with_ip_addr(text.parse()?);
        }
        Ok(addr)
    }

    fn ticket(&self) -> TestResult<String> {
        self.announce["iroh"]["ticket"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| fail(format!("missing iroh.ticket in {}", self.announce)))
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn daemon_status_counters(socket: &std::path::Path) -> TestResult<(u64, u64, u64)> {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .arg("daemon")
        .arg("status")
        .arg("--socket")
        .arg(socket)
        .output()?;
    if !output.status.success() {
        return Err(fail(format!(
            "daemon status failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let json: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    Ok((
        json["warmHits"]
            .as_u64()
            .ok_or_else(|| fail("missing warmHits"))?,
        json["coldReads"]
            .as_u64()
            .ok_or_else(|| fail("missing coldReads"))?,
        json["writes"]
            .as_u64()
            .ok_or_else(|| fail("missing writes"))?,
    ))
}

async fn bind_sync_client(
    secret_key: iroh::SecretKey,
    target: &iroh::EndpointAddr,
    relay: mneme_sync::RelayPreference,
) -> TestResult<mneme_sync::SyncNode> {
    let node = mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
        secret_key,
        allowlist: mneme_sync::SharedAllowlist::default(),
        revocations: mneme_sync::SharedRevocationSet::default(),
        trusted_roots: std::collections::BTreeSet::new(),
        clock: std::sync::Arc::new(mneme_store::SystemClock),
        discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
        relay,
        bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
    })
    .await?;
    node.add_peer_addr(target.clone());
    Ok(node)
}

async fn raw_http_over_iroh(
    node: &mneme_sync::SyncNode,
    target: &iroh::EndpointAddr,
    raw_request: &[u8],
) -> TestResult<(u16, String)> {
    let conn = node.connect(target.clone(), ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(raw_request).await?;
    send.finish()?;
    let bytes = recv.read_to_end(4 * 1024 * 1024).await?;
    conn.close(0_u32.into(), b"done");
    let text = String::from_utf8(bytes)?;
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| fail(format!("malformed HTTP response: {text:?}")))?;
    let status_line = head.lines().next().unwrap_or_default();
    let status = status_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| fail(format!("missing status in {status_line:?}")))?
        .parse::<u16>()?;
    Ok((status, body.to_owned()))
}

async fn post_mcp_over_iroh(
    node: &mneme_sync::SyncNode,
    target: &iroh::EndpointAddr,
    extra_headers: &[(&str, &str)],
    payload: &serde_json::Value,
) -> TestResult<(u16, String)> {
    let body = payload.to_string();
    let mut raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: mnemed.iroh\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (name, value) in extra_headers {
        raw.push_str(name);
        raw.push_str(": ");
        raw.push_str(value);
        raw.push_str("\r\n");
    }
    raw.push_str("\r\n");
    raw.push_str(&body);
    raw_http_over_iroh(node, target, raw.as_bytes()).await
}

fn write_key_file(path: &std::path::Path, key: &iroh::SecretKey) -> TestResult<()> {
    let hex: String = key
        .to_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(path, hex)?;
    Ok(())
}

#[tokio::test]
async fn iroh_two_node_e2e_recall_compile_context_and_typed_mcp_with_scope_isolation()
-> TestResult<()> {
    let vault = TestVault::new(&[CEDAR, OAK])?;
    let cedar_scope = scope("cedar")?;
    let oak_scope = scope("oak")?;

    let peer_a_key = iroh::SecretKey::from_bytes(&[41; 32]);
    let peer_b_key = iroh::SecretKey::from_bytes(&[42; 32]);
    let mut allowlist = mneme_sync::PeerAllowlist::new();
    allowlist.allow(mneme_sync::AllowedPeer {
        node_id: peer_a_key.public(),
        label: Some("peer-a-both".to_owned()),
        allowance: mneme_sync::ScopeAllowance::from_scopes([
            cedar_scope.clone(),
            oak_scope.clone(),
        ]),
    });
    allowlist.allow(mneme_sync::AllowedPeer {
        node_id: peer_b_key.public(),
        label: Some("peer-b-cedar-only".to_owned()),
        allowance: mneme_sync::ScopeAllowance::from_scopes([cedar_scope.clone()]),
    });
    allowlist.save(&vault.sync_paths().allowlist_path())?;

    let daemon = RunningDaemon::spawn(&vault, &["--iroh-scope", CEDAR, "--iroh-scope", OAK])?;
    assert_eq!(daemon.announce["iroh"]["alpn"], "/mneme/mcp-http/1");
    let target = daemon.iroh_addr()?;
    let ticket = daemon.ticket()?;

    // 1. In-process SyncNode as Peer A connects by EndpointId+addr.
    let peer_a = bind_sync_client(
        peer_a_key.clone(),
        &target,
        mneme_sync::RelayPreference::Disabled,
    )
    .await?;

    let (status, health_body) = raw_http_over_iroh(
        &peer_a,
        &target,
        b"GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\n\r\n",
    )
    .await?;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&health_body)?["status"],
        "ok"
    );

    // tools/list advertises mneme_capabilities, mneme_command, mneme_recall, mneme_compile_context.
    let (status, list_body) = post_mcp_over_iroh(
        &peer_a,
        &target,
        &[],
        &serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }),
    )
    .await?;
    assert_eq!(status, 200);
    let list_json: serde_json::Value = serde_json::from_str(&list_body)?;
    let tools = list_json["result"]["tools"]
        .as_array()
        .ok_or_else(|| fail("missing tools array"))?;
    for expected in [
        "mneme_capabilities",
        "mneme_command",
        "mneme_recall",
        "mneme_compile_context",
    ] {
        assert!(
            tools.iter().any(|tool| tool["name"] == expected),
            "missing tool {expected} in {list_json}"
        );
    }

    // Seed cedar with the SQLite fixture and oak with a distinct secret checkpoint.
    let seed_cedar = record_fixture(&cedar_scope, vault.genesis)?;
    let (status, body) = post_mcp_over_iroh(
        &peer_a,
        &target,
        &[],
        &tool_call(
            2,
            "mneme_command",
            serde_json::json!({ "document": seed_cedar }),
        ),
    )
    .await?;
    assert_eq!(status, 200);
    let seed_json: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(seed_json["result"]["isError"], false, "{seed_json}");

    let after_cedar_rev = vault.current_revision()?;
    let seed_oak = record_checkpoint(&oak_scope, after_cedar_rev, "OAK_TOP_SECRET_MARKER", 0x91);
    let (status, body) = post_mcp_over_iroh(
        &peer_a,
        &target,
        &[],
        &tool_call(
            3,
            "mneme_command",
            serde_json::json!({ "document": seed_oak }),
        ),
    )
    .await?;
    assert_eq!(status, 200);
    let oak_seed_json: serde_json::Value = serde_json::from_str(&body)?;
    assert_eq!(oak_seed_json["result"]["isError"], false, "{oak_seed_json}");

    // Peer A runs mneme_recall + mneme_compile_context on cedar.
    let (status, recall_body) = post_mcp_over_iroh(
        &peer_a,
        &target,
        &[],
        &tool_call(
            4,
            "mneme_recall",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "iroh-recall-cedar",
                "scope": CEDAR,
                "query": "SQLite",
                "at": AT,
                "temporal": "current",
                "modes": ["lexical"],
            }),
        ),
    )
    .await?;
    assert_eq!(status, 200);
    let recall_json: serde_json::Value = serde_json::from_str(&recall_body)?;
    assert_eq!(recall_json["result"]["isError"], false, "{recall_json}");
    let recall_text = recall_json["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("missing recall text"))?;
    assert!(recall_text.contains("SQLite"));
    assert!(!recall_text.contains("OAK_TOP_SECRET_MARKER"));

    let (status, ctx_body) = post_mcp_over_iroh(
        &peer_a,
        &target,
        &[],
        &tool_call(
            5,
            "mneme_compile_context",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "iroh-ctx-cedar",
                "scope": CEDAR,
                "task": "SQLite storage",
                "as_of": AT,
                "token_budget": 2048,
            }),
        ),
    )
    .await?;
    assert_eq!(status, 200);
    let ctx_json: serde_json::Value = serde_json::from_str(&ctx_body)?;
    assert_eq!(ctx_json["result"]["isError"], false, "{ctx_json}");
    let packet_text = ctx_json["result"]["content"][0]["text"]
        .as_str()
        .ok_or_else(|| fail("missing context packet text"))?;
    let packet: serde_json::Value = serde_json::from_str(packet_text)?;
    assert_eq!(packet["format"], "mneme.context-packet");
    assert_eq!(packet["version"], 1);
    assert_eq!(packet["scope"], CEDAR);
    assert_eq!(packet["boundary"]["data_only"], true);
    assert!(
        packet_text.len() <= 2048 * 4,
        "packet exceeded budget: {}",
        packet_text.len()
    );
    assert!(!packet_text.contains("OAK_TOP_SECRET_MARKER"));

    // 2. Peer B (allowlisted for cedar ONLY) connects via CLI `mneme daemon iroh` and in-process.
    let peer_b_key_path = vault._temp.path().join("peer-b.key");
    write_key_file(&peer_b_key_path, &peer_b_key)?;

    // CLI health via --peer + --peer-addr
    let first_addr = target
        .ip_addrs()
        .next()
        .ok_or_else(|| fail("missing server ip addr"))?
        .to_string();
    let health_out = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args([
            "daemon",
            "iroh",
            "health",
            "--peer",
            &target.id.to_string(),
            "--peer-addr",
            &first_addr,
            "--identity",
        ])
        .arg(&peer_b_key_path)
        .output()?;
    assert!(
        health_out.status.success(),
        "cli health failed: {}",
        String::from_utf8_lossy(&health_out.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&health_out.stdout)?["status"],
        "ok"
    );

    // CLI call via --ticket invoking mneme_recall on cedar
    let call_out = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["daemon", "iroh", "call", "--ticket", &ticket, "--identity"])
        .arg(&peer_b_key_path)
        .args([
            "--tool",
            "mneme_recall",
            "--arguments",
            &serde_json::json!({
                "contract_version": 1,
                "request_id": "cli-cedar-recall",
                "scope": CEDAR,
                "query": "SQLite",
                "at": AT,
                "temporal": "current",
                "modes": ["lexical"],
            })
            .to_string(),
        ])
        .output()?;
    assert!(
        call_out.status.success(),
        "cli call failed: {}",
        String::from_utf8_lossy(&call_out.stderr)
    );
    let cli_recall: serde_json::Value = serde_json::from_slice(&call_out.stdout)?;
    assert_eq!(cli_recall["result"]["isError"], false, "{cli_recall}");

    // CLI stdio proxy over Iroh QUIC invoking mneme_compile_context
    let mut proxy = std::process::Command::new(env!("CARGO_BIN_EXE_mneme"))
        .args(["daemon", "iroh", "proxy", "--ticket", &ticket, "--identity"])
        .arg(&peer_b_key_path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = proxy.stdin.take() {
        let req = tool_call(
            9,
            "mneme_compile_context",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "proxy-ctx",
                "scope": CEDAR,
                "task": "SQLite",
                "as_of": AT,
            }),
        );
        writeln!(stdin, "{req}")?;
    }
    let proxy_out = proxy.wait_with_output()?;
    assert!(
        proxy_out.status.success(),
        "proxy stderr: {}",
        String::from_utf8_lossy(&proxy_out.stderr)
    );
    let proxy_json: serde_json::Value = serde_json::from_slice(&proxy_out.stdout)?;
    assert_eq!(proxy_json["result"]["isError"], false, "{proxy_json}");

    // Peer B tries to escalate into project:oak via JSON scope AND spoofed headers -> DENIED!
    let peer_b =
        bind_sync_client(peer_b_key, &target, mneme_sync::RelayPreference::Disabled).await?;
    let (status, oak_attempt) = post_mcp_over_iroh(
        &peer_b,
        &target,
        &[("X-Scope", OAK), ("X-Mneme-Scope", OAK)],
        &tool_call(
            10,
            "mneme_compile_context",
            serde_json::json!({
                "contract_version": 1,
                "request_id": "escalate-oak",
                "scope": OAK,
                "task": "OAK_TOP_SECRET_MARKER",
                "as_of": AT,
            }),
        ),
    )
    .await?;
    assert_eq!(status, 200);
    let oak_attempt_json: serde_json::Value = serde_json::from_str(&oak_attempt)?;
    assert_eq!(oak_attempt_json["result"]["isError"], true);
    assert!(!oak_attempt.contains("OAK_TOP_SECRET_MARKER"));

    peer_a.shutdown().await?;
    peer_b.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn iroh_negative_security_rejects_unauthorized_expired_revoked_and_malformed_before_workspace_touch()
-> TestResult<()> {
    let vault = TestVault::new(&[CEDAR, OAK])?;
    let cedar_scope = scope("cedar")?;
    let root_key = iroh::SecretKey::from_bytes(&[51; 32]);
    let intermediate_key = iroh::SecretKey::from_bytes(&[52; 32]);
    let leaf_key = iroh::SecretKey::from_bytes(&[53; 32]);
    let rogue_key = iroh::SecretKey::from_bytes(&[54; 32]);
    let untrusted_root_key = iroh::SecretKey::from_bytes(&[55; 32]);

    let root_id_text = root_key.public().to_string();
    let daemon = RunningDaemon::spawn(
        &vault,
        &[
            "--iroh-scope",
            CEDAR,
            "--iroh-scope",
            OAK,
            "--iroh-trusted-root",
            &root_id_text,
            "--iroh-io-timeout-ms",
            "500",
        ],
    )?;
    let target = daemon.iroh_addr()?;
    let rev_before = vault.current_revision()?;
    assert_eq!(daemon_status_counters(&vault.socket)?, (0, 0, 0));

    let rogue = bind_sync_client(
        rogue_key.clone(),
        &target,
        mneme_sync::RelayPreference::Disabled,
    )
    .await?;
    let leaf = bind_sync_client(
        leaf_key.clone(),
        &target,
        mneme_sync::RelayPreference::Disabled,
    )
    .await?;

    // 1. Non-allowlisted peer without capability is rejected on /health and /mcp (403).
    let (status, _) = raw_http_over_iroh(
        &rogue,
        &target,
        b"GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\n\r\n",
    )
    .await?;
    assert_eq!(status, 403);

    let recall_req = tool_call(
        1,
        "mneme_recall",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "unauth-recall",
            "scope": CEDAR,
            "query": "anything",
            "at": AT,
        }),
    );
    let (status, _) = post_mcp_over_iroh(&rogue, &target, &[], &recall_req).await?;
    assert_eq!(status, 403);

    // 2. Capability token bound to leaf presented by rogue (wrong presenter) -> 403.
    let now_secs =
        mneme_sync::timestamp_to_epoch_secs(mneme_store::Clock::now(&mneme_store::SystemClock))?;
    let root_cap = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: vault.vault_id.clone(),
            subject: intermediate_key.public(),
            scope: mneme_sync::CapabilityScope::Wildcard,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 2,
        },
    )?;
    let delegated_leaf_cap = root_cap.delegate(
        &intermediate_key,
        mneme_sync::DelegateRequest {
            subject: leaf_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([cedar_scope.clone()])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: now_secs.saturating_sub(30),
            expires_at_secs: now_secs.saturating_add(1800),
            remaining_depth: Some(0),
        },
    )?;
    let leaf_cap_hdr = encode_capability(&delegated_leaf_cap)?;

    let (status, _) = post_mcp_over_iroh(
        &rogue,
        &target,
        &[("X-Mneme-Capability", &leaf_cap_hdr)],
        &recall_req,
    )
    .await?;
    assert_eq!(status, 403);

    // 3. Capability signed by untrusted root -> 403.
    let untrusted_cap = mneme_sync::CapabilityToken::grant(
        &untrusted_root_key,
        mneme_sync::GrantRequest {
            vault_id: vault.vault_id.clone(),
            subject: leaf_key.public(),
            scope: mneme_sync::CapabilityScope::Wildcard,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: now_secs.saturating_sub(60),
            expires_at_secs: now_secs.saturating_add(3600),
            max_delegation_depth: 0,
        },
    )?;
    let untrusted_hdr = encode_capability(&untrusted_cap)?;
    let (status, _) = post_mcp_over_iroh(
        &leaf,
        &target,
        &[("X-Mneme-Capability", &untrusted_hdr)],
        &recall_req,
    )
    .await?;
    assert_eq!(status, 403);

    // 4. Expired capability token -> 403.
    let expired_cap = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: vault.vault_id.clone(),
            subject: leaf_key.public(),
            scope: mneme_sync::CapabilityScope::Wildcard,
            authority: mneme_sync::CapabilityAuthority::SyncPush,
            issued_at_secs: 1_000_000_000,
            expires_at_secs: 1_000_000_100,
            max_delegation_depth: 0,
        },
    )?;
    let expired_hdr = encode_capability(&expired_cap)?;
    let (status, _) = post_mcp_over_iroh(
        &leaf,
        &target,
        &[("X-Mneme-Capability", &expired_hdr)],
        &recall_req,
    )
    .await?;
    assert_eq!(status, 403);

    // 5. Oversized head (> 16 KiB) -> 431; too many headers (> 64) -> 431; duplicate cap header -> 400.
    let pad = "x".repeat(17 * 1024);
    let oversized_head = format!("GET /health HTTP/1.1\r\nX-Pad: {pad}\r\n\r\n");
    let (status, _) = raw_http_over_iroh(&rogue, &target, oversized_head.as_bytes()).await?;
    assert_eq!(status, 431);

    let mut many_headers = "GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\n".to_owned();
    for idx in 0..70 {
        many_headers.push_str(&format!("X-H-{idx}: v\r\n"));
    }
    many_headers.push_str("\r\n");
    let (status, _) = raw_http_over_iroh(&rogue, &target, many_headers.as_bytes()).await?;
    assert_eq!(status, 431);

    let dup_cap = format!(
        "GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\nX-Mneme-Capability: {leaf_cap_hdr}\r\nX-Mneme-Capability: {leaf_cap_hdr}\r\n\r\n"
    );
    let (status, _) = raw_http_over_iroh(&leaf, &target, dup_cap.as_bytes()).await?;
    assert_eq!(status, 400);

    // 6. Slowloris stalled partial request -> 408 Request Timeout.
    let slow_conn = rogue.connect(target.clone(), ALPN).await?;
    let (mut send, mut recv) = slow_conn.open_bi().await?;
    send.write_all(b"POST /mcp HTTP/1.1\r\nHost: mnemed.iroh\r\n")
        .await?;
    let slow_bytes = recv.read_to_end(64 * 1024).await?;
    let slow_text = String::from_utf8(slow_bytes)?;
    assert!(slow_text.starts_with("HTTP/1.1 408 "), "{slow_text:?}");
    slow_conn.close(0_u32.into(), b"done");

    // PROVE ZERO workspace reads or writes occurred across EVERY rejected request above!
    assert_eq!(daemon_status_counters(&vault.socket)?, (0, 0, 0));
    assert_eq!(vault.current_revision()?, rev_before);

    // 7. Delegated ReadOnly leaf capability for cedar:
    //    - Rejected on oak (cross-scope) BEFORE workspace touch!
    //    - Rejected on write (`record`) on cedar BEFORE workspace touch!
    let oak_recall = tool_call(
        2,
        "mneme_recall",
        serde_json::json!({
            "contract_version": 1,
            "request_id": "leaf-oak-denied",
            "scope": OAK,
            "query": "anything",
            "at": AT,
        }),
    );
    let (status, oak_body) = post_mcp_over_iroh(
        &leaf,
        &target,
        &[("X-Mneme-Capability", &leaf_cap_hdr)],
        &oak_recall,
    )
    .await?;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&oak_body)?["result"]["isError"],
        true
    );

    let write_attempt = record_checkpoint(&cedar_scope, rev_before, "FORBIDDEN_WRITE", 0x77);
    let (status, write_body) = post_mcp_over_iroh(
        &leaf,
        &target,
        &[("X-Mneme-Capability", &leaf_cap_hdr)],
        &tool_call(
            3,
            "mneme_command",
            serde_json::json!({ "document": write_attempt }),
        ),
    )
    .await?;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&write_body)?["result"]["isError"],
        true
    );

    // STILL ZERO workspace reads or writes!
    assert_eq!(daemon_status_counters(&vault.socket)?, (0, 0, 0));
    assert_eq!(vault.current_revision()?, rev_before);

    // Chunked Transfer-Encoding (501), missing Content-Length on POST (411), oversized body > 1 MiB (413)
    let chunked = format!(
        "POST /mcp HTTP/1.1\r\nHost: mnemed.iroh\r\nX-Mneme-Capability: {leaf_cap_hdr}\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"
    );
    let (status, _) = raw_http_over_iroh(&leaf, &target, chunked.as_bytes()).await?;
    assert_eq!(status, 501);

    let no_len = format!(
        "POST /mcp HTTP/1.1\r\nHost: mnemed.iroh\r\nX-Mneme-Capability: {leaf_cap_hdr}\r\nContent-Type: application/json\r\n\r\n"
    );
    let (status, _) = raw_http_over_iroh(&leaf, &target, no_len.as_bytes()).await?;
    assert_eq!(status, 411);

    let huge_len = format!(
        "POST /mcp HTTP/1.1\r\nHost: mnemed.iroh\r\nX-Mneme-Capability: {leaf_cap_hdr}\r\nContent-Type: application/json\r\nContent-Length: 2097152\r\n\r\n"
    );
    let (status, _) = raw_http_over_iroh(&leaf, &target, huge_len.as_bytes()).await?;
    assert_eq!(status, 413);

    assert_eq!(daemon_status_counters(&vault.socket)?, (0, 0, 0));

    // 8. Leaf capability succeeds on cedar for mneme_recall.
    let (status, ok_body) = post_mcp_over_iroh(
        &leaf,
        &target,
        &[("X-Mneme-Capability", &leaf_cap_hdr)],
        &recall_req,
    )
    .await?;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&ok_body)?["result"]["isError"],
        false
    );
    let (_, reads_after_valid, writes_after_valid) = daemon_status_counters(&vault.socket)?;
    assert_eq!(reads_after_valid, 1);
    assert_eq!(writes_after_valid, 0);

    // 9. Live revocation via revocations.json (revoking root link cascades to leaf!) without restarting mnemed.
    let root_token_id = root_cap
        .root_id()
        .ok_or_else(|| fail("missing root token_id"))?;
    let tombstone = mneme_sync::RevocationTombstone::issue(
        &root_key,
        &vault.vault_id,
        root_token_id,
        now_secs,
        Some("compromised chain"),
    )?;
    let mut rev_set = mneme_sync::RevocationSet::load(&vault.sync_paths().revocations_path())?;
    rev_set.insert(tombstone)?;
    rev_set.save(&vault.sync_paths().revocations_path())?;

    let (status, _) = post_mcp_over_iroh(
        &leaf,
        &target,
        &[("X-Mneme-Capability", &leaf_cap_hdr)],
        &recall_req,
    )
    .await?;
    assert_eq!(status, 403);
    assert_eq!(daemon_status_counters(&vault.socket)?.1, reads_after_valid);

    // 10. Live peers.json add then live revoke without restarting mnemed.
    let mut live_peers = mneme_sync::PeerAllowlist::new();
    live_peers.allow(mneme_sync::AllowedPeer {
        node_id: rogue_key.public(),
        label: Some("temporary".to_owned()),
        allowance: mneme_sync::ScopeAllowance::from_scopes([cedar_scope]),
    });
    live_peers.save(&vault.sync_paths().allowlist_path())?;
    let (status, _) = raw_http_over_iroh(
        &rogue,
        &target,
        b"GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\n\r\n",
    )
    .await?;
    assert_eq!(status, 200);

    // Even while allowlisted, presenting an expired capability token MUST fail closed (403)!
    let (status, _) = raw_http_over_iroh(
        &rogue,
        &target,
        format!(
            "GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\nX-Mneme-Capability: {expired_hdr}\r\n\r\n"
        )
        .as_bytes(),
    )
    .await?;
    assert_eq!(status, 403);

    live_peers.revoke(rogue_key.public());
    live_peers.save(&vault.sync_paths().allowlist_path())?;
    let (status, _) = raw_http_over_iroh(
        &rogue,
        &target,
        b"GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\n\r\n",
    )
    .await?;
    assert_eq!(status, 403);

    rogue.shutdown().await?;
    leaf.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn iroh_private_only_relay_confinement_and_events_stream() -> TestResult<()> {
    let vault = TestVault::new(&[CEDAR])?;
    let cedar_scope = scope("cedar")?;

    // PrivateOnly without --iroh-relay-url must fail closed at startup.
    let missing_relay = std::process::Command::new(env!("CARGO_BIN_EXE_mnemed"))
        .args([
            "serve",
            "--session",
            &vault.session.display().to_string(),
            "--socket",
            &vault.socket.display().to_string(),
            "--iroh",
            "--iroh-scope",
            CEDAR,
            "--iroh-relay-mode",
            "private-only",
        ])
        .output()?;
    assert!(!missing_relay.status.success());

    // PrivateOnly with public n0 relay URL must fail closed at startup.
    let public_relay = std::process::Command::new(env!("CARGO_BIN_EXE_mnemed"))
        .args([
            "serve",
            "--session",
            &vault.session.display().to_string(),
            "--socket",
            &vault.socket.display().to_string(),
            "--iroh",
            "--iroh-scope",
            CEDAR,
            "--iroh-relay-mode",
            "private-only",
            "--iroh-relay-url",
            "https://use1-1.relay.n0.iroh.link/",
        ])
        .output()?;
    assert!(!public_relay.status.success());

    let peer_key = iroh::SecretKey::from_bytes(&[61; 32]);
    let rogue_key = iroh::SecretKey::from_bytes(&[62; 32]);
    let mut peers = mneme_sync::PeerAllowlist::new();
    peers.allow(mneme_sync::AllowedPeer {
        node_id: peer_key.public(),
        label: Some("events-peer".to_owned()),
        allowance: mneme_sync::ScopeAllowance::from_scopes([cedar_scope.clone()]),
    });
    peers.save(&vault.sync_paths().allowlist_path())?;

    let private_relay = "http://127.0.0.1:9/private/";
    let daemon = RunningDaemon::spawn(
        &vault,
        &[
            "--iroh-scope",
            CEDAR,
            "--iroh-relay-mode",
            "private-only",
            "--iroh-relay-url",
            private_relay,
        ],
    )?;
    let target = daemon.iroh_addr()?;
    // Verify no public n0 relay is ever announced.
    if let Some(relays) = daemon.announce["iroh"]["relayUrls"].as_array() {
        for url in relays {
            let text = url.as_str().unwrap_or_default();
            assert!(
                !text.contains("n0.iroh.link"),
                "public relay leaked: {text}"
            );
        }
    }

    let allowlist =
        mneme_sync::PrivateRelayAllowlist::new([iroh::RelayUrl::from_str(private_relay)?])?;
    let client = bind_sync_client(
        peer_key,
        &target,
        mneme_sync::RelayPreference::PrivateOnly(allowlist.clone()),
    )
    .await?;
    let rogue = bind_sync_client(
        rogue_key,
        &target,
        mneme_sync::RelayPreference::PrivateOnly(allowlist),
    )
    .await?;

    // Unauthorized peer is refused on GET /events with 403.
    let (status, _) = raw_http_over_iroh(
        &rogue,
        &target,
        b"GET /events HTTP/1.1\r\nHost: mnemed.iroh\r\n\r\n",
    )
    .await?;
    assert_eq!(status, 403);

    // Authorized peer opens GET /events SSE stream, receives `event: ready`,
    // then receives `event: invalidate` when a write commits.
    let conn = client.connect(target.clone(), ALPN).await?;
    let (mut send, mut recv) = conn.open_bi().await?;
    send.write_all(b"GET /events HTTP/1.1\r\nHost: mnemed.iroh\r\n\r\n")
        .await?;
    send.finish()?;

    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 4096];
    let ready_text = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let Some(n) = recv.read(&mut chunk).await? else {
                break;
            };
            buffer.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buffer);
            if text.contains("event: ready") {
                return Ok::<String, Box<dyn std::error::Error + Send + Sync>>(text.into_owned());
            }
        }
        Err(fail("SSE stream ended before ready event"))
    })
    .await??;
    assert!(ready_text.contains("HTTP/1.1 200 OK"), "{ready_text}");
    assert!(ready_text.contains("event: ready"), "{ready_text}");

    // Commit a write over a second stream and confirm `event: invalidate` arrives!
    let cp = record_checkpoint(&cedar_scope, vault.genesis, "trigger-invalidation", 0x55);
    let (status, write_body) = post_mcp_over_iroh(
        &client,
        &target,
        &[],
        &tool_call(1, "mneme_command", serde_json::json!({ "document": cp })),
    )
    .await?;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&write_body)?["result"]["isError"],
        false
    );

    let inv_text = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let Some(n) = recv.read(&mut chunk).await? else {
                break;
            };
            buffer.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buffer);
            if text.contains("event: invalidate") {
                return Ok::<String, Box<dyn std::error::Error + Send + Sync>>(text.into_owned());
            }
        }
        Err(fail("SSE stream ended before invalidate event"))
    })
    .await??;
    assert!(inv_text.contains("event: invalidate"), "{inv_text}");

    conn.close(0_u32.into(), b"done");
    client.shutdown().await?;
    rogue.shutdown().await?;
    Ok(())
}
