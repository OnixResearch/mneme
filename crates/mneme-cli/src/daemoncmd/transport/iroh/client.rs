//! Remote Iroh QUIC Streamable HTTP MCP client backed by [`mneme_sync::SyncNode`].
//!
//! Reuses `SyncNode::bind`, `SyncNode::add_peer_addr`, and `SyncNode::connect`
//! so every outbound dial obeys `mneme-sync`'s `RelayPreference::PrivateOnly`
//! and `Disabled` confinement policies.

/// Configuration for connecting one remote client to a `mnemed` Iroh endpoint.
pub(super) struct ClientConfig {
    pub(super) secret_key: iroh::SecretKey,
    pub(super) target: iroh::EndpointAddr,
    pub(super) relay: mneme_sync::RelayPreference,
    pub(super) bind_addrs: Vec<std::net::SocketAddr>,
    pub(super) capability_header: Option<String>,
    pub(super) io_timeout: std::time::Duration,
}

/// Live Iroh QUIC client bound to one remote `mnemed` endpoint.
pub(super) struct IrohClient {
    node: mneme_sync::SyncNode,
    target: iroh::EndpointAddr,
    capability_header: Option<String>,
    io_timeout: std::time::Duration,
}

impl IrohClient {
    /// Bind a confined [`mneme_sync::SyncNode`] and register the remote target.
    pub(super) async fn new(config: ClientConfig) -> Result<Self, super::super::DaemonError> {
        let sync_config = mneme_sync::SyncNodeConfig {
            secret_key: config.secret_key,
            allowlist: mneme_sync::SharedAllowlist::new(mneme_sync::PeerAllowlist::new()),
            revocations: mneme_sync::SharedRevocationSet::new(mneme_sync::RevocationSet::new()),
            trusted_roots: std::collections::BTreeSet::new(),
            clock: std::sync::Arc::new(mneme_store::SystemClock),
            discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
            relay: config.relay,
            bind_addrs: config.bind_addrs,
        };
        let node = mneme_sync::SyncNode::bind(sync_config)
            .await
            .map_err(|error| {
                super::super::DaemonError::new(format!("bind Iroh client node: {error}"))
            })?;
        node.add_peer_addr(config.target.clone());
        Ok(Self {
            node,
            target: config.target,
            capability_header: config.capability_header,
            io_timeout: config.io_timeout,
        })
    }

    /// Open a QUIC connection on `ALPN` to the configured target.
    pub(super) async fn open_connection(
        &self,
    ) -> Result<iroh::endpoint::Connection, super::super::DaemonError> {
        tokio::time::timeout(
            self.io_timeout,
            self.node.connect(self.target.clone(), super::ALPN),
        )
        .await
        .map_err(|_| super::super::DaemonError::new("connect to Iroh daemon timed out"))?
        .map_err(|error| super::super::DaemonError::new(format!("connect to Iroh daemon: {error}")))
    }

    /// Invoke `GET /health` over Iroh QUIC.
    pub(super) async fn health(
        &self,
    ) -> Result<super::framing::HttpResponse, super::super::DaemonError> {
        let conn = self.open_connection().await?;
        let response = self.exchange_on(&conn, "GET", "/health", None).await;
        conn.close(0_u32.into(), b"done");
        response
    }

    /// Invoke `POST /mcp` with one JSON-RPC 2.0 request over Iroh QUIC.
    pub(super) async fn mcp(
        &self,
        message: &serde_json::Value,
    ) -> Result<super::framing::HttpResponse, super::super::DaemonError> {
        let conn = self.open_connection().await?;
        let response = self.mcp_on(&conn, message).await;
        conn.close(0_u32.into(), b"done");
        response
    }

    /// Invoke `POST /mcp` on an existing QUIC connection (multiplexed stream).
    pub(super) async fn mcp_on(
        &self,
        conn: &iroh::endpoint::Connection,
        message: &serde_json::Value,
    ) -> Result<super::framing::HttpResponse, super::super::DaemonError> {
        let body = serde_json::to_vec(message).map_err(|error| {
            super::super::DaemonError::new(format!("encode JSON-RPC request: {error}"))
        })?;
        self.exchange_on(conn, "POST", "/mcp", Some(&body)).await
    }

    async fn exchange_on(
        &self,
        conn: &iroh::endpoint::Connection,
        method: &str,
        path: &str,
        body: Option<&[u8]>,
    ) -> Result<super::framing::HttpResponse, super::super::DaemonError> {
        let (mut send, mut recv) = conn.open_bi().await.map_err(|error| {
            super::super::DaemonError::new(format!("open Iroh QUIC stream: {error}"))
        })?;
        super::framing::write_client_request(
            &mut send,
            method,
            path,
            self.capability_header.as_deref(),
            body,
            self.io_timeout,
        )
        .await?;
        super::framing::read_client_response(&mut recv, self.io_timeout).await
    }

    /// Gracefully shut down the underlying `SyncNode`.
    pub(super) async fn shutdown(self) -> Result<(), super::super::DaemonError> {
        self.node.shutdown().await.map_err(|error| {
            super::super::DaemonError::new(format!("shutdown Iroh client: {error}"))
        })
    }
}
