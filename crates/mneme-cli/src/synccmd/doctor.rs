//! `mneme sync doctor`: read-only diagnosis of a device's sync readiness.
//!
//! The report names the local endpoint identity, the relay policy and how
//! each private relay answered, the path to an optional peer, the discovery
//! mode, and the workspace head and sync state.
//!
//! The doctor never modifies the vault or the device identity: the identity
//! is read with one read-only open and never created, and the workspace is
//! opened read-only. A `--peer` probe binds a sync node whose engine stages
//! blobs in an ephemeral temporary directory outside the vault. It never
//! reads note text or record payloads: the head comes from ledger metadata,
//! and `--scope` reports only scope metadata, never a fingerprint computed
//! from record envelopes. Network probes use a fresh ephemeral key, never the
//! device key, so a running device keeps its relay registration.

/// Most time the relay probes, and separately the peer probe, may take.
const MAX_PROBE_TIMEOUT_MS: u64 = 10_000;
/// The report format.
const DOCTOR_SCHEMA: &str = "mneme.sync.doctor.v3";
/// The identity every network probe uses.
const PROBE_IDENTITY: &str = "ephemeral-diagnostic";

/// Numerator of the probe deadline budget allocated to connecting before shutdown.
const CONNECT_BUDGET_NUMERATOR: u32 = 3;
/// Denominator of the probe deadline budget allocated to connecting before shutdown.
const CONNECT_BUDGET_DENOMINATOR: u32 = 4;

#[derive(clap::Args)]
pub(crate) struct Args {
    /// Workspace root directory (opened read-only).
    root: std::path::PathBuf,
    /// Scope whose sync metadata to report (`class:local`).
    #[arg(long)]
    scope: Option<String>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Discovery mode the device syncs with (`mdns` by default; `offline` under
    /// `--relay-mode private-only`, which also permits `blinded-dht` and `private-rendezvous`).
    #[arg(long, value_enum)]
    discovery: Option<super::DiscoveryArg>,
    #[command(flatten)]
    discovery_options: super::discovery::DiscoveryOptions,
    /// Actively probe configured private rendezvous server(s) over QUIC using an ephemeral key.
    #[arg(long)]
    probe: bool,
    /// Diagnose with relays disabled, as `--no-relay` does for serve and pull.
    #[arg(long = "no-relay", conflicts_with = "relay_mode")]
    no_relay: bool,
    #[command(flatten)]
    relay: super::relay::Options,
    /// Peer Ed25519 NodeId to check admission for and dial.
    #[arg(long, group = "target", conflicts_with = "ticket")]
    peer: Option<String>,
    /// Canonical `mnemepair...` vault pairing ticket to decode, vault-check, and dial.
    #[arg(long, group = "target", conflicts_with = "peer")]
    ticket: Option<String>,
    /// Explicit peer socket address(es) to dial, as `<IP:PORT>` or `<NODE_ID>=<IP:PORT>`.
    #[arg(long = "peer-addr", value_name = "[NODE_ID=]ADDR", requires = "target")]
    peer_addrs: Vec<String>,
    /// Relay URL the peer is reachable through, as `sync pull --peer-relay` takes it.
    #[arg(long = "peer-relay", value_name = "URL", requires = "target")]
    peer_relays: Vec<String>,
    /// Additionally perform a bounded read-only `iroh-ping 1.0` RTT probe against `--peer` or `--ticket`.
    #[arg(long, requires = "target")]
    ping: bool,
    /// Key-admission policy JSON of a self-hosted relay to check this device and `--peer` against.
    #[arg(long, value_name = "FILE")]
    admission_policy: Option<std::path::PathBuf>,
    /// Deadline for all relay probes together, and for the whole peer probe, in
    /// milliseconds (at most 10000).
    #[arg(long, default_value_t = 2_000, value_parser = clap::value_parser!(u64).range(1..=MAX_PROBE_TIMEOUT_MS))]
    probe_timeout_ms: u64,
    /// Print the report as JSON instead of text.
    #[arg(long)]
    json: bool,
}

#[derive(Clone, Copy)]
// Whether `sync doctor` should additionally run an `iroh-ping 1.0` RTT probe.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum PingProbe {
    Skip,
    Run,
}

pub(crate) fn run(args: Args) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = super::sync_paths(&args.root, args.state_dir.clone());
    let node_id = super::load_existing_endpoint_id(&paths.identity_path())?;
    let policy = load_policy(&args)?;
    let ticket_target = decode_optional_ticket(&args, &paths)?;
    let timeout = std::time::Duration::from_millis(args.probe_timeout_ms);
    let rt = super::runtime()?;
    let plan = resolve_plan(&rt, &args, ticket_target.as_ref(), timeout)?;
    let local = local_report(&args, &paths)?;
    let discovery = rt.block_on(discovery_report(&args, &plan, timeout))?;
    let peer = rt.block_on(peer_report(
        &args,
        &paths,
        &plan,
        policy.as_ref(),
        ticket_target.as_ref(),
        timeout,
    ))??;
    let report = report_json(node_id, policy.as_ref(), &plan, discovery, peer, local);
    if args.json {
        crate::print_json(&report)?;
    } else {
        print_text(&report)?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn decode_optional_ticket(
    args: &Args,
    paths: &mneme_sync::SyncPaths,
) -> Result<Option<super::ticket::ResolvedTicket>, crate::CliError> {
    let Some(raw) = args.ticket.as_deref() else {
        return Ok(None);
    };
    let local_vault_id = super::resolve_cli_vault_id(&args.root, paths)?;
    super::ticket::decode_for_workspace(raw, &local_vault_id).map(Some)
}

/// The admission policy `--admission-policy` names, or `None` without it.
fn load_policy(args: &Args) -> Result<Option<super::admission::KeyPolicy>, crate::CliError> {
    args.admission_policy
        .as_deref()
        .map(super::admission::KeyPolicy::load)
        .transpose()
        .map_err(crate::CliError::Message)
}

/// The transport plan the doctor diagnoses: the same request serve and pull
/// make, with this command's relay policy and probe deadline.
fn resolve_plan(
    rt: &super::SyncRuntime,
    args: &Args,
    ticket: Option<&super::ticket::ResolvedTicket>,
    timeout: std::time::Duration,
) -> Result<super::route::TransportPlan, crate::CliError> {
    let (discovery, no_relay, relay, peer_relays) = match ticket {
        Some(resolved) => {
            let relay_override = if args.no_relay {
                super::ticket::RelayOverride::NoRelay
            } else if args.relay.relay_mode.is_some() {
                super::ticket::RelayOverride::ExplicitMode
            } else {
                super::ticket::RelayOverride::FromTicket
            };
            let effective = super::ticket::effective_transport(
                &resolved.ticket,
                args.discovery,
                &args.relay,
                relay_override,
            );
            let merged_relays =
                super::ticket::merge_peer_relays(&resolved.relay_urls, &args.peer_relays);
            (
                effective.discovery,
                effective.no_relay,
                effective.relay,
                merged_relays,
            )
        }
        None => (
            args.discovery,
            args.no_relay,
            args.relay.clone(),
            args.peer_relays.clone(),
        ),
    };
    rt.block_on(super::route::TransportPlan::resolve(
        super::route::TransportRequest {
            discovery,
            discovery_options: &args.discovery_options,
            no_relay,
            relay: &relay,
            peer_relays: &peer_relays,
            bootstrap: &[],
            probe_timeout: timeout,
            fill_nonce: getrandom::fill,
        },
    ))?
    .map_err(crate::CliError::Message)
}

/// The whole report: identity and admission, the discovery plan, the relay
/// probes, the peer path and the local workspace, from one transport plan.
fn report_json(
    node_id: Option<iroh::EndpointId>,
    policy: Option<&super::admission::KeyPolicy>,
    plan: &super::route::TransportPlan,
    discovery: DiscoveryReport,
    peer: PeerReport,
    local: LocalReport,
) -> serde_json::Value {
    let observed = discovery.observed.combine(peer.observed);
    serde_json::json!({
        "schema": DOCTOR_SCHEMA,
        "identity": identity_json(node_id, policy),
        "probeIdentity": PROBE_IDENTITY,
        "discovery": super::route::discovery_name(plan.discovery),
        "discoveryPlan": discovery.json,
        "relay": relay_json(plan, observed),
        "path": peer.json,
        "workspace": local.workspace,
        "sync": local.sync,
    })
}

/// The device identity and, given a relay policy, what the relay does with
/// the device's own key. The key itself is never used to probe.
fn identity_json(
    node_id: Option<iroh::EndpointId>,
    policy: Option<&super::admission::KeyPolicy>,
) -> serde_json::Value {
    let relay_admission = node_id
        .zip(policy)
        .map(|(id, policy)| policy.admit_endpoint(&id.to_string()).name());
    serde_json::json!({
        "ready": node_id.is_some(),
        "nodeId": node_id.map(|id| id.to_string()),
        "relayAdmission": relay_admission,
    })
}

struct LocalReport {
    workspace: serde_json::Value,
    sync: serde_json::Value,
}

/// Head and sync state from metadata only. Every head field comes from one
/// pinned revision.
fn local_report(
    args: &Args,
    paths: &mneme_sync::SyncPaths,
) -> Result<LocalReport, crate::CliError> {
    let workspace = super::open_read_only(&args.root)?;
    let head = super::workspace_head(&workspace)?;
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(super::sync_error)?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(super::sync_error)?;
    let counts = super::sync_counts(paths)?;
    let scope = args
        .scope
        .as_deref()
        .map(|scope| scope_metadata(&args.root, scope, &state))
        .transpose()?;
    let capabilities = u64::try_from(counts.capabilities)
        .map_err(|error| crate::CliError::Message(format!("capability count: {error}")))?;
    Ok(LocalReport {
        workspace: workspace_json(&head),
        sync: sync_json(&vault_id, &counts, &state, capabilities, scope),
    })
}

/// The workspace head fields, all from one pinned revision.
fn workspace_json(head: &super::WorkspaceHead) -> serde_json::Value {
    serde_json::json!({
        "revision": head.status.revision.to_hex(),
        "headRevisionDigest": head.digest.to_hex(),
        "sequence": head.status.sequence,
        "eligibilityGeneration": head.status.eligibility_generation,
    })
}

/// The sync state fields: counts, receipts, and the scope metadata when one
/// was named.
fn sync_json(
    vault_id: &str,
    counts: &super::SyncCounts,
    state: &mneme_sync::SyncState,
    capability_count: u64,
    scope: Option<serde_json::Value>,
) -> serde_json::Value {
    serde_json::json!({
        "vaultId": vault_id,
        "allowlistCount": counts.allowlist,
        "capabilityCount": capability_count,
        "revocationCount": counts.revocations,
        "receipts": state.receipts.iter().map(receipt_json).collect::<Vec<_>>(),
        "remoteHeadStatus": "unknown",
        "remoteHeadSource": "not_queried",
        "scope": scope,
    })
}

fn receipt_json(receipt: &mneme_sync::SyncReceipt) -> serde_json::Value {
    serde_json::json!({
        "peer": receipt.peer,
        "scope": receipt.scope,
        "remoteRevision": receipt.remote_revision,
        "remoteSequence": receipt.remote_sequence,
        "localSequence": receipt.local_sequence,
    })
}

/// What sync state records about `scope`, without opening any record:
/// whether its blobs are encrypted at rest and the receipts of pulls into
/// it. The pinned engine has no record fingerprint that avoids reading
/// record envelopes, so none is reported.
fn scope_metadata(
    root: &std::path::Path,
    scope: &str,
    state: &mneme_sync::SyncState,
) -> Result<serde_json::Value, crate::CliError> {
    let scope_id = crate::parse_scope_id(scope)?;
    let receipts: Vec<&mneme_sync::SyncReceipt> = state
        .receipts
        .iter()
        .filter(|receipt| crate::parse_scope_id(&receipt.scope).ok().as_ref() == Some(&scope_id))
        .collect();
    debug_assert!(
        receipts.len() <= state.receipts.len(),
        "receipts are filtered from the sync state"
    );
    let latest = receipts
        .iter()
        .max_by_key(|receipt| receipt.local_sequence)
        .map(|receipt| receipt_json(receipt));
    debug_assert_eq!(
        latest.is_some(),
        !receipts.is_empty(),
        "a latest receipt exists exactly when one matched"
    );
    Ok(serde_json::json!({
        "scope": scope_id.to_string(),
        "source": "metadata_only",
        "encryptedAtRest": mneme_store::keytree::is_scope_encrypted(root, &scope_id),
        "receiptCount": receipts.len(),
        "latestReceipt": latest,
        "recordFingerprint": serde_json::Value::Null,
        "recordFingerprintStatus": "unavailable_without_reading_records",
    }))
}

fn relay_json(plan: &super::route::TransportPlan, observed: Observation) -> serde_json::Value {
    let is_public_permitted =
        !plan.is_private_only() && plan.selection.engine != mneme_sync::RelayPreference::Disabled;
    let selected_relays = selected_relays(&plan.probes, &plan.selection);
    serde_json::json!({
        "mode": plan.mode,
        "relayPolicy": if is_public_permitted { "public_permitted" } else { "public_forbidden" },
        "relayUrls": plan
            .probes
            .iter()
            .map(|probe| probe_json(probe, &plan.selection))
            .collect::<Vec<_>>(),
        "selection": plan.selection.status.name(),
        "selectedRelays": selected_relays,
        "observedPublicRelayContact": observed.name(),
    })
}

/// Unique selected relay URLs in listed probe order.
fn selected_relays(
    probes: &[super::relay::Probe],
    selection: &super::relay::Selection,
) -> Vec<String> {
    let mut selected = Vec::new();
    for probe in probes {
        if selection.gives(&probe.url) {
            let url = probe.url.to_string();
            if !selected.contains(&url) {
                selected.push(url);
            }
        }
    }
    debug_assert!(selected.len() <= probes.len());
    selected
}

/// One relay's probes, each reported on its own: `tcpOk` (a diagnostic),
/// `httpPingOk` (HTTP health: `GET /ping`), and `relayTransportVerified`
/// (the WebSocket relay endpoint accepted the relay protocol upgrade).
/// `selected` says whether the endpoint was given this relay.
fn probe_json(
    probe: &super::relay::Probe,
    selection: &super::relay::Selection,
) -> serde_json::Value {
    let is_selected = selection.gives(&probe.url);
    serde_json::json!({
        "url": probe.url.to_string(),
        "status": if probe.is_usable() { "usable" } else { "unusable" },
        "selected": is_selected,
        "tcpOk": probe.tcp_connect.is_reachable(),
        "httpPingOk": probe.http_ping.is_reachable(),
        "relayTransportVerified": probe.relay_transport.is_reachable(),
        "tcpConnect": outcome_json("tcp_connect", &probe.tcp_connect),
        "httpPing": outcome_json("http_ping", &probe.http_ping),
        "relayTransport": outcome_json("websocket_upgrade", &probe.relay_transport),
    })
}

fn outcome_json(probe: &str, outcome: &super::relay::ProbeOutcome) -> serde_json::Value {
    match outcome {
        super::relay::ProbeOutcome::Reachable { rtt_micros } => serde_json::json!({
            "probe": probe,
            "status": "reachable",
            "rttMicros": rtt_micros,
        }),
        super::relay::ProbeOutcome::Unreachable { reason } => serde_json::json!({
            "probe": probe,
            "status": "unreachable",
            "reason": reason,
        }),
    }
}

/// Whether the doctor contacted a public relay. `None` is claimed only when
/// the doctor used no network at all: it probed no relay and bound no Iroh
/// endpoint. A relay probe goes only to a listed URL, but a listed IP
/// address or host name may itself be a public relay service, and the probe
/// cannot establish who operates it, so any probe makes the answer
/// `Unknown`. Once a probe endpoint is bound, Iroh's egress is opaque too
/// (net reports, relay dials for a peer, a failed handshake leaves no
/// connection to inspect), so silence there is `Unknown` as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// The doctor claims exactly these three contact observations; the report's
// `observedPublicRelayContact` values are this closed vocabulary.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum Observation {
    /// The probe endpoint's home relay or a connection path used a relay
    /// positively identified as one of Iroh's public n0 relays.
    Observed,
    /// No relay was probed and no Iroh endpoint was bound: the doctor made
    /// no network contact of any kind.
    None,
    /// Relays were probed or a probe endpoint ran, and nothing showed a
    /// public relay, which does not prove none was contacted. A relay the
    /// doctor cannot classify, such as a peer's privately operated relay
    /// absent from the private list, is no evidence either way.
    Unknown,
}

impl Observation {
    fn name(self) -> &'static str {
        match self {
            Self::Observed => "observed",
            Self::None => "none",
            Self::Unknown => "unknown",
        }
    }

    fn combine(self, other: Self) -> Self {
        match (self, other) {
            (Self::Observed, _) | (_, Self::Observed) => Self::Observed,
            (Self::Unknown, _) | (_, Self::Unknown) => Self::Unknown,
            (Self::None, Self::None) => Self::None,
        }
    }
}

struct DiscoveryReport {
    json: serde_json::Value,
    observed: Observation,
}

async fn discovery_report(
    args: &Args,
    plan: &super::route::TransportPlan,
    timeout: std::time::Duration,
) -> DiscoveryReport {
    let mode_name = super::route::discovery_name(plan.discovery);
    let public_dht_allowed = matches!(plan.engine_discovery, mneme_sync::DiscoveryMode::MdnsAndDht);
    let ambient_mdns_allowed = plan.engine_discovery.is_ambient_discovery();
    let strict_confinement = plan.engine_discovery.requires_strict_confinement();

    match &plan.engine_discovery {
        mneme_sync::DiscoveryMode::OfflineLoopback
        | mneme_sync::DiscoveryMode::MdnsOnly
        | mneme_sync::DiscoveryMode::MdnsAndDht => DiscoveryReport {
            json: serde_json::json!({
                "mode": mode_name,
                "publicDhtAllowed": public_dht_allowed,
                "ambientMdnsAllowed": ambient_mdns_allowed,
                "strictConfinement": strict_confinement,
            }),
            observed: Observation::None,
        },
        mneme_sync::DiscoveryMode::BlindedDht(config) => DiscoveryReport {
            json: serde_json::json!({
                "mode": mode_name,
                "publicDhtAllowed": public_dht_allowed,
                "ambientMdnsAllowed": ambient_mdns_allowed,
                "strictConfinement": strict_confinement,
                "blindedDht": {
                    "keyFileValid": true,
                    "namespaceTagPrefix": super::discovery::namespace_tag_prefix(&config.namespace_key),
                    "epochSecs": config.epoch_secs,
                    "announcementTtlSecs": config.announcement_ttl_secs,
                    "maxClockSkewSecs": config.max_clock_skew_secs,
                    "maxPeersPerQuery": config.max_peers_per_query,
                },
            }),
            observed: Observation::None,
        },
        mneme_sync::DiscoveryMode::PrivateRendezvous(config) => {
            let (probe_status, servers, observed) = if args.probe {
                let (servers, observed) =
                    probe_rendezvous_servers(plan, &config.servers, timeout).await;
                ("probed", servers, observed)
            } else {
                let servers = config
                    .servers
                    .iter()
                    .map(unprobed_rendezvous_server_json)
                    .collect();
                ("not_probed", servers, Observation::None)
            };
            DiscoveryReport {
                json: serde_json::json!({
                    "mode": mode_name,
                    "publicDhtAllowed": public_dht_allowed,
                    "ambientMdnsAllowed": ambient_mdns_allowed,
                    "strictConfinement": strict_confinement,
                    "privateRendezvous": {
                        "keyFileValid": true,
                        "topicTagPrefix": super::discovery::topic_tag_prefix(&config.topic_key),
                        "serverCount": config.servers.len(),
                        "announcementTtlSecs": config.announcement_ttl_secs,
                        "maxClockSkewSecs": config.max_clock_skew_secs,
                        "maxPeersPerQuery": config.max_peers_per_query,
                        "requestTimeoutSecs": config.request_timeout_secs,
                        "probeStatus": probe_status,
                        "servers": servers,
                    },
                }),
                observed,
            }
        }
    }
}

fn unprobed_rendezvous_server_json(server: &iroh::EndpointAddr) -> serde_json::Value {
    serde_json::json!({
        "peer": server.id.to_string(),
        "addrCount": server.ip_addrs().count(),
        "relayUrls": server.relay_urls().map(ToString::to_string).collect::<Vec<_>>(),
        "status": "not_probed",
    })
}

async fn probe_rendezvous_servers(
    plan: &super::route::TransportPlan,
    servers: &[iroh::EndpointAddr],
    timeout: std::time::Duration,
) -> (Vec<serde_json::Value>, Observation) {
    let started = crate::clock::monotonic_now();
    let deadline_std = started.checked_add(timeout).unwrap_or(started);
    let connect_by_std = started
        .checked_add(timeout.saturating_mul(CONNECT_BUDGET_NUMERATOR) / CONNECT_BUDGET_DENOMINATOR)
        .unwrap_or(deadline_std);
    let deadline = tokio::time::Instant::from_std(deadline_std);
    let connect_by = tokio::time::Instant::from_std(connect_by_std);

    let node = match tokio::time::timeout_at(connect_by, bind_probe_node(plan, None)).await {
        Ok(Ok(node)) => node,
        Ok(Err(reason)) => {
            let results = servers
                .iter()
                .map(|server| failed_rendezvous_server_json(server, &reason))
                .collect();
            return (results, Observation::Unknown);
        }
        Err(_) => {
            let results = servers
                .iter()
                .map(|server| failed_rendezvous_server_json(server, "bind timed out"))
                .collect();
            return (results, Observation::Unknown);
        }
    };

    let mut results = Vec::with_capacity(servers.len());
    let mut observed = observe(&node, None);
    for server in servers {
        let dial_started = crate::clock::monotonic_now();
        let connected = tokio::time::timeout_at(
            connect_by,
            node.connect(server.clone(), mneme_sync::RENDEZVOUS_ALPN),
        )
        .await;
        match connected {
            Ok(Ok(connection)) => {
                let handshake =
                    crate::clock::monotonic_now().saturating_duration_since(dial_started);
                let dial = connected_dial(&node, &connection, handshake);
                connection.close(iroh::endpoint::VarInt::from_u32(0), b"doctor");
                observed = observed.combine(dial.observed);
                let mut entry = serde_json::json!({
                    "peer": server.id.to_string(),
                    "addrCount": server.ip_addrs().count(),
                    "relayUrls": server.relay_urls().map(ToString::to_string).collect::<Vec<_>>(),
                    "status": "reachable",
                    "pathStatus": dial.status,
                });
                if let Some(rtt) = dial.rtt_micros {
                    entry["rttMicros"] = serde_json::json!(rtt);
                    entry["rttMillis"] = serde_json::json!(rtt / 1_000);
                }
                results.push(entry);
            }
            Ok(Err(error)) => {
                observed = observed.combine(observe(&node, None));
                results.push(failed_rendezvous_server_json(
                    server,
                    &format!("connect: {error}"),
                ));
            }
            Err(_) => {
                observed = observed.combine(observe(&node, None));
                results.push(failed_rendezvous_server_json(server, "timed out"));
            }
        }
    }
    if tokio::time::timeout_at(deadline, node.shutdown())
        .await
        .is_err()
    {
        // The deadline covers closing too; an unfinished shutdown is abandoned.
    }
    (results, observed)
}

fn failed_rendezvous_server_json(server: &iroh::EndpointAddr, reason: &str) -> serde_json::Value {
    serde_json::json!({
        "peer": server.id.to_string(),
        "addrCount": server.ip_addrs().count(),
        "relayUrls": server.relay_urls().map(ToString::to_string).collect::<Vec<_>>(),
        "status": "unreachable",
        "reason": reason,
    })
}

struct PeerReport {
    json: serde_json::Value,
    observed: Observation,
}

async fn peer_report(
    args: &Args,
    paths: &mneme_sync::SyncPaths,
    plan: &super::route::TransportPlan,
    policy: Option<&super::admission::KeyPolicy>,
    ticket: Option<&super::ticket::ResolvedTicket>,
    timeout: std::time::Duration,
) -> Result<PeerReport, crate::CliError> {
    let (peer, addrs) = match (ticket, args.peer.as_deref()) {
        (Some(resolved), _) => {
            let explicit_addrs = super::parse_sync_peer_addrs(resolved.peer, &args.peer_addrs)?;
            let merged = super::ticket::merge_peer_addrs(&resolved.addrs, &explicit_addrs);
            (resolved.peer, merged)
        }
        (None, Some(peer_text)) => {
            let peer = mneme_sync::parse_endpoint_id(peer_text).map_err(super::sync_error)?;
            let addrs = super::parse_sync_peer_addrs(peer, &args.peer_addrs)?;
            debug_assert!(
                addrs.len() <= args.peer_addrs.len(),
                "each --peer-addr yields at most one address"
            );
            (peer, addrs)
        }
        (None, None) => {
            let is_local_only = plan.selection.engine == mneme_sync::RelayPreference::Disabled
                && plan.discovery != super::DiscoveryArg::MdnsDht
                && !args.probe;
            let status = if is_local_only {
                "offline_local_only"
            } else {
                "not_probed"
            };
            let observed = if plan.probes.is_empty() {
                Observation::None
            } else {
                Observation::Unknown
            };
            return Ok(PeerReport {
                json: serde_json::json!({ "status": status }),
                observed,
            });
        }
    };
    let admission = admission_json(paths, peer, policy)?;
    let route = plan.peer_route(peer, &addrs);
    let route_json = route_json(plan, route.as_ref());
    let ping_probe = if args.ping {
        PingProbe::Run
    } else {
        PingProbe::Skip
    };
    let dial = dial_peer(plan, peer, route, ping_probe, timeout).await;
    debug_assert_eq!(
        dial.rtt_micros.is_some(),
        dial.reason.is_none(),
        "a dial reports a round trip or a reason, never both"
    );
    let mut json = serde_json::json!({
        "peer": peer.to_string(),
        "status": dial.status,
        "probeIdentity": PROBE_IDENTITY,
        "route": route_json,
        "admission": admission,
    });
    if let Some(rtt) = dial.rtt_micros {
        json["rttMicros"] = serde_json::json!(rtt);
        json["rttMillis"] = serde_json::json!(rtt / 1_000);
    }
    if let Some(reason) = dial.reason {
        json["reason"] = serde_json::json!(reason);
    }
    if let Some(resolved) = ticket {
        json["ticket"] = super::ticket::ticket_summary_json(&resolved.ticket);
    }
    if let Some(ping) = dial.ping {
        json["ping"] = ping.doctor_json();
    }
    Ok(PeerReport {
        json,
        observed: dial.observed,
    })
}

/// How the probe finds the peer: the explicit route sync would add, and
/// whether discovery also runs.
fn route_json(
    plan: &super::route::TransportPlan,
    route: Option<&iroh::EndpointAddr>,
) -> serde_json::Value {
    let is_discovery = plan.discovery != super::DiscoveryArg::Offline;
    let source = match (route.is_some(), is_discovery) {
        (true, true) => "explicit+discovery",
        (true, false) => "explicit",
        (false, true) => "discovery",
        (false, false) => "none",
    };
    serde_json::json!({
        "source": source,
        "addrCount": route.map_or(0, |route| route.ip_addrs().count()),
        "relayUrls": route
            .map(|route| route.relay_urls().map(ToString::to_string).collect::<Vec<_>>())
            .unwrap_or_default(),
    })
}

fn admission_json(
    paths: &mneme_sync::SyncPaths,
    peer: iroh::EndpointId,
    policy: Option<&super::admission::KeyPolicy>,
) -> Result<serde_json::Value, crate::CliError> {
    let allowlist =
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(super::sync_error)?;
    let relay_json = policy.map(|policy| {
        serde_json::json!({
            "decision": policy.admit_endpoint(&peer.to_string()).name(),
            "enrolledCount": policy.enrolled_endpoints.len(),
            "bannedCount": policy.banned_endpoints.len(),
            "maxPeersPerEndpoint": policy.max_peers_per_endpoint,
            "rateLimitKibPerSec": policy.rate_limit_kib_per_sec,
        })
    });
    Ok(serde_json::json!({
        "localAllowlist": if allowlist.is_allowed(peer) { "allowed" } else { "not_allowed" },
        "relayPolicy": relay_json,
    }))
}

struct Dial {
    status: &'static str,
    rtt_micros: Option<u64>,
    reason: Option<String>,
    observed: Observation,
    ping: Option<super::ping::PingOutcome>,
}

/// Dial the peer's sync ALPN from a sync node bound exactly as `sync pull`
/// binds one (same discovery, relay and explicit route) but with a fresh
/// ephemeral key and no trust, note which path carries the connection, and
/// close it. One deadline covers bind, connect, optional `iroh-ping` probe,
/// and close: connecting/probing may use three quarters of it, and closing
/// what remains.
async fn dial_peer(
    plan: &super::route::TransportPlan,
    peer: iroh::EndpointId,
    route: Option<iroh::EndpointAddr>,
    ping_probe: PingProbe,
    timeout: std::time::Duration,
) -> Dial {
    let started = crate::clock::monotonic_now();
    debug_assert!(!timeout.is_zero(), "clap admits at least one millisecond");
    let deadline_std = started.checked_add(timeout).unwrap_or(started);
    let connect_by_std = started
        .checked_add(timeout.saturating_mul(CONNECT_BUDGET_NUMERATOR) / CONNECT_BUDGET_DENOMINATOR)
        .unwrap_or(deadline_std);
    let deadline = tokio::time::Instant::from_std(deadline_std);
    let connect_by = tokio::time::Instant::from_std(connect_by_std);
    debug_assert!(
        connect_by <= deadline,
        "connecting stays inside the one deadline"
    );
    let ephemeral_peer = matches!(
        plan.engine_discovery,
        mneme_sync::DiscoveryMode::PrivateRendezvous(_)
    )
    .then_some(peer);
    let node =
        match tokio::time::timeout_at(connect_by, bind_probe_node(plan, ephemeral_peer)).await {
            Ok(Ok(node)) => node,
            Ok(Err(reason)) => return failed_with_ping(reason, Observation::Unknown, ping_probe),
            Err(_) => {
                return failed_with_ping(
                    "bind timed out".to_owned(),
                    Observation::Unknown,
                    ping_probe,
                );
            }
        };
    if let Some(route) = route {
        node.add_peer_addr(route);
    } else if matches!(
        plan.engine_discovery,
        mneme_sync::DiscoveryMode::PrivateRendezvous(_)
    ) {
        match tokio::time::timeout_at(connect_by, node.discover_rendezvous_peers()).await {
            Ok(Ok(_discovered)) => {}
            Ok(Err(error)) => {
                let dial = failed_with_ping(
                    format!("rendezvous: {error}"),
                    observe(&node, None),
                    ping_probe,
                );
                if tokio::time::timeout_at(deadline, node.shutdown())
                    .await
                    .is_err()
                {
                    // Deadline covers closing too.
                }
                return dial;
            }
            Err(_) => {
                let dial = failed_with_ping(
                    "rendezvous timed out".to_owned(),
                    observe(&node, None),
                    ping_probe,
                );
                if tokio::time::timeout_at(deadline, node.shutdown())
                    .await
                    .is_err()
                {
                    // Deadline covers closing too.
                }
                return dial;
            }
        }
    }
    let dial_started = crate::clock::monotonic_now();
    let connected = tokio::time::timeout_at(
        connect_by,
        node.connect(peer, mneme_sync::SYNC_CONTROL_ALPN),
    )
    .await;
    let mut dial = match connected {
        Ok(Ok(connection)) => {
            let handshake = crate::clock::monotonic_now().saturating_duration_since(dial_started);
            let dial = connected_dial(&node, &connection, handshake);
            connection.close(iroh::endpoint::VarInt::from_u32(0), b"doctor");
            dial
        }
        Ok(Err(error)) => failed(format!("connect: {error}"), observe(&node, None)),
        Err(_) => failed("timed out".to_owned(), observe(&node, None)),
    };
    if matches!(ping_probe, PingProbe::Run) {
        let remaining = connect_by_std.saturating_duration_since(crate::clock::monotonic_now());
        dial.ping = Some(super::ping::execute_ping_on_node(&node, peer, remaining).await);
        dial.observed = dial.observed.combine(observe(&node, None));
    }
    if tokio::time::timeout_at(deadline, node.shutdown())
        .await
        .is_err()
    {
        // The deadline covers closing too; an unfinished shutdown is
        // abandoned and the node dropped.
    }
    dial
}

async fn bind_probe_node(
    plan: &super::route::TransportPlan,
    ephemeral_peer: Option<iroh::EndpointId>,
) -> Result<mneme_sync::SyncNode, String> {
    let key = mneme_sync::generate_secret_key().map_err(|error| error.to_string())?;
    let (discovery, relay) = plan.engine_modes();
    let mut allowlist = mneme_sync::PeerAllowlist::new();
    if let Some(peer) = ephemeral_peer {
        allowlist.allow(mneme_sync::AllowedPeer {
            node_id: peer,
            label: None,
            allowance: mneme_sync::ScopeAllowance::Any,
        });
    }
    mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
        secret_key: key,
        allowlist: mneme_sync::SharedAllowlist::new(allowlist),
        revocations: mneme_sync::SharedRevocationSet::new(mneme_sync::RevocationSet::new()),
        trusted_roots: std::collections::BTreeSet::new(),
        clock: super::sync_clock(),
        discovery,
        relay,
        bind_addrs: Vec::new(),
    })
    .await
    .map_err(|error| format!("bind: {error}"))
}

fn connected_dial(
    node: &mneme_sync::SyncNode,
    connection: &iroh::endpoint::Connection,
    handshake: std::time::Duration,
) -> Dial {
    let paths = connection.paths();
    let selected = paths.iter().find(|path| path.is_selected());
    let (status, rtt) = match selected {
        Some(path) if path.is_relay() => ("relayed", path.rtt()),
        Some(path) => ("direct", path.rtt()),
        None => ("connected", handshake),
    };
    Dial {
        status,
        rtt_micros: Some(super::relay::micros(rtt)),
        reason: None,
        observed: observe(node, Some(connection)),
        ping: None,
    }
}

/// Classify the relays the bound probe node shows in use: the home relay
/// its address carries and the relay paths of `connection`, as
/// [`classify`] does.
fn observe(
    node: &mneme_sync::SyncNode,
    connection: Option<&iroh::endpoint::Connection>,
) -> Observation {
    let mut seen: Vec<iroh::RelayUrl> = node.addr().relay_urls().cloned().collect();
    if let Some(connection) = connection {
        seen.extend(connection_relays(connection));
    }
    classify(&seen)
}

/// `Observed` when a relay in `seen` is positively identified as one of
/// Iroh's public n0 relays; `Unknown` otherwise. A relay outside the
/// private list is not thereby public: under `private-preferred` a peer
/// route may name a second, privately operated relay. And a bound endpoint
/// can contact relays in ways it does not report, so no public relay seen
/// is still `Unknown`, never `None`.
fn classify(seen: &[iroh::RelayUrl]) -> Observation {
    if seen.iter().any(super::relay::is_public) {
        Observation::Observed
    } else {
        Observation::Unknown
    }
}

/// The relay addresses the open paths of `connection` are using.
fn connection_relays(connection: &iroh::endpoint::Connection) -> Vec<iroh::RelayUrl> {
    connection
        .paths()
        .iter()
        .filter_map(|path| {
            if let iroh::TransportAddr::Relay(url) = path.remote_addr() {
                Some(url.clone())
            } else {
                None
            }
        })
        .collect()
}

fn failed(reason: String, observed: Observation) -> Dial {
    Dial {
        status: "unreachable",
        rtt_micros: None,
        reason: Some(reason),
        observed,
        ping: None,
    }
}

fn failed_with_ping(reason: String, observed: Observation, ping_probe: PingProbe) -> Dial {
    let ping = match ping_probe {
        PingProbe::Skip => None,
        PingProbe::Run => Some(super::ping::PingOutcome::Failed {
            status: "unreachable",
            pings_sent: 0,
            connected_peers: Vec::new(),
            reason: reason.clone(),
        }),
    };
    Dial {
        status: "unreachable",
        rtt_micros: None,
        reason: Some(reason),
        observed,
        ping,
    }
}

/// One `key: value` line per reported field, nested fields dotted, in
/// document order.
pub(super) fn print_text(report: &serde_json::Value) -> Result<(), crate::CliError> {
    use std::io::Write as _;

    let mut out = std::io::stdout().lock();
    for line in flatten(report) {
        writeln!(out, "{line}")
            .map_err(|error| crate::CliError::Message(format!("write report: {error}")))?;
    }
    Ok(())
}

/// The report's leaves as `name: value` lines in document order, walked
/// with an explicit stack so nesting depth never grows the call stack.
fn flatten(report: &serde_json::Value) -> Vec<String> {
    let mut pending = vec![(String::new(), report)];
    std::iter::from_fn(move || {
        while let Some((prefix, value)) = pending.pop() {
            if let Some(line) = leaf_line(&prefix, value) {
                return Some(line);
            }
            pending.extend(children(&prefix, value));
        }
        None
    })
    .collect()
}

/// The `name: value` line of a leaf, or `None` for an object or array.
fn leaf_line(prefix: &str, value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) => Some(format!("{prefix}: {text}")),
        serde_json::Value::Null => Some(format!("{prefix}: -")),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            Some(format!("{prefix}: {value}"))
        }
        serde_json::Value::Object(_) | serde_json::Value::Array(_) => None,
    }
}

/// The named children of an object or array, last first, so popping them
/// off a stack visits them in document order.
fn children<'report>(
    prefix: &str,
    value: &'report serde_json::Value,
) -> Vec<(String, &'report serde_json::Value)> {
    match value {
        serde_json::Value::Object(map) => map
            .iter()
            .rev()
            .map(|(key, child)| {
                let name = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                (name, child)
            })
            .collect(),
        serde_json::Value::Array(items) => items
            .iter()
            .enumerate()
            .rev()
            .map(|(index, child)| (format!("{prefix}[{index}]"), child))
            .collect(),
        serde_json::Value::String(_)
        | serde_json::Value::Null
        | serde_json::Value::Bool(_)
        | serde_json::Value::Number(_) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_public_n0_relay_is_observed_contact() -> Result<(), iroh::RelayUrlParseError> {
        let unlisted_private: iroh::RelayUrl = "https://relay.peer.example/private/".parse()?;
        let public: iroh::RelayUrl = "https://use1-1.relay.n0.iroh.link./".parse()?;
        let lookalike: iroh::RelayUrl = "https://n0.iroh.link.example/".parse()?;
        assert_eq!(
            super::classify(std::slice::from_ref(&unlisted_private)),
            super::Observation::Unknown
        );
        assert_eq!(super::classify(&[lookalike]), super::Observation::Unknown);
        assert_eq!(
            super::classify(&[unlisted_private, public]),
            super::Observation::Observed
        );
        assert_eq!(super::classify(&[]), super::Observation::Unknown);
        Ok(())
    }
}
