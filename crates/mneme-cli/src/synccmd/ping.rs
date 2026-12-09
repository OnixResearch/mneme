//! Bounded, read-only `iroh-ping 1.0` peer probe (`mneme sync ping`).
//!
//! Uses [`mneme_sync::SyncNode::ping_peer`] (allowlisted on the remote peer,
//! panic-free, stdout-silent), captures [`mneme_sync::SyncNode::status_snapshot`]
//! (`n0-watcher 1.0`) and [`mneme_sync::SyncNode::ping_metrics`], and strictly
//! enforces [`super::route::TransportPlan`] (including `PrivateOnly` relay
//! confinement).
//!
//! By default `sync ping` loads the existing local device identity read-only
//! (failing cleanly if not yet initialized — never creating an identity and
//! never mutating the vault) because `AllowlistedPingProtocol` requires an
//! allowlisted peer identity. Pass `--ephemeral` to probe with a fresh
//! ephemeral key (e.g. to verify unauthorized-peer rejection).

/// Schema identifier for `mneme sync ping` JSON output.
const PING_SCHEMA: &str = "mneme.sync.ping.v1";
/// Default total ping probe deadline in milliseconds (`mneme_sync::DEFAULT_PING_TIMEOUT_SECS * 1000`).
const DEFAULT_PING_TIMEOUT_MS: u64 = 5_000;
/// Maximum allowed ping probe deadline in milliseconds.
const MAX_PING_TIMEOUT_MS: u64 = 10_000;
/// Microseconds per millisecond for `rttMillis` reporting.
const MICROS_PER_MILLI: u64 = 1_000;
/// Numerator of the total deadline allocated to bind + ping before shutdown.
const PING_BUDGET_NUMERATOR: u32 = 3;
/// Denominator of the total deadline allocated to bind + ping before shutdown.
const PING_BUDGET_DENOMINATOR: u32 = 4;

#[derive(clap::Args)]
pub(crate) struct Args {
    /// Workspace root directory (opened read-only; never mutates the vault).
    root: std::path::PathBuf,
    /// Target peer Ed25519 NodeId (mutually exclusive with `--ticket`).
    #[arg(
        long,
        group = "target",
        conflicts_with = "ticket",
        required_unless_present = "ticket"
    )]
    peer: Option<String>,
    /// Canonical `mnemepair...` vault pairing ticket (mutually exclusive with `--peer`).
    #[arg(
        long,
        group = "target",
        conflicts_with = "peer",
        required_unless_present = "peer"
    )]
    ticket: Option<String>,
    /// Explicit peer socket address(es) as `<IP:PORT>` or `<NODE_ID>=<IP:PORT>`.
    #[arg(long = "peer-addr", value_name = "[NODE_ID=]ADDR")]
    peer_addrs: Vec<String>,
    /// Relay URL(s) the peer is reachable through (under `--relay-mode private-only`,
    /// every URL must be on `--relay-url`).
    #[arg(long = "peer-relay", value_name = "URL")]
    peer_relays: Vec<String>,
    /// Discovery mode (`mdns` by default; `offline` by default under
    /// `--relay-mode private-only`, which also permits `blinded-dht` and `private-rendezvous`).
    #[arg(long, value_enum)]
    discovery: Option<super::DiscoveryArg>,
    #[command(flatten)]
    discovery_options: super::discovery::DiscoveryOptions,
    /// Disable Iroh relays even when using `--discovery mdns-dht`.
    #[arg(
        long = "no-relay",
        visible_alias = "iroh-no-relay",
        conflicts_with = "relay_mode"
    )]
    no_relay: bool,
    #[command(flatten)]
    relay: super::relay::Options,
    /// Bounded timeout in milliseconds for the ping probe (`1..=10000`).
    #[arg(
        long,
        default_value_t = DEFAULT_PING_TIMEOUT_MS,
        value_parser = clap::value_parser!(u64).range(1..=MAX_PING_TIMEOUT_MS)
    )]
    timeout_ms: u64,
    /// Explicitly select the local device identity (the default for `sync ping`,
    /// since `AllowlistedPingProtocol` requires an allowlisted peer identity).
    #[arg(long = "use-device-identity", conflicts_with = "ephemeral")]
    use_device_identity: bool,
    /// Probe using a fresh ephemeral Ed25519 key instead of the local device identity
    /// (useful for verifying unauthorized-peer rejection).
    #[arg(long = "ephemeral", conflicts_with = "use_device_identity")]
    ephemeral: bool,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Print structured JSON instead of text.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy)]
// Which key identity `sync ping` binds its outbound endpoint with.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum PingIdentity {
    Device,
    Ephemeral,
}

impl PingIdentity {
    const fn from_args(args: &Args) -> Self {
        if args.ephemeral {
            Self::Ephemeral
        } else {
            let _ = args.use_device_identity;
            Self::Device
        }
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Ephemeral => "ephemeral",
        }
    }
}

/// Measured result of one `iroh-ping 1.0` probe plus `n0-watcher` status snapshot.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum PingOutcome {
    Ok {
        rtt_micros: u64,
        pings_sent: u64,
        connected_peers: Vec<String>,
    },
    Failed {
        status: &'static str,
        pings_sent: u64,
        connected_peers: Vec<String>,
        reason: String,
    },
}

impl PingOutcome {
    pub(super) const fn is_ok(&self) -> bool {
        matches!(self, Self::Ok { .. })
    }

    pub(super) fn doctor_json(&self) -> serde_json::Value {
        match self {
            Self::Ok {
                rtt_micros,
                pings_sent,
                connected_peers,
            } => serde_json::json!({
                "status": "ok",
                "rttMicros": rtt_micros,
                "rttMillis": rtt_micros / MICROS_PER_MILLI,
                "pingsSent": pings_sent,
                "connectedPeers": connected_peers,
            }),
            Self::Failed {
                status,
                pings_sent,
                connected_peers,
                reason,
            } => serde_json::json!({
                "status": status,
                "pingsSent": pings_sent,
                "connectedPeers": connected_peers,
                "reason": reason,
            }),
        }
    }
}

struct PingTarget {
    peer: iroh::EndpointId,
    addrs: Vec<std::net::SocketAddr>,
    peer_relays: Vec<String>,
    transport: super::ticket::EffectiveTransport,
    ticket_vault_id: Option<String>,
}

pub(crate) fn run(args: Args) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = super::sync_paths(&args.root, args.state_dir.clone());
    let identity_mode = PingIdentity::from_args(&args);
    let secret_key = load_ping_secret_key(&paths, identity_mode)?;
    let local_endpoint_id = secret_key.public();
    let target = resolve_ping_target(&args, &paths)?;
    let started = crate::clock::monotonic_now();
    let timeout = std::time::Duration::from_millis(args.timeout_ms);
    let deadline_std = started.checked_add(timeout).unwrap_or(started);
    let rt = super::runtime()?;
    let plan_budget = deadline_std.saturating_duration_since(crate::clock::monotonic_now());
    let plan = resolve_ping_plan(&rt, &args, &target, plan_budget)?;
    let route = plan.peer_route(target.peer, &target.addrs);
    let allowlist = load_ping_allowlist(&paths, identity_mode, &plan, target.peer)?;
    let outcome = rt.block_on(run_ping_probe(
        secret_key,
        allowlist,
        &plan,
        target.peer,
        route,
        deadline_std,
    ))?;
    let report = ping_report_json(
        target.peer,
        identity_mode,
        local_endpoint_id,
        target.ticket_vault_id.as_deref(),
        &outcome,
    );
    if args.json {
        crate::print_json(&report)?;
    } else {
        super::doctor::print_text(&report)?;
    }
    if outcome.is_ok() {
        Ok(std::process::ExitCode::SUCCESS)
    } else {
        Ok(std::process::ExitCode::FAILURE)
    }
}

fn load_ping_secret_key(
    paths: &mneme_sync::SyncPaths,
    identity: PingIdentity,
) -> Result<iroh::SecretKey, crate::CliError> {
    match identity {
        PingIdentity::Ephemeral => mneme_sync::generate_secret_key().map_err(super::sync_error),
        PingIdentity::Device => {
            let key_path = paths.identity_path();
            match super::load_existing_secret_key(&key_path)? {
                Some(key) => Ok(key),
                None => Err(crate::CliError::Message(format!(
                    "device identity not found at {}; run `mneme sync identity` first or pass --ephemeral",
                    key_path.display()
                ))),
            }
        }
    }
}

fn resolve_ping_target(
    args: &Args,
    paths: &mneme_sync::SyncPaths,
) -> Result<PingTarget, crate::CliError> {
    if let Some(raw_ticket) = args.ticket.as_deref() {
        let local_vault_id = super::resolve_cli_vault_id(&args.root, paths)?;
        let resolved = super::ticket::decode_for_workspace(raw_ticket, &local_vault_id)?;
        let explicit_addrs = super::parse_sync_peer_addrs(resolved.peer, &args.peer_addrs)?;
        let addrs = super::ticket::merge_peer_addrs(&resolved.addrs, &explicit_addrs);
        let peer_relays = super::ticket::merge_peer_relays(&resolved.relay_urls, &args.peer_relays);
        let relay_override = if args.no_relay {
            super::ticket::RelayOverride::NoRelay
        } else if args.relay.relay_mode.is_some() {
            super::ticket::RelayOverride::ExplicitMode
        } else {
            super::ticket::RelayOverride::FromTicket
        };
        let transport = super::ticket::effective_transport(
            &resolved.ticket,
            args.discovery,
            &args.relay,
            relay_override,
        );
        return Ok(PingTarget {
            peer: resolved.peer,
            addrs,
            peer_relays,
            transport,
            ticket_vault_id: Some(resolved.ticket.vault_id),
        });
    }
    let peer_text = args.peer.as_deref().ok_or_else(|| {
        crate::CliError::Message("either --peer or --ticket is required".to_owned())
    })?;
    let peer = mneme_sync::parse_endpoint_id(peer_text).map_err(super::sync_error)?;
    let addrs = super::parse_sync_peer_addrs(peer, &args.peer_addrs)?;
    Ok(PingTarget {
        peer,
        addrs,
        peer_relays: args.peer_relays.clone(),
        transport: super::ticket::EffectiveTransport {
            discovery: args.discovery,
            no_relay: args.no_relay,
            relay: args.relay.clone(),
        },
        ticket_vault_id: None,
    })
}

fn resolve_ping_plan(
    rt: &super::SyncRuntime,
    args: &Args,
    target: &PingTarget,
    timeout: std::time::Duration,
) -> Result<super::route::TransportPlan, crate::CliError> {
    rt.block_on(super::route::TransportPlan::resolve(
        super::route::TransportRequest {
            discovery: target.transport.discovery,
            discovery_options: &args.discovery_options,
            no_relay: target.transport.no_relay,
            relay: &target.transport.relay,
            peer_relays: &target.peer_relays,
            bootstrap: &[],
            probe_timeout: timeout,
            fill_nonce: getrandom::fill,
        },
    ))?
    .map_err(crate::CliError::Message)
}

fn load_ping_allowlist(
    paths: &mneme_sync::SyncPaths,
    identity: PingIdentity,
    plan: &super::route::TransportPlan,
    peer: iroh::EndpointId,
) -> Result<mneme_sync::PeerAllowlist, crate::CliError> {
    let mut allowlist = match identity {
        PingIdentity::Device => {
            mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(super::sync_error)?
        }
        PingIdentity::Ephemeral => mneme_sync::PeerAllowlist::new(),
    };
    if matches!(
        plan.engine_discovery,
        mneme_sync::DiscoveryMode::PrivateRendezvous(_)
    ) && !allowlist.is_allowed(peer)
    {
        allowlist.allow(mneme_sync::AllowedPeer {
            node_id: peer,
            label: None,
            allowance: mneme_sync::ScopeAllowance::Any,
        });
    }
    Ok(allowlist)
}

async fn run_ping_probe(
    secret_key: iroh::SecretKey,
    allowlist: mneme_sync::PeerAllowlist,
    plan: &super::route::TransportPlan,
    peer: iroh::EndpointId,
    route: Option<iroh::EndpointAddr>,
    deadline_std: std::time::Instant,
) -> PingOutcome {
    let now = crate::clock::monotonic_now();
    let remaining_total = deadline_std.saturating_duration_since(now);
    if remaining_total.is_zero() {
        return PingOutcome::Failed {
            status: "unreachable",
            pings_sent: 0,
            connected_peers: Vec::new(),
            reason: "timed out before ping probe".to_owned(),
        };
    }
    let ping_by_std = now
        .checked_add(
            remaining_total.saturating_mul(PING_BUDGET_NUMERATOR) / PING_BUDGET_DENOMINATOR,
        )
        .unwrap_or(deadline_std);
    let deadline = tokio::time::Instant::from_std(deadline_std);
    let ping_by = tokio::time::Instant::from_std(ping_by_std);

    let (discovery, relay) = plan.engine_modes();
    let bind_future = mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
        secret_key,
        allowlist: mneme_sync::SharedAllowlist::new(allowlist),
        revocations: mneme_sync::SharedRevocationSet::new(mneme_sync::RevocationSet::new()),
        trusted_roots: std::collections::BTreeSet::new(),
        clock: super::sync_clock(),
        discovery,
        relay,
        bind_addrs: Vec::new(),
    });
    let node = match tokio::time::timeout_at(ping_by, bind_future).await {
        Ok(Ok(node)) => node,
        Ok(Err(error)) => {
            return PingOutcome::Failed {
                status: "unreachable",
                pings_sent: 0,
                connected_peers: Vec::new(),
                reason: format!("bind: {error}"),
            };
        }
        Err(_) => {
            return PingOutcome::Failed {
                status: "unreachable",
                pings_sent: 0,
                connected_peers: Vec::new(),
                reason: "bind timed out".to_owned(),
            };
        }
    };

    if let Some(route) = route {
        node.add_peer_addr(route);
    } else if matches!(
        plan.engine_discovery,
        mneme_sync::DiscoveryMode::PrivateRendezvous(_)
    ) && let Some(failure) = discover_before_ping(&node, ping_by).await
    {
        shutdown_within(node, deadline).await;
        return failure;
    }

    let remaining = ping_by_std.saturating_duration_since(crate::clock::monotonic_now());
    let outcome = execute_ping_on_node(&node, peer, remaining).await;
    shutdown_within(node, deadline).await;
    outcome
}

async fn discover_before_ping(
    node: &mneme_sync::SyncNode,
    ping_by: tokio::time::Instant,
) -> Option<PingOutcome> {
    match tokio::time::timeout_at(ping_by, node.discover_rendezvous_peers()).await {
        Ok(Ok(_discovered)) => None,
        Ok(Err(error)) => Some(PingOutcome::Failed {
            status: "unreachable",
            pings_sent: node.ping_metrics().pings_sent.get(),
            connected_peers: snapshot_peers(node),
            reason: format!("rendezvous: {error}"),
        }),
        Err(_) => Some(PingOutcome::Failed {
            status: "unreachable",
            pings_sent: node.ping_metrics().pings_sent.get(),
            connected_peers: snapshot_peers(node),
            reason: "rendezvous timed out".to_owned(),
        }),
    }
}

async fn shutdown_within(node: mneme_sync::SyncNode, deadline: tokio::time::Instant) {
    if tokio::time::timeout_at(deadline, node.shutdown())
        .await
        .is_err()
    {
        // The deadline covers closing too; an unfinished shutdown is abandoned.
    }
}

/// Run one bounded `SyncNode::ping_peer` probe and capture `n0-watcher` status +
/// `iroh-ping` metrics. Shared by `mneme sync ping` and `mneme sync doctor --ping`.
pub(super) async fn execute_ping_on_node(
    node: &mneme_sync::SyncNode,
    peer: iroh::EndpointId,
    timeout: std::time::Duration,
) -> PingOutcome {
    if timeout.is_zero() {
        return PingOutcome::Failed {
            status: "unreachable",
            pings_sent: node.ping_metrics().pings_sent.get(),
            connected_peers: snapshot_peers(node),
            reason: "timed out before ping".to_owned(),
        };
    }
    match node.ping_peer(peer, timeout).await {
        Ok(report) => {
            let pings_sent = node.ping_metrics().pings_sent.get();
            let connected_peers = snapshot_peers(node);
            PingOutcome::Ok {
                rtt_micros: super::relay::micros(report.rtt),
                pings_sent,
                connected_peers,
            }
        }
        Err(error) => {
            let status = classify_ping_error(&error);
            let pings_sent = node.ping_metrics().pings_sent.get();
            let connected_peers = snapshot_peers(node);
            PingOutcome::Failed {
                status,
                pings_sent,
                connected_peers,
                reason: error.to_string(),
            }
        }
    }
}

fn snapshot_peers(node: &mneme_sync::SyncNode) -> Vec<String> {
    node.status_snapshot()
        .connected_peers
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn classify_ping_error(error: &mneme_sync::Failure) -> &'static str {
    if matches!(error, mneme_sync::Failure::UnauthorizedPeer(_)) {
        return "rejected";
    }
    let text = error.to_string().to_ascii_lowercase();
    if text.contains("not authorized") || text.contains("unauthorized") || text.contains("403") {
        "rejected"
    } else {
        "unreachable"
    }
}

fn ping_report_json(
    peer: iroh::EndpointId,
    identity: PingIdentity,
    local_endpoint_id: iroh::EndpointId,
    ticket_vault_id: Option<&str>,
    outcome: &PingOutcome,
) -> serde_json::Value {
    let mut json = match outcome {
        PingOutcome::Ok {
            rtt_micros,
            pings_sent,
            connected_peers,
        } => serde_json::json!({
            "schema": PING_SCHEMA,
            "peer": peer.to_string(),
            "identity": identity.name(),
            "localEndpointId": local_endpoint_id.to_string(),
            "status": "ok",
            "rttMicros": rtt_micros,
            "rttMillis": rtt_micros / MICROS_PER_MILLI,
            "pingsSent": pings_sent,
            "connectedPeers": connected_peers,
        }),
        PingOutcome::Failed {
            status,
            pings_sent,
            connected_peers,
            reason,
        } => serde_json::json!({
            "schema": PING_SCHEMA,
            "peer": peer.to_string(),
            "identity": identity.name(),
            "localEndpointId": local_endpoint_id.to_string(),
            "status": status,
            "pingsSent": pings_sent,
            "connectedPeers": connected_peers,
            "reason": reason,
        }),
    };
    if let Some(vault_id) = ticket_vault_id {
        json["ticketVaultId"] = serde_json::json!(vault_id);
    }
    json
}

#[cfg(test)]
mod tests {
    #[test]
    fn classify_ping_error_only_marks_explicit_auth_signals_as_rejected() {
        assert_eq!(
            super::classify_ping_error(&mneme_sync::Failure::UnauthorizedPeer("peer".to_owned())),
            "rejected"
        );
        assert_eq!(
            super::classify_ping_error(&mneme_sync::Failure::Transport(
                "closed 403 peer not authorized".to_owned()
            )),
            "rejected"
        );
        assert_eq!(
            super::classify_ping_error(&mneme_sync::Failure::Protocol(
                "pong read: read error: connection lost".to_owned()
            )),
            "unreachable"
        );
        assert_eq!(
            super::classify_ping_error(&mneme_sync::Failure::Transport(
                "ping connection capacity exceeded (429)".to_owned()
            )),
            "unreachable"
        );
    }
}
