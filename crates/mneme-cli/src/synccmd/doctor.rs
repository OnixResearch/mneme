//! `mneme sync doctor`: read-only diagnosis of a device's sync readiness.
//!
//! The report names the local endpoint identity, the relay policy and how
//! each private relay answered, the path to an optional peer, the discovery
//! mode, and the workspace head and sync state. It never reads note text:
//! the workspace is opened read-only and only revision ids, digests, counts
//! and fingerprints are reported.

use super::relay;

/// Most time any one probe may take.
const MAX_PROBE_TIMEOUT_MS: u64 = 10_000;
/// The report format.
const DOCTOR_SCHEMA: &str = "mneme.sync.doctor.v1";

#[derive(clap::Args)]
pub(crate) struct DoctorArgs {
    /// Workspace root directory (opened read-only).
    root: std::path::PathBuf,
    /// Scope whose sync set to summarize (`class:local`).
    #[arg(long)]
    scope: Option<String>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Discovery mode the device syncs with.
    #[arg(long, value_enum, default_value_t = super::DiscoveryArg::Mdns)]
    discovery: super::DiscoveryArg,
    /// Diagnose with relays disabled, as `--no-relay` does for serve and pull.
    #[arg(long = "no-relay", conflicts_with = "relay_mode")]
    no_relay: bool,
    #[command(flatten)]
    relay: relay::RelayArgs,
    /// Peer Ed25519 NodeId to check admission for and dial.
    #[arg(long)]
    peer: Option<String>,
    /// Explicit peer socket address(es) to dial, as `<IP:PORT>` or `<NODE_ID>=<IP:PORT>`.
    #[arg(long = "peer-addr", value_name = "[NODE_ID=]ADDR", requires = "peer")]
    peer_addrs: Vec<String>,
    /// Key-admission policy JSON of a self-hosted relay to check `--peer` against.
    #[arg(long, value_name = "FILE")]
    admission_policy: Option<std::path::PathBuf>,
    /// Bound on each relay and peer probe, in milliseconds (at most 10000).
    #[arg(long, default_value_t = 2_000, value_parser = clap::value_parser!(u64).range(1..=MAX_PROBE_TIMEOUT_MS))]
    probe_timeout_ms: u64,
    /// Print the report as JSON instead of text.
    #[arg(long)]
    json: bool,
}

pub(crate) fn run_doctor(args: DoctorArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = super::sync_paths(&args.root, args.state_dir.clone());
    let key = super::load_existing_secret_key(&paths.identity_path())?;
    let local = local_report(&args, &paths, key.as_ref())?;
    let rt = super::runtime()?;
    let network = rt.block_on(network_report(&args, &paths, key))?;
    let report = serde_json::json!({
        "schema": DOCTOR_SCHEMA,
        "identity": local.identity,
        "discovery": discovery_name(args.discovery),
        "relay": network.relay,
        "path": network.path,
        "workspace": local.workspace,
        "sync": local.sync,
    });
    if args.json {
        crate::print_json(&report)?;
    } else {
        print_text(&report)?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

struct LocalReport {
    identity: serde_json::Value,
    workspace: serde_json::Value,
    sync: serde_json::Value,
}

fn local_report(
    args: &DoctorArgs,
    paths: &mneme_sync::SyncPaths,
    key: Option<&iroh::SecretKey>,
) -> Result<LocalReport, crate::CliError> {
    let identity = serde_json::json!({
        "ready": key.is_some(),
        "nodeId": key.map(|key| key.public().to_string()),
    });
    let workspace = super::open_read_only(&args.root)?;
    let head = super::workspace_head(&workspace)?;
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(super::sync_error)?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(super::sync_error)?;
    let counts = super::sync_counts(paths)?;
    let scope = args
        .scope
        .as_deref()
        .map(|scope| scope_summary(&workspace, scope))
        .transpose()?;
    let capabilities = u64::try_from(counts.capabilities)
        .map_err(|error| crate::CliError::Message(format!("capability count: {error}")))?;
    Ok(LocalReport {
        identity,
        workspace: serde_json::json!({
            "revision": head.status.revision.to_hex(),
            "headRevisionDigest": head.digest.to_hex(),
            "sequence": head.status.sequence,
            "eligibilityGeneration": head.status.eligibility_generation,
        }),
        sync: serde_json::json!({
            "vaultId": vault_id,
            "allowlistCount": counts.allowlist,
            "capabilityCount": capabilities,
            "revocationCount": counts.revocations,
            "receipts": state.receipts.iter().map(receipt_json).collect::<Vec<_>>(),
            "scope": scope,
        }),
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

/// The scope's range-based set reconciliation set: how many revisions and
/// blobs it holds and the fingerprint a peer compares first.
fn scope_summary(
    workspace: &mneme_store::Workspace,
    scope: &str,
) -> Result<serde_json::Value, crate::CliError> {
    let scope_id = crate::parse_scope_id(scope)?;
    let set =
        mneme_sync::collect_local_rbsr_set(workspace, &scope_id).map_err(super::sync_error)?;
    let fingerprint = set.root_fingerprint();
    Ok(serde_json::json!({
        "scope": scope,
        "rbsrItemCount": set.len_u64(),
        "rbsrRootFingerprint": hex(&fingerprint.digest),
    }))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn discovery_name(discovery: super::DiscoveryArg) -> &'static str {
    match discovery {
        super::DiscoveryArg::Mdns => "mdns",
        super::DiscoveryArg::MdnsDht => "mdns-dht",
        super::DiscoveryArg::Offline => "offline",
    }
}

struct NetworkReport {
    relay: serde_json::Value,
    path: serde_json::Value,
}

async fn network_report(
    args: &DoctorArgs,
    paths: &mneme_sync::SyncPaths,
    key: Option<iroh::SecretKey>,
) -> Result<NetworkReport, crate::CliError> {
    let timeout = std::time::Duration::from_millis(args.probe_timeout_ms);
    let preference =
        relay::RelayPreference::from_args(&args.relay).map_err(crate::CliError::Message)?;
    let probes = match &preference {
        Some(preference) => relay::probe_relays(preference.relay_urls(), timeout).await,
        None => Vec::new(),
    };
    let (mode, selection) = match &preference {
        Some(preference) => (preference.name(), preference.select(&probes)),
        None => implied_selection(args),
    };
    let peer = peer_report(args, paths, key, &selection, timeout).await?;
    let relay = serde_json::json!({
        "mode": mode,
        "relayUrls": probes.iter().map(probe_json).collect::<Vec<_>>(),
        "selection": selection.status.name(),
        "selectedRelay": selected_relay(&selection),
        "publicRelayContacted": peer.dialed && selection.uses_public_relays(),
    });
    Ok(NetworkReport {
        relay,
        path: peer.json,
    })
}

/// The relays `--discovery` and `--no-relay` imply without `--relay-mode`.
fn implied_selection(args: &DoctorArgs) -> (&'static str, relay::RelaySelection) {
    let (_, engine) = args.discovery.into_modes();
    let engine = if args.no_relay {
        mneme_sync::RelayPreference::Disabled
    } else {
        engine
    };
    let (mode, status) = match engine {
        mneme_sync::RelayPreference::Default => {
            ("default-public", relay::SelectionStatus::PublicDefault)
        }
        mneme_sync::RelayPreference::Disabled | mneme_sync::RelayPreference::Custom(_) => {
            ("disabled", relay::SelectionStatus::Disabled)
        }
    };
    (mode, relay::RelaySelection { engine, status })
}

fn selected_relay(selection: &relay::RelaySelection) -> Option<String> {
    match &selection.engine {
        mneme_sync::RelayPreference::Custom(url) => Some(url.to_string()),
        mneme_sync::RelayPreference::Default | mneme_sync::RelayPreference::Disabled => None,
    }
}

fn probe_json(probe: &relay::RelayProbe) -> serde_json::Value {
    match &probe.outcome {
        relay::ProbeOutcome::Reachable { rtt_micros } => serde_json::json!({
            "url": probe.url.to_string(),
            "probe": "tcp_connect",
            "status": "reachable",
            "rttMicros": rtt_micros,
        }),
        relay::ProbeOutcome::Unreachable { reason } => serde_json::json!({
            "url": probe.url.to_string(),
            "probe": "tcp_connect",
            "status": "unreachable",
            "reason": reason,
        }),
    }
}

struct PeerReport {
    json: serde_json::Value,
    dialed: bool,
}

async fn peer_report(
    args: &DoctorArgs,
    paths: &mneme_sync::SyncPaths,
    key: Option<iroh::SecretKey>,
    selection: &relay::RelaySelection,
    timeout: std::time::Duration,
) -> Result<PeerReport, crate::CliError> {
    let Some(peer_text) = args.peer.as_deref() else {
        let local_only = selection.engine == mneme_sync::RelayPreference::Disabled
            && args.discovery != super::DiscoveryArg::MdnsDht;
        let status = if local_only {
            "offline_local_only"
        } else {
            "not_probed"
        };
        return Ok(PeerReport {
            json: serde_json::json!({ "status": status }),
            dialed: false,
        });
    };
    let peer = mneme_sync::parse_endpoint_id(peer_text).map_err(super::sync_error)?;
    let addrs = super::parse_sync_peer_addrs(peer, &args.peer_addrs)?;
    let admission = admission_json(args, paths, peer)?;
    let key = match key {
        Some(key) => key,
        None => mneme_sync::generate_secret_key().map_err(super::sync_error)?,
    };
    let dial = dial_peer(key, peer, addrs, selection, timeout).await;
    let mut json = serde_json::json!({
        "peer": peer.to_string(),
        "status": dial.status,
        "admission": admission,
    });
    if let Some(rtt) = dial.rtt_micros {
        json["rttMicros"] = serde_json::json!(rtt);
        json["rttMillis"] = serde_json::json!(rtt / 1_000);
    }
    if let Some(reason) = dial.reason {
        json["reason"] = serde_json::json!(reason);
    }
    Ok(PeerReport { json, dialed: true })
}

fn admission_json(
    args: &DoctorArgs,
    paths: &mneme_sync::SyncPaths,
    peer: iroh::EndpointId,
) -> Result<serde_json::Value, crate::CliError> {
    let allowlist =
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(super::sync_error)?;
    let relay_policy = args
        .admission_policy
        .as_deref()
        .map(relay::KeyAdmissionPolicy::load)
        .transpose()
        .map_err(crate::CliError::Message)?;
    let relay_json = relay_policy.map(|policy| {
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
}

/// Open one QUIC connection to the peer's sync ALPN over the selected relay
/// and the explicit addresses only (no mDNS or DHT lookup), note which path
/// carries it, and close it. The peer may refuse the stream afterwards; the
/// path is known once the handshake completes.
async fn dial_peer(
    key: iroh::SecretKey,
    peer: iroh::EndpointId,
    addrs: Vec<std::net::SocketAddr>,
    selection: &relay::RelaySelection,
    timeout: std::time::Duration,
) -> Dial {
    let (relay_mode, relay_url) = match &selection.engine {
        mneme_sync::RelayPreference::Disabled => (iroh::RelayMode::Disabled, None),
        mneme_sync::RelayPreference::Default => (iroh::RelayMode::Default, None),
        mneme_sync::RelayPreference::Custom(url) => (
            iroh::RelayMode::Custom(url.clone().into()),
            Some(url.clone()),
        ),
    };
    let bound = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(key)
        .relay_mode(relay_mode)
        .bind()
        .await;
    let endpoint = match bound {
        Ok(endpoint) => endpoint,
        Err(error) => return failed(format!("bind: {error}")),
    };
    let mut target = iroh::EndpointAddr::new(peer);
    for addr in addrs {
        target = target.with_ip_addr(addr);
    }
    if let Some(url) = relay_url {
        target = target.with_relay_url(url);
    }
    let started = crate::clock::monotonic_now();
    let connected = tokio::time::timeout(
        timeout,
        endpoint.connect(target, mneme_sync::SYNC_CONTROL_ALPN),
    )
    .await;
    let dial = match connected {
        Ok(Ok(connection)) => connected_dial(
            &connection,
            crate::clock::monotonic_now().saturating_duration_since(started),
        ),
        Ok(Err(error)) => failed(format!("connect: {error}")),
        Err(_) => failed("timed out".to_owned()),
    };
    endpoint.close().await;
    dial
}

fn connected_dial(connection: &iroh::endpoint::Connection, handshake: std::time::Duration) -> Dial {
    let paths = connection.paths();
    let selected = paths.iter().find(|path| path.is_selected());
    let (status, rtt) = match selected {
        Some(path) if path.is_relay() => ("relayed", path.rtt()),
        Some(path) => ("direct", path.rtt()),
        None => ("connected", handshake),
    };
    let dial = Dial {
        status,
        rtt_micros: Some(relay::micros(rtt)),
        reason: None,
    };
    connection.close(iroh::endpoint::VarInt::from_u32(0), b"doctor");
    dial
}

fn failed(reason: String) -> Dial {
    Dial {
        status: "unreachable",
        rtt_micros: None,
        reason: Some(reason),
    }
}

/// One `key: value` line per reported field, nested fields dotted.
fn print_text(report: &serde_json::Value) -> Result<(), crate::CliError> {
    use std::io::Write as _;

    let mut lines = Vec::new();
    flatten("", report, &mut lines);
    let mut out = std::io::stdout().lock();
    for line in lines {
        writeln!(out, "{line}")
            .map_err(|error| crate::CliError::Message(format!("write report: {error}")))?;
    }
    Ok(())
}

fn flatten(prefix: &str, value: &serde_json::Value, lines: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                let name = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&name, child, lines);
            }
        }
        serde_json::Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                flatten(&format!("{prefix}[{index}]"), child, lines);
            }
        }
        serde_json::Value::String(text) => lines.push(format!("{prefix}: {text}")),
        serde_json::Value::Null => lines.push(format!("{prefix}: -")),
        serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            lines.push(format!("{prefix}: {value}"));
        }
    }
}
