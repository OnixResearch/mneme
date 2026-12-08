//! Iroh QUIC Streamable HTTP MCP transport for `mnemed` (issue #183).
//!
//! Serves `mnemed`'s Streamable HTTP MCP endpoints (`GET /health`, `POST /mcp`,
//! `GET /events`) over bidirectional QUIC streams on ALPN `/mneme/mcp-http/1`.
//!
//! Security and authority invariants:
//! - Every incoming connection carries a TLS-authenticated Ed25519
//!   [`iroh::EndpointId`] (`connection.remote_id()`).
//! - Every incoming stream is gated by [`auth::Authorizer`] (live
//!   [`mneme_sync::PeerAllowlist`] or verified [`mneme_sync::CapabilityToken`]
//!   with live [`mneme_sync::RevocationSet`]) BEFORE reading request bodies,
//!   parsing JSON-RPC, admitting a session, or touching the workspace.
//! - Caller-supplied HTTP headers or JSON `scope` fields can never widen or
//!   substitute for peer or capability authority.
//! - Endpoint binding obeys [`mneme_sync::RelayPreference::Disabled`] and
//!   [`mneme_sync::RelayPreference::PrivateOnly`] confinement with zero public
//!   relay fallbacks.

use std::io::{BufRead as _, Read as _, Write as _};
use std::str::FromStr as _;

#[path = "iroh/auth.rs"]
pub(super) mod auth;
#[path = "iroh/client.rs"]
pub(super) mod client;
#[path = "iroh/framing.rs"]
pub(super) mod framing;
#[path = "iroh/policy.rs"]
pub(super) mod policy;

/// ALPN identifier for `mnemed`'s Streamable HTTP MCP transport over Iroh QUIC.
pub(super) const ALPN: &[u8] = b"/mneme/mcp-http/1";

/// UTF-8 spelling of [`ALPN`] for readiness announcements and tickets.
pub(super) const ALPN_STR: &str = "/mneme/mcp-http/1";

/// Maximum concurrent Iroh QUIC connections accepted by one daemon.
const MAX_CONCURRENT_CONNECTIONS: usize = 64;

/// Maximum concurrent bidirectional streams served on one connection.
const MAX_CONCURRENT_STREAMS_PER_CONN: usize = 16;

/// Maximum lifetime streams accepted on one connection (matches `mneme-sync`).
const MAX_TOTAL_STREAMS_PER_CONN: u64 = 1024;

/// Idle connection timeout before closing an unused QUIC connection.
const IDLE_CONNECTION_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// Default per-stream I/O timeout (matches `mneme_sync::CONTROL_STREAM_TIMEOUT_SECS`).
const DEFAULT_IO_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(mneme_sync::CONTROL_STREAM_TIMEOUT_SECS);

/// Default work budget per MCP request (matches `daemoncmd::transport::wire`).
const DEFAULT_WORK_BUDGET: std::time::Duration = std::time::Duration::from_secs(25);

/// Largest stdin line buffered by `daemon iroh proxy`.
const MAX_PROXY_LINE_BYTES: u64 = 4 * 1024 * 1024;

/// Maximum SSE channel queue depth per stream.
const SSE_CHANNEL_CAPACITY: usize = 4;

/// QUIC application close code for rate/concurrency limits.
const RATE_LIMITED_CLOSE_CODE: u32 = 429;

/// Announced information for a running Iroh QUIC endpoint.
pub(super) struct Endpoint {
    pub(super) endpoint_id: iroh::EndpointId,
    pub(super) addrs: Vec<String>,
    pub(super) relay_urls: Vec<String>,
    pub(super) ticket: String,
    _shutdown: std::sync::mpsc::SyncSender<()>,
}

impl Endpoint {
    /// Render the readiness JSON object announced by `mnemed`.
    pub(super) fn announcement(&self) -> serde_json::Value {
        serde_json::json!({
            "endpointId": self.endpoint_id.to_string(),
            "alpn": ALPN_STR,
            "addrs": self.addrs,
            "relayUrls": self.relay_urls,
            "ticket": self.ticket,
        })
    }
}

/// Configuration for binding an in-process Iroh QUIC MCP server.
struct ServerConfig {
    secret_key: iroh::SecretKey,
    vault_id: String,
    scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
    trusted_roots: std::collections::BTreeSet<iroh::EndpointId>,
    require_capability: bool,
    policy: auth::LivePolicy,
    clock: std::sync::Arc<dyn mneme_store::Clock>,
    discovery: mneme_sync::DiscoveryMode,
    relay: mneme_sync::RelayPreference,
    bind_addrs: Vec<std::net::SocketAddr>,
    io_timeout: std::time::Duration,
    work_budget: std::time::Duration,
}

/// Live in-process Iroh QUIC MCP server handle backed by a confined [`mneme_sync::SyncNode`].
struct RunningServer {
    node: mneme_sync::SyncNode,
    ticket: String,
}

impl RunningServer {
    fn endpoint_id(&self) -> iroh::EndpointId {
        self.node.addr().id
    }

    fn addr(&self) -> iroh::EndpointAddr {
        self.node.addr()
    }

    fn ticket(&self) -> &str {
        &self.ticket
    }

    #[cfg(test)]
    fn node(&self) -> &mneme_sync::SyncNode {
        &self.node
    }

    async fn shutdown(self) -> Result<(), super::DaemonError> {
        self.node
            .shutdown()
            .await
            .map_err(|error| super::DaemonError::new(format!("shutdown Iroh sync node: {error}")))
    }
}

/// Bind and spawn an Iroh QUIC MCP server over [`ALPN`] using [`mneme_sync::SyncNode`]'s
/// encapsulated endpoint confinement.
async fn bind_server(
    coordinator: std::sync::Arc<super::coordinator::Daemon>,
    config: ServerConfig,
) -> Result<RunningServer, super::DaemonError> {
    if config.scopes.is_empty() {
        return Err(super::DaemonError::new(
            "--iroh requires at least one --iroh-scope",
        ));
    }
    let mut trusted_roots = config.trusted_roots;
    trusted_roots.insert(config.secret_key.public());
    let authorizer = auth::Authorizer::new(
        config.vault_id,
        config.scopes,
        trusted_roots,
        config.require_capability,
        config.policy,
        std::sync::Arc::clone(&config.clock),
    );
    let handler = McpHttpHandler {
        coordinator,
        authorizer,
        connection_limit: std::sync::Arc::new(tokio::sync::Semaphore::new(
            MAX_CONCURRENT_CONNECTIONS,
        )),
        io_timeout: config.io_timeout,
        work_budget: config.work_budget,
    };
    let sync_config = mneme_sync::SyncNodeConfig {
        secret_key: config.secret_key,
        allowlist: mneme_sync::SharedAllowlist::default(),
        revocations: mneme_sync::SharedRevocationSet::default(),
        trusted_roots: std::collections::BTreeSet::new(),
        clock: config.clock,
        discovery: config.discovery,
        relay: config.relay,
        bind_addrs: config.bind_addrs,
    };
    let node = mneme_sync::SyncNode::bind_with_protocols(sync_config, [(ALPN, handler)])
        .await
        .map_err(|error| {
            super::DaemonError::new(format!("bind Iroh QUIC MCP server node: {error}"))
        })?;
    let addr = node.addr();
    let ticket = policy::Ticket::from_addr(&addr, ALPN_STR).encode()?;
    Ok(RunningServer { node, ticket })
}

/// Start the Iroh QUIC endpoint when `--iroh` was passed to `daemon serve`.
pub(super) fn start(
    args: &super::ServeArgs,
    coordinator: &std::sync::Arc<super::coordinator::Daemon>,
) -> Result<Option<Endpoint>, super::DaemonError> {
    if !args.iroh {
        return Ok(None);
    }
    let scopes = iroh_scopes(&args.iroh_scopes, coordinator)?;
    let relay = policy::build_relay_preference(args.iroh_relay_mode, &args.iroh_relay_urls)?;
    let state_dir = args
        .iroh_state_dir
        .clone()
        .unwrap_or_else(|| coordinator.workspace_root().join("sync"));
    let paths = mneme_sync::SyncPaths::new(&state_dir);
    let secret_key = mneme_sync::load_or_create_secret_key(&paths.identity_path())
        .map_err(|error| super::DaemonError::new(format!("load Iroh identity: {error}")))?;
    let vault_id = match args.capability_vault.as_deref().map(str::trim) {
        Some(vault) if !vault.is_empty() => vault.to_owned(),
        Some(_) => {
            return Err(super::DaemonError::new(
                "--capability-vault must not be empty",
            ));
        }
        None => resolve_vault_id(coordinator.workspace_root(), &paths)?,
    };
    let live_policy = auth::LivePolicy::open_durable(&paths, args.revocations.as_deref())?;
    let mut trusted_roots = std::collections::BTreeSet::new();
    for raw_root in &args.iroh_trusted_roots {
        let root = mneme_sync::parse_endpoint_id(raw_root)
            .map_err(|error| super::DaemonError::new(format!("--iroh-trusted-root: {error}")))?;
        trusted_roots.insert(root);
    }
    for raw_root in &args.capability_roots {
        let root = mneme_sync::parse_endpoint_id(raw_root)
            .map_err(|error| super::DaemonError::new(format!("--capability-root: {error}")))?;
        trusted_roots.insert(root);
    }
    let io_timeout = args
        .iroh_io_timeout_ms
        .map(std::time::Duration::from_millis)
        .unwrap_or(DEFAULT_IO_TIMEOUT);
    let config = ServerConfig {
        secret_key,
        vault_id,
        scopes,
        trusted_roots,
        require_capability: args.require_capability,
        policy: live_policy,
        clock: std::sync::Arc::new(mneme_store::SystemClock),
        discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
        relay,
        bind_addrs: args.iroh_bind.clone(),
        io_timeout,
        work_budget: DEFAULT_WORK_BUDGET,
    };

    let (ready_tx, ready_rx) =
        std::sync::mpsc::sync_channel::<Result<BoundMeta, super::DaemonError>>(1);
    let (shutdown_tx, shutdown_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let coordinator = std::sync::Arc::clone(coordinator);
    std::thread::Builder::new()
        .name("mnemed-iroh".to_owned())
        .spawn(move || run_server_thread(coordinator, config, ready_tx, shutdown_rx))
        .map_err(|error| super::DaemonError::new(format!("start Iroh runtime thread: {error}")))?;

    let meta = ready_rx
        .recv()
        .map_err(|_| super::DaemonError::new("Iroh server thread exited before binding"))??;
    Ok(Some(Endpoint {
        endpoint_id: meta.endpoint_id,
        addrs: meta.addrs,
        relay_urls: meta.relay_urls,
        ticket: meta.ticket,
        _shutdown: shutdown_tx,
    }))
}

struct BoundMeta {
    endpoint_id: iroh::EndpointId,
    addrs: Vec<String>,
    relay_urls: Vec<String>,
    ticket: String,
}

fn run_server_thread(
    coordinator: std::sync::Arc<super::coordinator::Daemon>,
    config: ServerConfig,
    ready_tx: std::sync::mpsc::SyncSender<Result<BoundMeta, super::DaemonError>>,
    shutdown_rx: std::sync::mpsc::Receiver<()>,
) {
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("mnemed-iroh-worker")
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            let _ = ready_tx.send(Err(super::DaemonError::new(format!(
                "build Iroh tokio runtime: {error}"
            ))));
            return;
        }
    };
    runtime.block_on(async move {
        let server = match bind_server(coordinator, config).await {
            Ok(server) => server,
            Err(error) => {
                let _ = ready_tx.send(Err(error));
                return;
            }
        };
        let addr = server.addr();
        let meta = BoundMeta {
            endpoint_id: server.endpoint_id(),
            addrs: addr.ip_addrs().map(ToString::to_string).collect(),
            relay_urls: addr.relay_urls().map(ToString::to_string).collect(),
            ticket: server.ticket().to_owned(),
        };
        if ready_tx.send(Ok(meta)).is_err() {
            let _ = server.shutdown().await;
            return;
        }
        let _ = tokio::task::spawn_blocking(move || {
            let _ = shutdown_rx.recv();
        })
        .await;
        let _ = server.shutdown().await;
    });
}

fn iroh_scopes(
    texts: &[String],
    coordinator: &super::coordinator::Daemon,
) -> Result<std::collections::BTreeSet<mneme_core::ScopeId>, super::DaemonError> {
    if texts.is_empty() {
        return Err(super::DaemonError::new(
            "--iroh needs at least one --iroh-scope",
        ));
    }
    let mut scopes = std::collections::BTreeSet::new();
    for text in texts {
        let scope = super::parse_scope(text)?;
        coordinator.admit(&scope).map_err(|_| {
            super::DaemonError::new(format!("--iroh-scope {text} is not granted by the session"))
        })?;
        scopes.insert(scope);
    }
    Ok(scopes)
}

fn resolve_vault_id(
    workspace_root: &std::path::Path,
    paths: &mneme_sync::SyncPaths,
) -> Result<String, super::DaemonError> {
    let state = mneme_sync::SyncState::load(&paths.state_path())
        .map_err(|error| super::DaemonError::new(format!("load sync state: {error}")))?;
    let config = mneme_store::WorkspaceConfig::new(
        Box::new(mneme_store::SystemClock),
        Box::new(mneme_store::NoFaults),
    );
    let workspace =
        mneme_store::Workspace::open_read_only(workspace_root, config).map_err(|error| {
            super::DaemonError::new(format!("open workspace for vault id: {error}"))
        })?;
    mneme_sync::resolve_vault_id(&workspace, &state)
        .map_err(|error| super::DaemonError::new(format!("resolve vault id: {error}")))
}

#[derive(Clone)]
struct McpHttpHandler {
    coordinator: std::sync::Arc<super::coordinator::Daemon>,
    authorizer: auth::Authorizer,
    connection_limit: std::sync::Arc<tokio::sync::Semaphore>,
    io_timeout: std::time::Duration,
    work_budget: std::time::Duration,
}

impl std::fmt::Debug for McpHttpHandler {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("McpHttpHandler")
            .finish_non_exhaustive()
    }
}

impl iroh::protocol::ProtocolHandler for McpHttpHandler {
    async fn accept(
        &self,
        connection: iroh::endpoint::Connection,
    ) -> Result<(), iroh::protocol::AcceptError> {
        let Ok(conn_permit) = self.connection_limit.clone().try_acquire_owned() else {
            connection.close(RATE_LIMITED_CLOSE_CODE.into(), b"too many connections");
            return Ok(());
        };
        let remote = connection.remote_id();
        let stream_slots =
            std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_STREAMS_PER_CONN));
        let mut total_streams: u64 = 0;

        loop {
            let accepted =
                tokio::time::timeout(IDLE_CONNECTION_TIMEOUT, connection.accept_bi()).await;
            let (mut send, recv) = match accepted {
                Ok(Ok(pair)) => pair,
                Ok(Err(_)) | Err(_) => break,
            };
            total_streams = total_streams.saturating_add(1);
            if total_streams > MAX_TOTAL_STREAMS_PER_CONN {
                let _ = framing::write_text(
                    &mut send,
                    429,
                    "connection stream limit exceeded",
                    self.io_timeout,
                )
                .await;
                connection.close(RATE_LIMITED_CLOSE_CODE.into(), b"too many streams");
                break;
            }
            let Ok(stream_permit) = stream_slots.clone().try_acquire_owned() else {
                let _ = framing::write_text(
                    &mut send,
                    503,
                    "too many concurrent streams",
                    self.io_timeout,
                )
                .await;
                continue;
            };
            let handler = self.clone();
            tokio::spawn(async move {
                let _stream_permit = stream_permit;
                handler.handle_stream(remote, send, recv).await;
            });
        }
        drop(conn_permit);
        Ok(())
    }
}

impl McpHttpHandler {
    async fn handle_stream(
        &self,
        remote: iroh::EndpointId,
        mut send: iroh::endpoint::SendStream,
        mut recv: iroh::endpoint::RecvStream,
    ) {
        // Phase 1: read bounded request head before allocating any body or
        // invoking authorization / MCP / store code.
        let head = match framing::read_request_head(&mut recv, self.io_timeout).await {
            Ok(head) => head,
            Err(refusal) => {
                let _ =
                    framing::write_text(&mut send, refusal.status, refusal.detail, self.io_timeout)
                        .await;
                return;
            }
        };

        // Phase 2: fail-closed peer allowlist + capability gate BEFORE body
        // read, JSON parsing, session admission, or workspace access.
        let grant = match self.authorizer.authorize_request(remote, &head.headers) {
            Ok(grant) => grant,
            Err(refusal) => {
                let _ = framing::write_text(
                    &mut send,
                    refusal.status(),
                    refusal.detail(),
                    self.io_timeout,
                )
                .await;
                return;
            }
        };

        // Phase 3: read bounded request body (max 1 MiB for authorized requests).
        // Unauthenticated peers were already rejected in Phase 2 after reading
        // at most MAX_HEADER_BYTES (16 KiB <= MAX_UNAUTHENTICATED_CONTROL_BYTES).
        debug_assert!(
            u64::try_from(super::http::MAX_HEADER_BYTES)
                .is_ok_and(|bytes| bytes <= mneme_sync::MAX_UNAUTHENTICATED_CONTROL_BYTES),
            "pre-auth head cap stays within mneme-sync's unauthenticated bound"
        );
        let body = match framing::read_request_body(
            &mut recv,
            &head,
            super::http::MAX_BODY_BYTES,
            self.io_timeout,
        )
        .await
        {
            Ok(body) => body,
            Err(refusal) => {
                let _ =
                    framing::write_text(&mut send, refusal.status, refusal.detail, self.io_timeout)
                        .await;
                return;
            }
        };

        // Phase 4: route authorized request.
        match (head.method.as_str(), head.path.as_str()) {
            ("GET", "/health") => {
                let _ = framing::write_json(
                    &mut send,
                    200,
                    &serde_json::json!({ "status": "ok" }),
                    self.io_timeout,
                )
                .await;
            }
            ("POST", "/mcp") => {
                self.handle_mcp(&mut send, &head, &body, grant).await;
            }
            ("GET", "/events") => {
                self.handle_events(remote, send, grant).await;
            }
            (_, "/health" | "/mcp" | "/events") => {
                let _ = framing::write_text(&mut send, 405, "method not allowed", self.io_timeout)
                    .await;
            }
            _ => {
                let _ = framing::write_text(&mut send, 404, "not found", self.io_timeout).await;
            }
        }
    }

    async fn handle_mcp(
        &self,
        send: &mut iroh::endpoint::SendStream,
        head: &framing::ParsedHead,
        body: &[u8],
        grant: auth::PeerGrant,
    ) {
        let header_view = head.as_header_request();
        let is_json = super::http::header(&header_view, "content-type")
            .is_some_and(super::http::json_media_type);
        if !is_json {
            let _ = framing::write_text(
                send,
                415,
                "content type must be application/json",
                self.io_timeout,
            )
            .await;
            return;
        }
        let message = std::str::from_utf8(body)
            .map_err(|error| error.to_string())
            .and_then(super::protocol::parse_unique);
        let Ok(message) = message else {
            let frame = super::mcp::error_frame(
                &serde_json::Value::Null,
                super::mcp::PARSE_ERROR,
                "parse error",
            );
            let _ = framing::write_json(send, 400, &frame, self.io_timeout).await;
            return;
        };

        let deadline = super::wire::Deadline::default();
        let expiring = deadline.clone();
        let work_budget = self.work_budget;
        let expiry_task = tokio::spawn(async move {
            tokio::time::sleep(work_budget).await;
            expiring.expire();
        });

        let coordinator = std::sync::Arc::clone(&self.coordinator);
        let authorizer = self.authorizer.clone();
        let scopes = grant.scopes;
        let access = grant.access;
        let blocking_deadline = deadline.clone();
        let reply_result = tokio::task::spawn_blocking(move || {
            let binding = super::mcp::Binding {
                coordinator: &coordinator,
                scopes: &scopes,
                admitted: None,
                deadline: &blocking_deadline,
                access,
                clock: authorizer.clock(),
                policy: None,
                capability: None,
            };
            super::mcp::handle(&binding, &message)
        })
        .await;
        expiry_task.abort();

        let Ok(reply) = reply_result else {
            let _ = framing::write_text(send, 503, "daemon worker failed", self.io_timeout).await;
            return;
        };
        let sent = match &reply.frame {
            Some(frame) => framing::write_json(send, 200, frame, self.io_timeout).await,
            None => framing::write_response(send, 202, "text/plain", b"", self.io_timeout).await,
        };
        // Hold the erasure fence strictly until response bytes are written & acknowledged.
        drop(reply.fence);
        if let Err(error) = sent {
            eprintln!("mnemed: Iroh HTTP response: {error}");
        }
    }

    async fn handle_events(
        &self,
        remote: iroh::EndpointId,
        mut send: iroh::endpoint::SendStream,
        grant: auth::PeerGrant,
    ) {
        let session_grants_any = grant
            .scopes
            .iter()
            .any(|scope| self.coordinator.admit(scope).is_ok());
        if !session_grants_any || !self.authorizer.recheck_live(remote, grant.token.as_ref()) {
            let _ = framing::write_text(
                &mut send,
                403,
                "no endpoint scope is granted",
                self.io_timeout,
            )
            .await;
            return;
        }

        let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(SSE_CHANNEL_CAPACITY);
        let coordinator = std::sync::Arc::clone(&self.coordinator);
        let authorizer = self.authorizer.clone();
        let scopes = grant.scopes;
        let token = grant.token;
        let check_coordinator = std::sync::Arc::clone(&coordinator);
        let check_authorizer = authorizer.clone();
        let check_scopes = scopes.clone();
        let check_token = token.clone();
        let (sub_status_tx, sub_status_rx) =
            tokio::sync::oneshot::channel::<Result<(), &'static str>>();

        let producer = std::thread::Builder::new()
            .name("mnemed-iroh-events".to_owned())
            .spawn(move || {
                let Some((events, ready)) = coordinator.subscribe() else {
                    let _ = sub_status_tx.send(Err("too many subscribers"));
                    return;
                };
                let _ = sub_status_tx.send(Ok(()));
                let live = || {
                    let session_ok = scopes
                        .iter()
                        .any(|scope| coordinator.admit(scope).is_ok());
                    let peer_ok = authorizer.recheck_live(remote, token.as_ref());
                    if session_ok && peer_ok {
                        Ok(())
                    } else {
                        Err("authorization revoked")
                    }
                };
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
                let mut chunk = format!("{head}event: ready\ndata: {ready}\n\n");
                loop {
                    if live().is_err() || tx.blocking_send(chunk).is_err() {
                        return;
                    }
                    chunk = match events.next(live) {
                        super::events::Next::Event(event) => {
                            format!("event: invalidate\ndata: {event}\n\n")
                        }
                        super::events::Next::Keepalive => ": keepalive\n\n".to_owned(),
                        super::events::Next::End(_) => return,
                    };
                }
            });

        if producer.is_err() {
            let _ =
                framing::write_text(&mut send, 503, "event stream unavailable", self.io_timeout)
                    .await;
            return;
        }
        match sub_status_rx.await {
            Ok(Ok(())) => {}
            Ok(Err(reason)) => {
                let _ = framing::write_text(&mut send, 503, reason, self.io_timeout).await;
                return;
            }
            Err(_) => {
                let _ = framing::write_text(
                    &mut send,
                    503,
                    "event stream unavailable",
                    self.io_timeout,
                )
                .await;
                return;
            }
        }

        while let Some(chunk) = rx.recv().await {
            // Re-verify live peer capability/allowlist and session grants immediately
            // before writing every buffered SSE chunk so revocations take effect
            // without draining buffered events.
            let still_authorized = tokio::task::spawn_blocking({
                let coordinator = std::sync::Arc::clone(&check_coordinator);
                let authorizer = check_authorizer.clone();
                let scopes = check_scopes.clone();
                let token = check_token.clone();
                move || {
                    scopes.iter().any(|scope| coordinator.admit(scope).is_ok())
                        && authorizer.recheck_live(remote, token.as_ref())
                }
            })
            .await
            .unwrap_or(false);
            if !still_authorized {
                break;
            }
            let write =
                tokio::time::timeout(self.io_timeout, send.write_all(chunk.as_bytes())).await;
            match write {
                Ok(Ok(())) => {}
                Ok(Err(_)) | Err(_) => break,
            }
        }
        let _ = send.finish();
    }
}

/// Execute `mneme daemon iroh <subcommand>`.
pub(super) fn run_cli(
    command: &super::IrohCommand,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("mneme-iroh-client")
        .build()
        .map_err(|error| super::DaemonError::new(format!("build tokio runtime: {error}")))?;
    match command {
        super::IrohCommand::Health(args) => runtime.block_on(cli_health(args)),
        super::IrohCommand::Call(args) => runtime.block_on(cli_call(args)),
        super::IrohCommand::Proxy(args) => runtime.block_on(cli_proxy(args)),
    }
}

fn build_client_config(
    target_args: &super::IrohTargetArgs,
) -> Result<client::ClientConfig, super::DaemonError> {
    let target = resolve_target(target_args)?;
    let relay = policy::build_relay_preference(target_args.relay_mode, &target_args.relay_urls)?;
    let secret_key = resolve_client_key(target_args)?;
    let capability_header = match target_args.capability.as_deref() {
        Some(path) => {
            let token = mneme_sync::CapabilityToken::load(path).map_err(|error| {
                super::DaemonError::new(format!("load capability {}: {error}", path.display()))
            })?;
            Some(auth::encode_capability_header(&token)?)
        }
        None => None,
    };
    let io_timeout = target_args
        .timeout_ms
        .map(std::time::Duration::from_millis)
        .unwrap_or(DEFAULT_IO_TIMEOUT);
    Ok(client::ClientConfig {
        secret_key,
        target,
        relay,
        bind_addrs: target_args.bind.clone(),
        capability_header,
        io_timeout,
    })
}

fn resolve_target(args: &super::IrohTargetArgs) -> Result<iroh::EndpointAddr, super::DaemonError> {
    match (args.ticket.as_deref(), args.peer.as_deref()) {
        (Some(ticket), None) => {
            let mut addr = policy::Ticket::decode_addr(ticket, ALPN_STR)?;
            for raw in &args.peer_addrs {
                addr = addr.with_ip_addr(*raw);
            }
            for raw in &args.peer_relays {
                let url = iroh::RelayUrl::from_str(raw.trim())
                    .map_err(|_| super::DaemonError::new("invalid --peer-relay URL"))?;
                addr = addr.with_relay_url(url);
            }
            Ok(addr)
        }
        (None, Some(peer_text)) => {
            let peer = mneme_sync::parse_endpoint_id(peer_text)
                .map_err(|error| super::DaemonError::new(format!("--peer: {error}")))?;
            let mut addr = iroh::EndpointAddr::new(peer);
            for raw in &args.peer_addrs {
                addr = addr.with_ip_addr(*raw);
            }
            for raw in &args.peer_relays {
                let url = iroh::RelayUrl::from_str(raw.trim())
                    .map_err(|_| super::DaemonError::new("invalid --peer-relay URL"))?;
                addr = addr.with_relay_url(url);
            }
            Ok(addr)
        }
        (Some(_), Some(_)) => Err(super::DaemonError::new(
            "pass either --ticket or --peer, not both",
        )),
        (None, None) => Err(super::DaemonError::new(
            "either --ticket or --peer is required",
        )),
    }
}

fn resolve_client_key(args: &super::IrohTargetArgs) -> Result<iroh::SecretKey, super::DaemonError> {
    if let Some(identity) = args.identity.as_deref() {
        return mneme_sync::load_or_create_secret_key(identity).map_err(|error| {
            super::DaemonError::new(format!("load identity {}: {error}", identity.display()))
        });
    }
    if let Some(state_dir) = args.state_dir.as_deref() {
        let paths = mneme_sync::SyncPaths::new(state_dir);
        return mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(|error| {
            super::DaemonError::new(format!("load identity in {}: {error}", state_dir.display()))
        });
    }
    mneme_sync::generate_secret_key()
        .map_err(|error| super::DaemonError::new(format!("generate ephemeral key: {error}")))
}

async fn cli_health(
    args: &super::IrohTargetArgs,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let config = build_client_config(args)?;
    let client = client::IrohClient::new(config).await?;
    let response = client.health().await;
    let _ = client.shutdown().await;
    let response = response?;
    emit_http_response(&response)
}

async fn cli_call(
    args: &super::IrohCallArgs,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let request = build_cli_mcp_request(args)?;
    let config = build_client_config(&args.target)?;
    let client = client::IrohClient::new(config).await?;
    let response = client.mcp(&request).await;
    let _ = client.shutdown().await;
    let response = response?;
    emit_http_response(&response)
}

fn build_cli_mcp_request(
    args: &super::IrohCallArgs,
) -> Result<serde_json::Value, super::DaemonError> {
    match (args.tool.as_deref(), args.request.as_deref()) {
        (Some(tool), None) => {
            let arguments = match args.arguments.as_deref() {
                Some(raw) => super::protocol::parse_unique(raw).map_err(|error| {
                    super::DaemonError::new(format!("--arguments JSON: {error}"))
                })?,
                None => serde_json::json!({}),
            };
            Ok(serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {
                    "name": tool,
                    "arguments": arguments,
                }
            }))
        }
        (None, Some(raw)) => super::protocol::parse_unique(raw)
            .map_err(|error| super::DaemonError::new(format!("--request JSON: {error}"))),
        (Some(_), Some(_)) => Err(super::DaemonError::new(
            "pass either --tool or --request, not both",
        )),
        (None, None) => Err(super::DaemonError::new(
            "either --tool or --request is required",
        )),
    }
}

fn emit_http_response(
    response: &framing::HttpResponse,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let text = std::str::from_utf8(&response.body)
        .map_err(|_| super::DaemonError::new("remote response body is not UTF-8"))?;
    if response.status >= 400 {
        return Err(super::DaemonError::new(format!(
            "remote HTTP {}: {}",
            response.status,
            text.trim()
        )));
    }
    let mut stdout = std::io::stdout().lock();
    if !text.is_empty() {
        writeln!(stdout, "{}", text.trim_end_matches('\n'))
            .and_then(|()| stdout.flush())
            .map_err(|error| super::DaemonError::new(format!("stdout: {error}")))?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

async fn cli_proxy(
    args: &super::IrohTargetArgs,
) -> Result<std::process::ExitCode, super::DaemonError> {
    let config = build_client_config(args)?;
    let client = client::IrohClient::new(config).await?;
    let mut conn = client.open_connection().await?;
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut line = Vec::new();
    let mut outcome = Ok(std::process::ExitCode::SUCCESS);

    loop {
        line.clear();
        let read = (&mut input)
            .take(MAX_PROXY_LINE_BYTES.saturating_add(1))
            .read_until(b'\n', &mut line)
            .map_err(|error| super::DaemonError::new(format!("stdin: {error}")));
        let read = match read {
            Ok(0) => break,
            Ok(n) => n,
            Err(error) => {
                outcome = Err(error);
                break;
            }
        };
        if u64::try_from(read)
            .ok()
            .is_none_or(|len| len > MAX_PROXY_LINE_BYTES)
        {
            let err_frame = super::mcp::error_frame(
                &serde_json::Value::Null,
                super::mcp::INVALID_REQUEST,
                "request line exceeds maximum length",
            );
            let _ = write_stdout_json(&err_frame);
            break;
        }
        let Ok(text) = std::str::from_utf8(&line) else {
            let err_frame = super::mcp::error_frame(
                &serde_json::Value::Null,
                super::mcp::PARSE_ERROR,
                "parse error",
            );
            if let Err(error) = write_stdout_json(&err_frame) {
                outcome = Err(error);
                break;
            }
            continue;
        };
        let trimmed = text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message = match super::protocol::parse_unique(trimmed) {
            Ok(value) => value,
            Err(_) => {
                let err_frame = super::mcp::error_frame(
                    &serde_json::Value::Null,
                    super::mcp::PARSE_ERROR,
                    "parse error",
                );
                if let Err(error) = write_stdout_json(&err_frame) {
                    outcome = Err(error);
                    break;
                }
                continue;
            }
        };
        let response = match client.mcp_on(&conn, &message).await {
            Ok(resp) => resp,
            Err(_) => match client.open_connection().await {
                Ok(fresh) => {
                    conn = fresh;
                    match client.mcp_on(&conn, &message).await {
                        Ok(resp) => resp,
                        Err(error) => {
                            let id = message.get("id").unwrap_or(&serde_json::Value::Null);
                            let err_frame = super::mcp::error_frame(
                                id,
                                super::mcp::INTERNAL_ERROR,
                                &error.to_string(),
                            );
                            if let Err(out_err) = write_stdout_json(&err_frame) {
                                outcome = Err(out_err);
                                break;
                            }
                            continue;
                        }
                    }
                }
                Err(error) => {
                    let id = message.get("id").unwrap_or(&serde_json::Value::Null);
                    let err_frame =
                        super::mcp::error_frame(id, super::mcp::INTERNAL_ERROR, &error.to_string());
                    if let Err(out_err) = write_stdout_json(&err_frame) {
                        outcome = Err(out_err);
                        break;
                    }
                    continue;
                }
            },
        };
        if response.status == 202 || response.body.is_empty() {
            continue;
        }
        if response.status >= 400 {
            let detail = std::str::from_utf8(&response.body)
                .unwrap_or("remote error")
                .trim();
            let id = message.get("id").unwrap_or(&serde_json::Value::Null);
            let err_frame = super::mcp::error_frame(
                id,
                super::mcp::INTERNAL_ERROR,
                &format!("HTTP {}: {detail}", response.status),
            );
            if let Err(error) = write_stdout_json(&err_frame) {
                outcome = Err(error);
                break;
            }
            continue;
        }
        let body_text = std::str::from_utf8(&response.body)
            .map_err(|_| super::DaemonError::new("remote response is not UTF-8"));
        match body_text {
            Ok(text) => {
                let mut stdout = std::io::stdout().lock();
                if let Err(error) = writeln!(stdout, "{}", text.trim_end_matches('\n'))
                    .and_then(|()| stdout.flush())
                {
                    outcome = Err(super::DaemonError::new(format!("stdout: {error}")));
                    break;
                }
            }
            Err(error) => {
                outcome = Err(error);
                break;
            }
        }
    }

    conn.close(0_u32.into(), b"done");
    let _ = client.shutdown().await;
    outcome
}

fn write_stdout_json(value: &serde_json::Value) -> Result<(), super::DaemonError> {
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{value}")
        .and_then(|()| stdout.flush())
        .map_err(|error| super::DaemonError::new(format!("stdout: {error}")))
}

#[cfg(test)]
#[path = "iroh/tests.rs"]
mod tests;
