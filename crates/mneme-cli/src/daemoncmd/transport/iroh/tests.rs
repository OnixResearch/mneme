//! Unit and in-process two-node Iroh QUIC transport tests (issue #183).

use std::str::FromStr as _;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn fail(message: impl Into<String>) -> Box<dyn std::error::Error + Send + Sync> {
    message.into().into()
}

/// Controllable clock for deterministic capability expiry boundary tests.
struct AtomicClock(std::sync::atomic::AtomicI64);

impl AtomicClock {
    fn new(secs: u64) -> Self {
        let nanos = i64::try_from(secs)
            .ok()
            .and_then(|s| s.checked_mul(1_000_000_000))
            .unwrap_or(1_700_000_000_000_000_000);
        Self(std::sync::atomic::AtomicI64::new(nanos))
    }

    fn set_secs(&self, secs: u64) {
        if let Some(nanos) = i64::try_from(secs)
            .ok()
            .and_then(|s| s.checked_mul(1_000_000_000))
        {
            self.0.store(nanos, std::sync::atomic::Ordering::Release);
        }
    }
}

impl mneme_store::Clock for AtomicClock {
    fn now(&self) -> mneme_core::Timestamp {
        mneme_core::Timestamp::from_nanos(self.0.load(std::sync::atomic::Ordering::Acquire))
    }
}

fn scope(local: &str) -> TestResult<mneme_core::ScopeId> {
    Ok(mneme_core::ScopeId::new(
        mneme_core::ScopeClass::Project,
        local,
    )?)
}

fn temp_coordinator(
    scopes: &[mneme_core::ScopeId],
) -> TestResult<(
    tempfile::TempDir,
    std::sync::Arc<super::super::coordinator::Daemon>,
    String,
)> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("workspace");
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let workspace = mneme_store::Workspace::create(&root, config)?;
    let vault_id = workspace.genesis_revision()?.to_hex();
    drop(workspace);

    let session_path = dir.path().join("session.json");
    let scope_strings: Vec<String> = scopes.iter().map(ToString::to_string).collect();
    let session_doc = serde_json::json!({
        "format": "mneme.local-session",
        "version": 1,
        "principal": "test-operator",
        "workspace_root": root.display().to_string(),
        "scopes": scope_strings,
    });
    std::fs::write(&session_path, session_doc.to_string())?;

    let coordinator =
        super::super::coordinator::Daemon::start(&session_path, getrandom::fill).map_err(fail)?;
    Ok((dir, coordinator, vault_id))
}

fn status_counters(coordinator: &super::super::coordinator::Daemon) -> (u64, u64, u64) {
    let status = coordinator.status();
    let hits = status["warmHits"].as_u64().unwrap_or(u64::MAX);
    let misses = status["coldReads"].as_u64().unwrap_or(u64::MAX);
    let writes = status["writes"].as_u64().unwrap_or(u64::MAX);
    (hits, misses, writes)
}

#[test]
fn base64url_roundtrips_and_rejects_malformed_or_oversized_inputs() -> TestResult<()> {
    for sample in [
        b"".as_slice(),
        b"f",
        b"fo",
        b"foo",
        b"{\"hello\":\"world\"}",
    ] {
        let encoded = super::auth::base64url_encode(sample);
        if sample.is_empty() {
            assert!(super::auth::base64url_decode(&encoded, 64).is_err());
        } else {
            let decoded = super::auth::base64url_decode(&encoded, 64).map_err(fail)?;
            assert_eq!(decoded, sample);
        }
    }
    let padded = super::auth::base64url_decode("Zg==", 16).map_err(fail)?;
    assert_eq!(padded, b"f");
    assert!(super::auth::base64url_decode("Zh", 16).is_err());
    assert!(super::auth::base64url_decode("Zm9vYmFy", 3).is_err());
    assert!(super::auth::base64url_decode("abc+def/", 16).is_err());
    Ok(())
}

#[test]
fn ticket_roundtrips_and_refuses_alpn_mismatch() -> TestResult<()> {
    let key = iroh::SecretKey::from_bytes(&[7; 32]);
    let sock = std::net::SocketAddr::from(([127, 0, 0, 1], 4433));
    let addr = iroh::EndpointAddr::new(key.public()).with_ip_addr(sock);
    let ticket = super::policy::Ticket::from_addr(&addr, super::ALPN_STR);
    let encoded = ticket.encode().map_err(|error| fail(error.to_string()))?;
    let decoded = super::policy::Ticket::decode_addr(&encoded, super::ALPN_STR)
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(decoded.id, key.public());
    assert_eq!(decoded.ip_addrs().copied().collect::<Vec<_>>(), vec![sock]);
    assert!(super::policy::Ticket::decode_addr(&encoded, "/mneme/other/1").is_err());
    Ok(())
}

#[test]
fn private_only_policy_refuses_empty_and_public_n0_relays() {
    assert!(
        super::policy::build_relay_preference(super::policy::RelayModeArg::PrivateOnly, &[])
            .is_err()
    );
    let private_host = vec!["https://relay.example.internal/".to_owned()];
    assert!(
        super::policy::build_relay_preference(
            super::policy::RelayModeArg::PrivateOnly,
            &private_host
        )
        .is_ok()
    );
    let n0_public = vec!["https://use1-1.relay.n0.iroh.link/".to_owned()];
    assert!(
        super::policy::build_relay_preference(super::policy::RelayModeArg::PrivateOnly, &n0_public)
            .is_err()
    );
    let private = vec!["http://127.0.0.1:3340/private/".to_owned()];
    assert!(
        super::policy::build_relay_preference(super::policy::RelayModeArg::Disabled, &private)
            .is_err()
    );
}

#[tokio::test]
async fn private_only_endpoint_blocks_public_dns_and_unlisted_relays() -> TestResult<()> {
    const PUBLIC_FALLBACK_IPS: [&str; 6] = [
        "1.1.1.1",
        "1.0.0.1",
        "8.8.8.8",
        "8.8.4.4",
        "9.9.9.9",
        "149.112.112.112",
    ];
    let cedar = scope("cedar")?;
    let (_dir, coordinator, vault_id) = temp_coordinator(std::slice::from_ref(&cedar))?;

    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let unlisted_port = listener.local_addr()?.port();
    let accepted = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = std::sync::Arc::clone(&accepted);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            drop(stream);
        }
    });

    let allowed_relay = iroh::RelayUrl::from_str("http://127.0.0.1:9/private/")?;
    let unlisted_relay = iroh::RelayUrl::from_str(&format!("http://127.0.0.1:{unlisted_port}/"))?;
    let allowlist = mneme_sync::PrivateRelayAllowlist::new([allowed_relay])?;

    let bad_bind = super::bind_server(
        std::sync::Arc::clone(&coordinator),
        super::ServerConfig {
            secret_key: iroh::SecretKey::from_bytes(&[21; 32]),
            vault_id: vault_id.clone(),
            scopes: std::collections::BTreeSet::from([cedar.clone()]),
            trusted_roots: std::collections::BTreeSet::new(),
            require_capability: false,
            policy: super::auth::LivePolicy::InMemory {
                allowlist: mneme_sync::SharedAllowlist::default(),
                revocations: mneme_sync::SharedRevocationSet::default(),
            },
            clock: std::sync::Arc::new(AtomicClock::new(1_700_000_000)),
            discovery: mneme_sync::DiscoveryMode::MdnsOnly,
            relay: mneme_sync::RelayPreference::PrivateOnly(allowlist.clone()),
            bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
            io_timeout: std::time::Duration::from_secs(5),
            work_budget: std::time::Duration::from_secs(5),
        },
    )
    .await;
    assert!(bad_bind.is_err());

    let server = super::bind_server(
        coordinator,
        super::ServerConfig {
            secret_key: iroh::SecretKey::from_bytes(&[22; 32]),
            vault_id,
            scopes: std::collections::BTreeSet::from([cedar]),
            trusted_roots: std::collections::BTreeSet::new(),
            require_capability: false,
            policy: super::auth::LivePolicy::InMemory {
                allowlist: mneme_sync::SharedAllowlist::default(),
                revocations: mneme_sync::SharedRevocationSet::default(),
            },
            clock: std::sync::Arc::new(AtomicClock::new(1_700_000_000)),
            discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
            relay: mneme_sync::RelayPreference::PrivateOnly(allowlist),
            bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
            io_timeout: std::time::Duration::from_secs(5),
            work_budget: std::time::Duration::from_secs(5),
        },
    )
    .await
    .map_err(|error| fail(error.to_string()))?;

    let resolver_debug = format!("{:?}", server.endpoint().dns_resolver());
    for ip in PUBLIC_FALLBACK_IPS {
        assert!(!resolver_debug.contains(ip));
    }

    let remote_peer = iroh::SecretKey::from_bytes(&[23; 32]).public();
    let bad_target = iroh::EndpointAddr::new(remote_peer).with_relay_url(unlisted_relay);
    let dial = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        server.endpoint().connect(bad_target, super::ALPN),
    )
    .await?;
    assert!(dial.is_err());
    if let Err(error) = dial {
        assert!(error.to_string().contains("rejected locally"));
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 0);
    let _ = server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn in_process_two_node_capability_expiry_revocation_and_slow_request() -> TestResult<()> {
    let cedar = scope("cedar")?;
    let oak = scope("oak")?;
    let (_dir, coordinator, vault_id) = temp_coordinator(&[cedar.clone(), oak.clone()])?;

    let clock = std::sync::Arc::new(AtomicClock::new(1_700_000_100));
    let server_key = iroh::SecretKey::from_bytes(&[31; 32]);
    let client_key = iroh::SecretKey::from_bytes(&[32; 32]);
    let rogue_key = iroh::SecretKey::from_bytes(&[33; 32]);
    let allowlist = mneme_sync::SharedAllowlist::default();
    let revocations = mneme_sync::SharedRevocationSet::default();

    let server = super::bind_server(
        std::sync::Arc::clone(&coordinator),
        super::ServerConfig {
            secret_key: server_key.clone(),
            vault_id: vault_id.clone(),
            scopes: std::collections::BTreeSet::from([cedar.clone(), oak]),
            trusted_roots: std::collections::BTreeSet::from([server_key.public()]),
            require_capability: false,
            policy: super::auth::LivePolicy::InMemory {
                allowlist,
                revocations: revocations.clone(),
            },
            clock: std::sync::Arc::clone(&clock) as std::sync::Arc<dyn mneme_store::Clock>,
            discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
            relay: mneme_sync::RelayPreference::Disabled,
            bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
            io_timeout: std::time::Duration::from_millis(400),
            work_budget: std::time::Duration::from_secs(5),
        },
    )
    .await
    .map_err(|error| fail(error.to_string()))?;

    let target = server.addr();

    let rogue = super::client::IrohClient::new(super::client::ClientConfig {
        secret_key: rogue_key,
        target: target.clone(),
        relay: mneme_sync::RelayPreference::Disabled,
        bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
        capability_header: None,
        io_timeout: std::time::Duration::from_secs(5),
    })
    .await
    .map_err(|error| fail(error.to_string()))?;
    let rogue_resp = rogue
        .health()
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(rogue_resp.status, 403);
    assert_eq!(status_counters(&coordinator), (0, 0, 0));

    let token = mneme_sync::CapabilityToken::grant(
        &server_key,
        mneme_sync::GrantRequest {
            vault_id: vault_id.clone(),
            subject: client_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([cedar])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: 1_700_000_000,
            expires_at_secs: 1_700_000_200,
            max_delegation_depth: 1,
        },
    )?;
    let cap_header =
        super::auth::encode_capability_header(&token).map_err(|error| fail(error.to_string()))?;

    let client = super::client::IrohClient::new(super::client::ClientConfig {
        secret_key: client_key,
        target,
        relay: mneme_sync::RelayPreference::Disabled,
        bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
        capability_header: Some(cap_header.clone()),
        io_timeout: std::time::Duration::from_secs(5),
    })
    .await
    .map_err(|error| fail(error.to_string()))?;

    clock.set_secs(1_700_000_199);
    let ok_health = client
        .health()
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(ok_health.status, 200);

    let compile_oak = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "mneme_compile_context",
            "arguments": {
                "contract_version": 1,
                "request_id": "cross-scope-1",
                "scope": "project:oak",
                "task": "leak oak",
                "as_of": "2026-01-01T00:00:00Z"
            }
        }
    });
    let oak_resp = client
        .mcp(&compile_oak)
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(oak_resp.status, 200);
    let oak_json: serde_json::Value = serde_json::from_slice(&oak_resp.body)?;
    assert_eq!(oak_json["result"]["isError"], true);
    assert_eq!(status_counters(&coordinator), (0, 0, 0));

    let compile_cedar = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "mneme_compile_context",
            "arguments": {
                "contract_version": 1,
                "request_id": "cedar-ok",
                "scope": "project:cedar",
                "task": "summarize cedar",
                "as_of": "2026-01-01T00:00:00Z"
            }
        }
    });
    let cedar_resp = client
        .mcp(&compile_cedar)
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(cedar_resp.status, 200);
    let cedar_json: serde_json::Value = serde_json::from_slice(&cedar_resp.body)?;
    assert_eq!(cedar_json["result"]["isError"], false);
    let (_, misses_after_cedar, _) = status_counters(&coordinator);
    assert_eq!(misses_after_cedar, 1);

    clock.set_secs(1_700_000_200);
    let expired_resp = client
        .mcp(&compile_cedar)
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(expired_resp.status, 403);
    assert_eq!(status_counters(&coordinator).1, misses_after_cedar);

    clock.set_secs(1_700_000_150);
    let root_id = token
        .root_id()
        .ok_or_else(|| fail("token must have root_id"))?;
    let tombstone = mneme_sync::RevocationTombstone::issue(
        &server_key,
        &vault_id,
        root_id,
        1_700_000_150,
        Some("test revoke"),
    )?;
    revocations.insert(tombstone)?;
    let revoked_resp = client
        .mcp(&compile_cedar)
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(revoked_resp.status, 403);
    assert_eq!(status_counters(&coordinator).1, misses_after_cedar);

    let slow_conn = rogue
        .open_connection()
        .await
        .map_err(|error| fail(error.to_string()))?;
    let (mut send, mut recv) = slow_conn.open_bi().await?;
    send.write_all(b"POST /mcp HTTP/1.1\r\nHost: mnemed.iroh\r\n")
        .await?;
    let slow_resp =
        super::framing::read_client_response(&mut recv, std::time::Duration::from_secs(3))
            .await
            .map_err(|error| fail(error.to_string()))?;
    assert_eq!(slow_resp.status, 408);
    slow_conn.close(0_u32.into(), b"done");

    let oversized_conn = rogue
        .open_connection()
        .await
        .map_err(|error| fail(error.to_string()))?;
    let (mut send, mut recv) = oversized_conn.open_bi().await?;
    let pad = "a".repeat(super::super::http::MAX_HEADER_BYTES + 128);
    let raw = format!("GET /health HTTP/1.1\r\nX-Pad: {pad}\r\n\r\n");
    let _ = send.write_all(raw.as_bytes()).await;
    let _ = send.finish();
    let big_resp =
        super::framing::read_client_response(&mut recv, std::time::Duration::from_secs(3))
            .await
            .map_err(|error| fail(error.to_string()))?;
    assert_eq!(big_resp.status, 431);
    oversized_conn.close(0_u32.into(), b"done");

    let dup_conn = client
        .open_connection()
        .await
        .map_err(|error| fail(error.to_string()))?;
    let (mut send, mut recv) = dup_conn.open_bi().await?;
    let dup_req = format!(
        "GET /health HTTP/1.1\r\nHost: mnemed.iroh\r\nX-Mneme-Capability: {cap_header}\r\nX-Mneme-Capability: {cap_header}\r\n\r\n"
    );
    send.write_all(dup_req.as_bytes()).await?;
    send.finish()?;
    let dup_resp =
        super::framing::read_client_response(&mut recv, std::time::Duration::from_secs(3))
            .await
            .map_err(|error| fail(error.to_string()))?;
    assert_eq!(dup_resp.status, 400);
    dup_conn.close(0_u32.into(), b"done");

    assert_eq!(status_counters(&coordinator).1, misses_after_cedar);

    let _ = rogue.shutdown().await;
    let _ = client.shutdown().await;
    let _ = server.shutdown().await;
    Ok(())
}

#[tokio::test]
async fn require_capability_blocks_allowlisted_peer_without_token_and_merges_extra_revocations()
-> TestResult<()> {
    let cedar = scope("cedar")?;
    let (dir, coordinator, vault_id) = temp_coordinator(std::slice::from_ref(&cedar))?;

    let server_key = iroh::SecretKey::from_bytes(&[41; 32]);
    let root_key = iroh::SecretKey::from_bytes(&[42; 32]);
    let peer_key = iroh::SecretKey::from_bytes(&[43; 32]);

    let state_dir = dir.path().join("iroh-state");
    std::fs::create_dir_all(&state_dir)?;
    let paths = mneme_sync::SyncPaths::new(&state_dir);
    let mut allowlist = mneme_sync::PeerAllowlist::new();
    allowlist.allow(mneme_sync::AllowedPeer {
        node_id: peer_key.public(),
        label: Some("allowlisted".to_owned()),
        allowance: mneme_sync::ScopeAllowance::from_scopes([cedar.clone()]),
    });
    allowlist.save(&paths.allowlist_path())?;
    mneme_sync::RevocationSet::new().save(&paths.revocations_path())?;

    let extra_rev_path = dir.path().join("extra-revocations.json");
    mneme_sync::RevocationSet::new().save(&extra_rev_path)?;

    let live_policy = super::auth::LivePolicy::open_durable(&paths, Some(&extra_rev_path))
        .map_err(|error| fail(error.to_string()))?;
    let clock = std::sync::Arc::new(AtomicClock::new(1_700_000_100));

    let server = super::bind_server(
        std::sync::Arc::clone(&coordinator),
        super::ServerConfig {
            secret_key: server_key,
            vault_id: vault_id.clone(),
            scopes: std::collections::BTreeSet::from([cedar.clone()]),
            trusted_roots: std::collections::BTreeSet::from([root_key.public()]),
            require_capability: true,
            policy: live_policy,
            clock: std::sync::Arc::clone(&clock) as std::sync::Arc<dyn mneme_store::Clock>,
            discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
            relay: mneme_sync::RelayPreference::Disabled,
            bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
            io_timeout: std::time::Duration::from_secs(5),
            work_budget: std::time::Duration::from_secs(5),
        },
    )
    .await
    .map_err(|error| fail(error.to_string()))?;
    let target = server.addr();

    // 1. Even though peer_key is on peers.json, require_capability blocks tokenless requests with 403.
    let no_cap_client = super::client::IrohClient::new(super::client::ClientConfig {
        secret_key: peer_key.clone(),
        target: target.clone(),
        relay: mneme_sync::RelayPreference::Disabled,
        bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
        capability_header: None,
        io_timeout: std::time::Duration::from_secs(5),
    })
    .await
    .map_err(|error| fail(error.to_string()))?;
    let blocked = no_cap_client
        .health()
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(blocked.status, 403);
    assert_eq!(status_counters(&coordinator), (0, 0, 0));

    // 2. Valid token issued by --capability-root succeeds.
    let token = mneme_sync::CapabilityToken::grant(
        &root_key,
        mneme_sync::GrantRequest {
            vault_id: vault_id.clone(),
            subject: peer_key.public(),
            scope: mneme_sync::CapabilityScope::from_scopes([cedar])?,
            authority: mneme_sync::CapabilityAuthority::ReadOnly,
            issued_at_secs: 1_700_000_000,
            expires_at_secs: 1_700_001_000,
            max_delegation_depth: 1,
        },
    )?;
    let cap_header =
        super::auth::encode_capability_header(&token).map_err(|error| fail(error.to_string()))?;
    let cap_client = super::client::IrohClient::new(super::client::ClientConfig {
        secret_key: peer_key,
        target,
        relay: mneme_sync::RelayPreference::Disabled,
        bind_addrs: vec![std::net::SocketAddr::from(([127, 0, 0, 1], 0))],
        capability_header: Some(cap_header),
        io_timeout: std::time::Duration::from_secs(5),
    })
    .await
    .map_err(|error| fail(error.to_string()))?;
    let ok_resp = cap_client
        .health()
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(ok_resp.status, 200);

    // 3. Revoking in the extra --revocations file immediately blocks subsequent Iroh requests with 403.
    let mut rev_set = mneme_sync::RevocationSet::new();
    let tombstone = mneme_sync::RevocationTombstone::issue(
        &root_key,
        &vault_id,
        token.root_id().ok_or_else(|| fail("missing root id"))?,
        1_700_000_120,
        Some("revoked via --revocations"),
    )?;
    let _ = rev_set.insert(tombstone)?;
    rev_set.save(&extra_rev_path)?;

    let revoked_resp = cap_client
        .health()
        .await
        .map_err(|error| fail(error.to_string()))?;
    assert_eq!(revoked_resp.status, 403);

    let _ = no_cap_client.shutdown().await;
    let _ = cap_client.shutdown().await;
    let _ = server.shutdown().await;
    Ok(())
}
