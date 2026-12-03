//! Read-only `iroh://<node-id>[@<rev>]` remote federation attach and serve commands.

use std::str::FromStr;

/// Optional transport settings for `iroh://` `--attach` targets.
#[derive(Clone, Debug, Default, clap::Args)]
pub(crate) struct RemoteAttachOptions {
    /// Direct peer socket hint as `<NODE_ID>=<IP:PORT>`. Repeat as needed.
    #[arg(long = "peer-addr", value_name = "NODE_ID=ADDR")]
    pub(crate) peer_addr: Vec<String>,
    /// Path to a 64-hex Ed25519 secret key file identifying this client peer.
    #[arg(
        long = "identity",
        visible_alias = "iroh-identity",
        value_name = "KEY_PATH"
    )]
    pub(crate) iroh_identity: Option<std::path::PathBuf>,
    /// Disable Iroh relays and external address lookup (for LAN/loopback).
    #[arg(long = "no-relay", visible_alias = "iroh-no-relay")]
    pub(crate) iroh_no_relay: bool,
}

/// Arguments for `mneme memory serve`.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct ServeArgs {
    /// Path to the vault workspace to serve strictly read-only.
    pub(crate) root: std::path::PathBuf,
    /// Authorized remote Ed25519 NodeId (hex or z-base-32). Repeat as needed;
    /// empty allowlist denies all remote peers.
    #[arg(long = "allow-peer", value_name = "NODE_ID")]
    pub(crate) allow_peer: Vec<String>,
    /// Optional 64-hex Ed25519 secret key file for deterministic node identity.
    #[arg(long = "identity", value_name = "KEY_PATH")]
    pub(crate) identity: Option<std::path::PathBuf>,
    /// Disable Iroh relays and external address lookup (for LAN/loopback).
    #[arg(long = "no-relay")]
    pub(crate) no_relay: bool,
    /// Optional direct Quinn (`noq`) listen socket address (for example `127.0.0.1:0`).
    #[arg(long = "quinn-listen", value_name = "ADDR")]
    pub(crate) quinn_listen: Option<std::net::SocketAddr>,
    #[arg(long)]
    pub(crate) max_work: Option<u64>,
    #[arg(long)]
    pub(crate) max_rows: Option<u64>,
    #[arg(long)]
    pub(crate) max_time_ms: Option<u64>,
    #[arg(long)]
    pub(crate) max_bytes: Option<u64>,
}

/// Parse repeatable `--attach <ALIAS>=<TARGET>[@<REVISION>]` specifications.
pub(crate) fn parse_attachments(
    specs: &[String],
) -> Result<Vec<mneme_api::federation::ParsedAttachment>, crate::CliError> {
    let mut parsed = Vec::with_capacity(specs.len());
    let mut seen_aliases = std::collections::BTreeSet::new();
    for spec in specs {
        parsed.push(parse_unique_attachment(spec, &mut seen_aliases)?);
    }
    Ok(parsed)
}

fn parse_unique_attachment(
    spec: &str,
    seen_aliases: &mut std::collections::BTreeSet<String>,
) -> Result<mneme_api::federation::ParsedAttachment, crate::CliError> {
    let attachment = mneme_api::federation::parse_attachment_spec(spec)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if !seen_aliases.insert(attachment.alias.clone()) {
        return Err(crate::CliError::Message(format!(
            "duplicate --attach alias {:?}",
            attachment.alias
        )));
    }
    Ok(attachment)
}

fn resolve_local_attachment_revision(
    root: &std::path::Path,
    explicit: Option<mneme_core::WorkspaceRevisionId>,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
) -> Result<Option<mneme_core::WorkspaceRevisionId>, crate::CliError> {
    if let Some(revision) = explicit {
        return Ok(Some(revision));
    }
    let Some(hlc_cut) = read_hlc else {
        return Ok(None);
    };
    let workspace = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    workspace
        .resolve_revision_at_hlc(hlc_cut)
        .map(Some)
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

/// Resolve local and remote `iroh://` attachments for `mneme memory query`.
pub(crate) fn resolve_datalog_sources(
    attachments: Vec<mneme_api::federation::ParsedAttachment>,
    remote: &RemoteAttachOptions,
    scope: &mneme_core::ScopeId,
    limits: &mneme_datalog::Limits,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
) -> Result<Vec<mneme_datalog::FederatedVaultSource>, crate::CliError> {
    let has_remote = attachments.iter().any(|item| {
        matches!(
            item.target,
            mneme_api::federation::AttachmentTarget::Iroh { .. }
        )
    });
    if !has_remote {
        return resolve_local_sources(attachments, read_hlc);
    }
    resolve_remote_sources(attachments, remote, scope, limits, read_hlc)
}

fn resolve_local_sources(
    attachments: Vec<mneme_api::federation::ParsedAttachment>,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
) -> Result<Vec<mneme_datalog::FederatedVaultSource>, crate::CliError> {
    let mut sources = Vec::with_capacity(attachments.len());
    for item in attachments {
        let mneme_api::federation::AttachmentTarget::Local(root) = item.target else {
            return Err(crate::CliError::Message(
                "remote attachment requires the federation resolver".to_owned(),
            ));
        };
        sources.push(local_source(item.alias, root, item.revision, read_hlc)?);
    }
    Ok(sources)
}

fn resolve_remote_sources(
    attachments: Vec<mneme_api::federation::ParsedAttachment>,
    remote: &RemoteAttachOptions,
    scope: &mneme_core::ScopeId,
    limits: &mneme_datalog::Limits,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
) -> Result<Vec<mneme_datalog::FederatedVaultSource>, crate::CliError> {
    let peer_addrs = parse_peer_addrs(&remote.peer_addr)?;
    let secret_key = load_optional_secret_key(remote.iroh_identity.as_deref())?;
    let fed_limits = datalog_to_federation_limits(limits)?;
    attachment_runtime()?.block_on(async move {
        let endpoint = bind_iroh_endpoint(secret_key, remote.iroh_no_relay).await?;
        let resolver = RemoteResolver {
            endpoint,
            peer_addrs,
            scope,
            limits: fed_limits,
            read_hlc,
        };
        let sources = resolver.resolve(attachments).await;
        resolver.endpoint.close().await;
        sources
    })
}

fn attachment_runtime() -> Result<tokio::runtime::Runtime, crate::CliError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| crate::CliError::Message(format!("cannot start async runtime: {error}")))
}

fn local_source(
    alias: String,
    root: std::path::PathBuf,
    explicit: Option<mneme_core::WorkspaceRevisionId>,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
) -> Result<mneme_datalog::FederatedVaultSource, crate::CliError> {
    let revision = resolve_local_attachment_revision(&root, explicit, read_hlc)?;
    Ok(mneme_datalog::FederatedVaultSource::Local(
        mneme_datalog::VaultAttachment {
            alias,
            root,
            revision,
        },
    ))
}

struct RemoteResolver<'a> {
    endpoint: iroh::Endpoint,
    peer_addrs: std::collections::BTreeMap<iroh::EndpointId, std::net::SocketAddr>,
    scope: &'a mneme_core::ScopeId,
    limits: mneme_api::federation::FederationLimits,
    read_hlc: Option<mneme_kernel::hlc::HybridTimestamp>,
}

impl RemoteResolver<'_> {
    async fn resolve(
        &self,
        attachments: Vec<mneme_api::federation::ParsedAttachment>,
    ) -> Result<Vec<mneme_datalog::FederatedVaultSource>, crate::CliError> {
        let mut sources = Vec::with_capacity(attachments.len());
        for item in attachments {
            sources.push(self.resolve_one(item).await?);
        }
        Ok(sources)
    }

    async fn resolve_one(
        &self,
        item: mneme_api::federation::ParsedAttachment,
    ) -> Result<mneme_datalog::FederatedVaultSource, crate::CliError> {
        match item.target {
            mneme_api::federation::AttachmentTarget::Local(root) => {
                local_source(item.alias, root, item.revision, self.read_hlc)
            }
            mneme_api::federation::AttachmentTarget::Iroh {
                node_id,
                canonical_uri,
            } => {
                self.fetch(
                    node_id,
                    RemoteBinding {
                        alias: &item.alias,
                        locator: &canonical_uri,
                        revision: item.revision,
                    },
                )
                .await
            }
        }
    }

    async fn fetch(
        &self,
        node_id: iroh::EndpointId,
        binding: RemoteBinding<'_>,
    ) -> Result<mneme_datalog::FederatedVaultSource, crate::CliError> {
        let addr = build_endpoint_addr(node_id, self.peer_addrs.get(&node_id).copied());
        let client =
            mneme_api::federation::VaultFederationClient::connect_iroh(self.endpoint.clone(), addr);
        let external = client
            .fetch_external_vault_view(self.view_options(binding))
            .await
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        Ok(mneme_datalog::FederatedVaultSource::External(Box::new(
            external,
        )))
    }

    fn view_options<'a>(
        &'a self,
        binding: RemoteBinding<'a>,
    ) -> mneme_api::federation::RemoteViewFetchOptions<'a> {
        mneme_api::federation::RemoteViewFetchOptions {
            alias: binding.alias,
            locator: binding.locator,
            scope: self.scope,
            revision: binding.revision,
            read_hlc: if binding.revision.is_some() {
                None
            } else {
                self.read_hlc
            },
            limits: self.limits,
            access: &mneme_memory::Access::Operator,
        }
    }
}

struct RemoteBinding<'a> {
    alias: &'a str,
    locator: &'a str,
    revision: Option<mneme_core::WorkspaceRevisionId>,
}

/// Resolve local and remote `iroh://` attachments for `mneme memory prove`.
pub(crate) fn resolve_reason_sources(
    attachments: Vec<mneme_api::federation::ParsedAttachment>,
    remote: &RemoteAttachOptions,
    scope: &mneme_core::ScopeId,
    limits: &mneme_prolog::RequestLimits,
) -> Result<Vec<mneme_api::FederatedReasonSource>, crate::CliError> {
    let datalog_limits = mneme_datalog::Limits {
        max_work: 100_000,
        max_time_ms: u128::from(limits.max_time_ms),
        max_result_rows: 10_000,
        max_supports_per_fact: 8,
        max_recursion_depth: 32,
    };
    let read_hlc = reason_read_hlc(&attachments)?;
    let resolved = resolve_datalog_sources(attachments, remote, scope, &datalog_limits, read_hlc)?;
    Ok(resolved.into_iter().map(into_reason_source).collect())
}

fn into_reason_source(
    source: mneme_datalog::FederatedVaultSource,
) -> mneme_api::FederatedReasonSource {
    match source {
        mneme_datalog::FederatedVaultSource::Local(local) => {
            mneme_api::FederatedReasonSource::Local(local)
        }
        mneme_datalog::FederatedVaultSource::External(external) => {
            mneme_api::FederatedReasonSource::External(external)
        }
    }
}

fn reason_read_hlc(
    attachments: &[mneme_api::federation::ParsedAttachment],
) -> Result<Option<mneme_kernel::hlc::HybridTimestamp>, crate::CliError> {
    if attachments.iter().all(|item| item.revision.is_some()) {
        return Ok(None);
    }
    Ok(Some(mneme_kernel::hlc::HybridTimestamp {
        physical_ns: crate::now_timestamp()?.nanos(),
        logical: 0,
    }))
}

/// Run `mneme memory serve`: serve one vault strictly read-only over `irpc`.
pub(crate) fn run_serve(args: ServeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    // Fail closed immediately if the vault cannot be opened read-only.
    let _check = mneme_store::Workspace::open_read_only(
        &args.root,
        mneme_store::WorkspaceConfig::new(
            Box::new(mneme_store::SystemClock),
            Box::new(mneme_store::NoFaults),
        ),
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let config = server_config(&args)?;
    let secret_key = load_optional_secret_key(args.identity.as_deref())?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| {
            crate::CliError::Message(format!("cannot start async runtime: {error}"))
        })?;
    runtime.block_on(serve(config, secret_key, &args))
}

fn server_config(args: &ServeArgs) -> Result<mneme_api::federation::ServerConfig, crate::CliError> {
    let mut allowlist = mneme_api::federation::PeerAllowlist::empty();
    for peer_text in &args.allow_peer {
        let peer = iroh::EndpointId::from_str(peer_text).map_err(|error| {
            crate::CliError::Message(format!("invalid --allow-peer {peer_text:?}: {error}"))
        })?;
        allowlist.allow(peer);
    }
    let max_limits = server_limits(args);
    max_limits
        .validate()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let mut config = mneme_api::federation::ServerConfig::new(&args.root, allowlist);
    config.max_limits = max_limits;
    Ok(config)
}

fn server_limits(args: &ServeArgs) -> mneme_api::federation::FederationLimits {
    let defaults = mneme_api::federation::FederationLimits::standard();
    mneme_api::federation::FederationLimits {
        max_work: args.max_work.unwrap_or(defaults.max_work),
        max_rows: args.max_rows.unwrap_or(defaults.max_rows),
        max_time_ms: args.max_time_ms.unwrap_or(defaults.max_time_ms),
        max_bytes: args.max_bytes.unwrap_or(defaults.max_bytes),
        max_supports_per_fact: defaults.max_supports_per_fact,
        max_recursion_depth: defaults.max_recursion_depth,
    }
}

async fn serve(
    config: mneme_api::federation::ServerConfig,
    secret_key: Option<iroh::SecretKey>,
    args: &ServeArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let (router, quinn) = start_server(config, secret_key, args).await?;
    stop_server(router, quinn).await?;
    Ok(std::process::ExitCode::SUCCESS)
}

async fn start_server(
    config: mneme_api::federation::ServerConfig,
    secret_key: Option<iroh::SecretKey>,
    args: &ServeArgs,
) -> Result<(iroh::protocol::Router, Option<QuinnListener>), crate::CliError> {
    let server = mneme_api::federation::VaultFederationServer::spawn(config)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let identity = server_identity(secret_key)?;
    let endpoint = bind_iroh_endpoint(Some(identity.clone()), args.no_relay).await?;
    let router = server.serve_iroh(endpoint.clone());
    let quinn = args
        .quinn_listen
        .map(|addr| serve_quinn(&server, addr, &identity))
        .transpose()?;
    announce(
        &endpoint,
        quinn.as_ref().map(|listener| listener.address),
        server.allowlist().len(),
    )?;
    Ok((router, quinn))
}

fn server_identity(
    secret_key: Option<iroh::SecretKey>,
) -> Result<iroh::SecretKey, crate::CliError> {
    if let Some(key) = secret_key {
        return Ok(key);
    }
    Ok(iroh::SecretKey::from_bytes(&random_seed_bytes()?))
}

async fn stop_server(
    router: iroh::protocol::Router,
    quinn: Option<QuinnListener>,
) -> Result<(), crate::CliError> {
    let signal = wait_for_shutdown_signal().await;
    if let Some(listener) = quinn {
        listener.task.abort();
    }
    router.shutdown().await.map_err(|error| {
        crate::CliError::Message(format!("iroh router shutdown failed: {error}"))
    })?;
    signal.map_err(|error| {
        crate::CliError::Message(format!("federation shutdown signal failed: {error}"))
    })
}

struct QuinnListener {
    address: std::net::SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

fn serve_quinn(
    server: &mneme_api::federation::VaultFederationServer,
    address: std::net::SocketAddr,
    identity: &iroh::SecretKey,
) -> Result<QuinnListener, crate::CliError> {
    let endpoint = mneme_api::federation::make_authenticated_server_endpoint(
        address,
        identity,
        server.allowlist().clone(),
    )
    .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let address = endpoint
        .local_addr()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(QuinnListener {
        address,
        task: server.serve_noq(endpoint),
    })
}

fn announce(
    endpoint: &iroh::Endpoint,
    quinn_address: Option<std::net::SocketAddr>,
    allowed_peers: usize,
) -> Result<(), crate::CliError> {
    let address = endpoint.addr();
    let announcement = serde_json::json!({
        "nodeId": endpoint.id().to_string(),
        "addrs": address.ip_addrs().map(std::net::SocketAddr::to_string).collect::<Vec<_>>(),
        "quinnAddr": quinn_address.map(|addr| addr.to_string()),
        "allowlistedPeers": allowed_peers,
    });
    crate::write_stdout(&format!("{announcement}\n"))
}

async fn wait_for_shutdown_signal() -> std::io::Result<()> {
    #[cfg(unix)]
    if let Ok(mut sigterm) =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
    {
        return tokio::select! {
            result = tokio::signal::ctrl_c() => result,
            signal = sigterm.recv() => signal.ok_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::BrokenPipe, "SIGTERM listener closed")
            }),
        };
    }
    tokio::signal::ctrl_c().await
}

async fn bind_iroh_endpoint(
    secret_key: Option<iroh::SecretKey>,
    no_relay: bool,
) -> Result<iroh::Endpoint, crate::CliError> {
    let mut builder = if no_relay {
        iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
    } else {
        iroh::Endpoint::builder(iroh::endpoint::presets::N0)
    };
    if let Some(key) = secret_key {
        builder = builder.secret_key(key);
    }
    builder
        .bind()
        .await
        .map_err(|error| crate::CliError::Message(format!("cannot bind iroh endpoint: {error}")))
}

fn build_endpoint_addr(
    node_id: iroh::EndpointId,
    direct: Option<std::net::SocketAddr>,
) -> iroh::EndpointAddr {
    let addr = iroh::EndpointAddr::new(node_id);
    match direct {
        Some(socket) => addr.with_ip_addr(socket),
        None => addr,
    }
}

fn parse_peer_addrs(
    specs: &[String],
) -> Result<std::collections::BTreeMap<iroh::EndpointId, std::net::SocketAddr>, crate::CliError> {
    specs
        .iter()
        .try_fold(std::collections::BTreeMap::new(), |mut peers, spec| {
            let (node_id, socket) = parse_peer_addr(spec)?;
            peers.insert(node_id, socket);
            Ok(peers)
        })
}

fn parse_peer_addr(
    spec: &str,
) -> Result<(iroh::EndpointId, std::net::SocketAddr), crate::CliError> {
    let (node_text, addr_text) = spec.split_once('=').ok_or_else(|| {
        crate::CliError::Message(format!(
            "invalid --peer-addr {spec:?}: expected <NODE_ID>=<IP:PORT>"
        ))
    })?;
    let node_id = iroh::EndpointId::from_str(node_text).map_err(|error| {
        crate::CliError::Message(format!(
            "invalid --peer-addr node id {node_text:?}: {error}"
        ))
    })?;
    let socket = addr_text.parse().map_err(|error| {
        crate::CliError::Message(format!("invalid --peer-addr socket {addr_text:?}: {error}"))
    })?;
    Ok((node_id, socket))
}

fn load_optional_secret_key(
    path: Option<&std::path::Path>,
) -> Result<Option<iroh::SecretKey>, crate::CliError> {
    let Some(path) = path else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(path).map_err(|error| {
        crate::CliError::Message(format!("cannot read key file {}: {error}", path.display()))
    })?;
    let hex_text = text.trim();
    let bytes = parse_hex_32(hex_text).ok_or_else(|| {
        crate::CliError::Message(format!(
            "key file {} must contain exactly 64 hex digits",
            path.display()
        ))
    })?;
    Ok(Some(iroh::SecretKey::from_bytes(&bytes)))
}

fn parse_hex_32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (index, pair) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out[index] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn random_seed_bytes() -> Result<[u8; 32], crate::CliError> {
    let mut seed = [0_u8; 32];
    getrandom::fill(&mut seed).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot generate ephemeral federation identity: {error}"
        ))
    })?;
    Ok(seed)
}

fn datalog_to_federation_limits(
    limits: &mneme_datalog::Limits,
) -> Result<mneme_api::federation::FederationLimits, crate::CliError> {
    let max_time_ms = u64::try_from(limits.max_time_ms)
        .map_err(|_| crate::CliError::Message("max_time_ms exceeds u64".to_owned()))?;
    let max_rows = u64::try_from(limits.max_result_rows.max(10_000))
        .map_err(|_| crate::CliError::Message("max_result_rows exceeds u64".to_owned()))?;
    let max_supports_per_fact = u64::try_from(limits.max_supports_per_fact)
        .map_err(|_| crate::CliError::Message("max_supports_per_fact exceeds u64".to_owned()))?;
    let max_recursion_depth = u64::try_from(limits.max_recursion_depth)
        .map_err(|_| crate::CliError::Message("max_recursion_depth exceeds u64".to_owned()))?;
    let defaults = mneme_api::federation::FederationLimits::standard();
    Ok(mneme_api::federation::FederationLimits {
        max_work: limits.max_work.max(1),
        max_rows,
        max_time_ms: max_time_ms.max(1),
        max_bytes: defaults.max_bytes,
        max_supports_per_fact: max_supports_per_fact.max(1),
        max_recursion_depth: max_recursion_depth.max(1),
    })
}
