//! Canonical, secret-free vault pairing tickets (`mneme sync ticket`).
//!
//! `mneme sync ticket mint` encodes public connection hints (`iroh::EndpointAddr`),
//! canonical `vault_id`, requested scopes, secret-free `PairingDiscoveryMode`,
//! relay preference, and issue timestamp into a canonical lowercase Base32
//! `mnemepair...` string (`iroh-tickets 1.0`).
//!
//! `mneme sync ticket inspect` decodes and validates a pairing ticket fail-closed
//! (strict canonical lowercase Base32, wire round-trip equality, safe URLs,
//! policy invariants, and optional `--expected-vault-id` vault matching).
//!
//! Secret keys (`iroh::SecretKey`, `namespace_key`, `topic_key`) and capability
//! tokens are never read into or emitted by a pairing ticket, and workspaces are
//! opened strictly read-only without reading note text.

/// Schema identifier for `mneme sync ticket` JSON output.
const TICKET_SCHEMA: &str = "mneme.sync.ticket.v1";

#[derive(clap::Subcommand)]
// Every parsed ticket subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Mint a canonical, secret-free `mnemepair...` vault pairing ticket.
    Mint(Box<MintArgs>),
    /// Decode, validate, and inspect a canonical `mnemepair...` vault pairing ticket.
    Inspect(InspectArgs),
}

#[derive(clap::Args)]
pub(crate) struct MintArgs {
    /// Workspace root directory (opened read-only; never reads note text).
    root: std::path::PathBuf,
    /// Scope(s) advertised in the pairing ticket (`class:local`).
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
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
    /// Direct socket address(es) (`<IP:PORT>`) to embed in the ticket's endpoint hints.
    #[arg(long = "addr", value_name = "IP:PORT")]
    addrs: Vec<std::net::SocketAddr>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Print structured JSON instead of the bare canonical `mnemepair...` ticket string.
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub(crate) struct InspectArgs {
    /// Canonical lowercase Base32 `mnemepair...` vault pairing ticket string.
    ticket: String,
    /// Fail closed unless the ticket's `vault_id` matches this expected vault ID.
    #[arg(long)]
    expected_vault_id: Option<String>,
    /// Print structured JSON instead of text.
    #[arg(long)]
    json: bool,
}

/// Decoded, vault-verified pairing ticket target for `sync ping` and `sync doctor`.
pub(super) struct ResolvedTicket {
    pub(super) ticket: mneme_sync::VaultPairingTicket,
    pub(super) peer: iroh::EndpointId,
    pub(super) addrs: Vec<std::net::SocketAddr>,
    pub(super) relay_urls: Vec<String>,
}

/// Transport flag defaults derived from a validated ticket when the caller did
/// not override `--discovery`, `--no-relay`, or `--relay-mode`.
pub(super) struct EffectiveTransport {
    pub(super) discovery: Option<super::DiscoveryArg>,
    pub(super) no_relay: bool,
    pub(super) relay: super::relay::Options,
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Mint(args) => run_mint(*args),
        Command::Inspect(args) => run_inspect(args),
    }
}

fn run_mint(args: MintArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = super::sync_paths(&args.root, args.state_dir.clone());
    let scopes = parse_ticket_scopes(&args.scopes)?;
    let (pairing_discovery, relay_pref, endpoint_relays) = resolve_mint_transport(&args)?;
    let vault_id = super::resolve_cli_vault_id(&args.root, &paths)?;
    let endpoint_id = load_existing_ticket_endpoint_id(&paths)?;
    let endpoint = build_endpoint_addr(endpoint_id, &args.addrs, &endpoint_relays);
    let issued_at = super::current_epoch_secs()?;

    let ticket = mneme_sync::VaultPairingTicket::new(
        endpoint,
        vault_id,
        scopes,
        pairing_discovery,
        relay_pref,
        issued_at,
    )
    .map_err(super::sync_error)?;
    let encoded = ticket.encode_checked().map_err(super::sync_error)?;

    if args.json {
        crate::print_json(&ticket_json(&ticket, &encoded))?;
    } else {
        crate::write_stdout(&format!("{encoded}\n"))?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_inspect(args: InspectArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let ticket = decode_ticket(&args.ticket, args.expected_vault_id.as_deref())?;
    let encoded = ticket.encode_checked().map_err(super::sync_error)?;
    let report = ticket_json(&ticket, &encoded);
    if args.json {
        crate::print_json(&report)?;
    } else {
        super::doctor::print_text(&report)?;
    }
    Ok(std::process::ExitCode::SUCCESS)
}

/// Decode a canonical pairing ticket string, enforcing `expected_vault_id` when given.
fn decode_ticket(
    raw: &str,
    expected_vault_id: Option<&str>,
) -> Result<mneme_sync::VaultPairingTicket, crate::CliError> {
    match expected_vault_id {
        Some(expected) => mneme_sync::VaultPairingTicket::decode_for_vault(raw, expected)
            .map_err(super::sync_error),
        None => raw
            .parse::<mneme_sync::VaultPairingTicket>()
            .map_err(|error| {
                crate::CliError::Message(format!("decode vault pairing ticket: {error}"))
            }),
    }
}

/// Decode a canonical pairing ticket string and enforce that its `vault_id`
/// matches the local workspace's `expected_vault_id`.
pub(super) fn decode_for_workspace(
    raw: &str,
    expected_vault_id: &str,
) -> Result<ResolvedTicket, crate::CliError> {
    let ticket = mneme_sync::VaultPairingTicket::decode_for_vault(raw, expected_vault_id)
        .map_err(super::sync_error)?;
    let peer = ticket.endpoint.id;
    let addrs = ticket.endpoint.ip_addrs().copied().collect();
    let relay_urls = ticket
        .endpoint
        .relay_urls()
        .map(ToString::to_string)
        .collect();
    Ok(ResolvedTicket {
        ticket,
        peer,
        addrs,
        relay_urls,
    })
}

/// Derive effective CLI transport flags from a validated ticket when the caller
/// omitted explicit `--discovery`, `--no-relay`, or `--relay-mode`.
///
/// Explicit CLI flags always win: `--relay-mode private-only`, `--no-relay`,
/// and any explicit no-relay `--discovery` (`offline`, `mdns`, `blinded-dht`,
/// `private-rendezvous`) prevent a ticket from enabling relays or triggering
/// outbound relay probes.
pub(super) fn effective_transport(
    ticket: &mneme_sync::VaultPairingTicket,
    cli_discovery: Option<super::DiscoveryArg>,
    cli_relay: &super::relay::Options,
    relay_flag: RelayOverride,
) -> EffectiveTransport {
    let discovery = cli_discovery.or(Some(discovery_default_from_ticket(&ticket.discovery)));
    let (no_relay, relay) = match relay_flag {
        RelayOverride::NoRelay => (true, cli_relay.clone()),
        RelayOverride::ExplicitMode => (false, cli_relay.clone()),
        RelayOverride::FromTicket => {
            let cli_disables_relays = cli_discovery
                .is_some_and(|mode| mode.implied_relay() == mneme_sync::RelayPreference::Disabled);
            if cli_disables_relays {
                (true, super::relay::Options::default())
            } else {
                relay_default_from_ticket(&ticket.relay)
            }
        }
    };
    EffectiveTransport {
        discovery,
        no_relay,
        relay,
    }
}

#[derive(Clone, Copy)]
// Whether the caller explicitly constrained relay behavior on the CLI.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum RelayOverride {
    NoRelay,
    ExplicitMode,
    FromTicket,
}

#[derive(Clone, Copy)]
// Whether `--no-relay` was passed on `ticket mint`.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum MintNoRelay {
    Disabled,
    Implied,
}

fn discovery_default_from_ticket(mode: &mneme_sync::PairingDiscoveryMode) -> super::DiscoveryArg {
    match mode {
        mneme_sync::PairingDiscoveryMode::OfflineLoopback
        | mneme_sync::PairingDiscoveryMode::BlindedDht { .. }
        | mneme_sync::PairingDiscoveryMode::PrivateRendezvous { .. } => {
            super::DiscoveryArg::Offline
        }
        mneme_sync::PairingDiscoveryMode::MdnsOnly => super::DiscoveryArg::Mdns,
        mneme_sync::PairingDiscoveryMode::MdnsAndDht => super::DiscoveryArg::MdnsDht,
    }
}

fn relay_default_from_ticket(relay: &mneme_sync::RelayPreference) -> (bool, super::relay::Options) {
    match relay {
        mneme_sync::RelayPreference::Disabled => (true, super::relay::Options::default()),
        mneme_sync::RelayPreference::Default => (
            false,
            super::relay::Options {
                relay_mode: Some(super::relay::ModeArg::DefaultPublic),
                relay_urls: Vec::new(),
            },
        ),
        mneme_sync::RelayPreference::Custom(url) => (
            false,
            super::relay::Options {
                relay_mode: Some(super::relay::ModeArg::PrivateOnly),
                relay_urls: vec![url.to_string()],
            },
        ),
        mneme_sync::RelayPreference::PrivateOnly(allowlist) => (
            false,
            super::relay::Options {
                relay_mode: Some(super::relay::ModeArg::PrivateOnly),
                relay_urls: allowlist.relay_urls().map(ToString::to_string).collect(),
            },
        ),
    }
}

/// Merge socket addresses from a ticket and explicit `--peer-addr` flags in order,
/// keeping each distinct address once.
pub(super) fn merge_peer_addrs(
    ticket_addrs: &[std::net::SocketAddr],
    explicit_addrs: &[std::net::SocketAddr],
) -> Vec<std::net::SocketAddr> {
    let mut merged = Vec::with_capacity(ticket_addrs.len().saturating_add(explicit_addrs.len()));
    for addr in ticket_addrs.iter().chain(explicit_addrs.iter()) {
        if !merged.contains(addr) {
            merged.push(*addr);
        }
    }
    merged
}

/// Merge relay URL strings from a ticket and explicit `--peer-relay` flags in order,
/// keeping each distinct string once.
pub(super) fn merge_peer_relays(
    ticket_relays: &[String],
    explicit_relays: &[String],
) -> Vec<String> {
    let mut merged = Vec::with_capacity(ticket_relays.len().saturating_add(explicit_relays.len()));
    for url in ticket_relays.iter().chain(explicit_relays.iter()) {
        if !merged.contains(url) {
            merged.push(url.clone());
        }
    }
    merged
}

/// Compact metadata embedded under `path.ticket` when `mneme sync doctor --ticket` runs.
pub(super) fn ticket_summary_json(ticket: &mneme_sync::VaultPairingTicket) -> serde_json::Value {
    serde_json::json!({
        "version": ticket.version,
        "vaultId": ticket.vault_id,
        "endpointId": ticket.endpoint.id.to_string(),
        "scopes": ticket.scopes.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "discovery": discovery_json(&ticket.discovery),
        "relay": relay_json(&ticket.relay),
        "issuedAtUnixSecs": ticket.issued_at_unix_secs,
    })
}

fn load_existing_ticket_endpoint_id(
    paths: &mneme_sync::SyncPaths,
) -> Result<iroh::EndpointId, crate::CliError> {
    let key_path = paths.identity_path();
    match super::load_existing_endpoint_id(&key_path)? {
        Some(existing) => Ok(existing),
        None => Err(crate::CliError::Message(format!(
            "device identity not initialized at {}; run `mneme sync identity` first",
            key_path.display()
        ))),
    }
}

fn parse_ticket_scopes(raw: &[String]) -> Result<Vec<mneme_core::ScopeId>, crate::CliError> {
    raw.iter().map(|text| crate::parse_scope_id(text)).collect()
}

fn build_endpoint_addr(
    endpoint_id: iroh::EndpointId,
    addrs: &[std::net::SocketAddr],
    relays: &[iroh::RelayUrl],
) -> iroh::EndpointAddr {
    let mut endpoint = iroh::EndpointAddr::new(endpoint_id);
    for addr in addrs {
        endpoint = endpoint.with_ip_addr(*addr);
    }
    for url in relays {
        endpoint = endpoint.with_relay_url(url.clone());
    }
    endpoint
}

fn resolve_mint_transport(
    args: &MintArgs,
) -> Result<
    (
        mneme_sync::PairingDiscoveryMode,
        mneme_sync::RelayPreference,
        Vec<iroh::RelayUrl>,
    ),
    crate::CliError,
> {
    let preference =
        super::relay::Preference::from_args(&args.relay).map_err(crate::CliError::Message)?;
    let discovery = super::route::resolve_discovery(args.discovery, preference.as_ref())
        .map_err(crate::CliError::Message)?;
    let no_relay = if args.no_relay {
        MintNoRelay::Disabled
    } else {
        MintNoRelay::Implied
    };
    let (relay_pref, endpoint_relays) =
        resolve_mint_relay(discovery, no_relay, preference.as_ref())?;
    let relay_constraint = match &relay_pref {
        mneme_sync::RelayPreference::Disabled => super::discovery::RelayConstraint::Disabled,
        mneme_sync::RelayPreference::Default
        | mneme_sync::RelayPreference::Custom(_)
        | mneme_sync::RelayPreference::PrivateOnly(_) => {
            super::discovery::RelayConstraint::Enabled(preference.as_ref())
        }
    };
    let pairing_discovery =
        build_pairing_discovery(discovery, &args.discovery_options, relay_constraint)?;
    Ok((pairing_discovery, relay_pref, endpoint_relays))
}

fn resolve_mint_relay(
    discovery: super::DiscoveryArg,
    no_relay: MintNoRelay,
    preference: Option<&super::relay::Preference>,
) -> Result<(mneme_sync::RelayPreference, Vec<iroh::RelayUrl>), crate::CliError> {
    match preference {
        None => {
            let pref = match no_relay {
                MintNoRelay::Disabled => mneme_sync::RelayPreference::Disabled,
                MintNoRelay::Implied => discovery.implied_relay(),
            };
            Ok((pref, Vec::new()))
        }
        Some(super::relay::Preference::DefaultPublic) => {
            Ok((mneme_sync::RelayPreference::Default, Vec::new()))
        }
        Some(super::relay::Preference::PrivatePreferred { relay_urls }) => {
            let first = relay_urls.first().cloned().ok_or_else(|| {
                crate::CliError::Message(
                    "--relay-mode private-preferred needs at least one --relay-url".to_owned(),
                )
            })?;
            Ok((
                mneme_sync::RelayPreference::Custom(first),
                relay_urls.clone(),
            ))
        }
        Some(super::relay::Preference::PrivateOnly { relay_urls }) => {
            let allowlist = mneme_sync::PrivateRelayAllowlist::new(relay_urls.clone())
                .map_err(super::sync_error)?;
            Ok((
                mneme_sync::RelayPreference::PrivateOnly(allowlist),
                relay_urls.clone(),
            ))
        }
    }
}

fn build_pairing_discovery(
    discovery: super::DiscoveryArg,
    options: &super::discovery::DiscoveryOptions,
    relay_constraint: super::discovery::RelayConstraint<'_>,
) -> Result<mneme_sync::PairingDiscoveryMode, crate::CliError> {
    if discovery == super::DiscoveryArg::BlindedDht && options.namespace_key_file.is_none() {
        if options.topic_key_file.is_some()
            || !options.rendezvous_peers.is_empty()
            || !options.rendezvous_addrs.is_empty()
            || !options.rendezvous_relays.is_empty()
            || options.rendezvous_ttl_secs.is_some()
        {
            return Err(crate::CliError::Message(
                "--topic-key-file, --rendezvous-peer, --rendezvous-addr, --rendezvous-relay, and \
                 --rendezvous-ttl-secs require --discovery private-rendezvous"
                    .to_owned(),
            ));
        }
        let mode = mneme_sync::PairingDiscoveryMode::BlindedDht {
            epoch_secs: options
                .blinded_epoch_secs
                .unwrap_or(mneme_sync::DEFAULT_BLINDED_EPOCH_SECS),
            announcement_ttl_secs: options
                .blinded_ttl_secs
                .unwrap_or(mneme_sync::DEFAULT_BLINDED_TTL_SECS),
            max_clock_skew_secs: mneme_sync::DEFAULT_BLINDED_CLOCK_SKEW_SECS,
            max_peers_per_query: mneme_sync::DEFAULT_BLINDED_MAX_PEERS_PER_QUERY,
        };
        mode.validate().map_err(super::sync_error)?;
        return Ok(mode);
    }
    let engine_discovery = super::discovery::build_mode(discovery, options, relay_constraint)
        .map_err(crate::CliError::Message)?;
    mneme_sync::PairingDiscoveryMode::from_discovery_mode(&engine_discovery)
        .map_err(super::sync_error)
}

fn ticket_json(ticket: &mneme_sync::VaultPairingTicket, encoded: &str) -> serde_json::Value {
    let addrs: Vec<String> = ticket
        .endpoint
        .ip_addrs()
        .map(ToString::to_string)
        .collect();
    let relay_urls: Vec<String> = ticket
        .endpoint
        .relay_urls()
        .map(ToString::to_string)
        .collect();
    let scopes: Vec<String> = ticket.scopes.iter().map(ToString::to_string).collect();
    serde_json::json!({
        "schema": TICKET_SCHEMA,
        "version": ticket.version,
        "ticket": encoded,
        "vaultId": ticket.vault_id,
        "endpointId": ticket.endpoint.id.to_string(),
        "addrs": addrs,
        "relayUrls": relay_urls,
        "scopes": scopes,
        "discovery": discovery_json(&ticket.discovery),
        "relay": relay_json(&ticket.relay),
        "issuedAtUnixSecs": ticket.issued_at_unix_secs,
    })
}

fn discovery_json(mode: &mneme_sync::PairingDiscoveryMode) -> serde_json::Value {
    match mode {
        mneme_sync::PairingDiscoveryMode::OfflineLoopback => serde_json::json!({
            "mode": "offline",
        }),
        mneme_sync::PairingDiscoveryMode::MdnsOnly => serde_json::json!({
            "mode": "mdns",
        }),
        mneme_sync::PairingDiscoveryMode::MdnsAndDht => serde_json::json!({
            "mode": "mdns-dht",
        }),
        mneme_sync::PairingDiscoveryMode::BlindedDht {
            epoch_secs,
            announcement_ttl_secs,
            max_clock_skew_secs,
            max_peers_per_query,
        } => serde_json::json!({
            "mode": "blinded-dht",
            "epochSecs": epoch_secs,
            "announcementTtlSecs": announcement_ttl_secs,
            "maxClockSkewSecs": max_clock_skew_secs,
            "maxPeersPerQuery": max_peers_per_query,
        }),
        mneme_sync::PairingDiscoveryMode::PrivateRendezvous {
            topic_tag,
            servers,
            announcement_ttl_secs,
            max_clock_skew_secs,
            max_peers_per_query,
            request_timeout_secs,
        } => serde_json::json!({
            "mode": "private-rendezvous",
            "topicTag": mneme_core::encode_hex_bytes(topic_tag),
            "servers": servers.iter().map(rendezvous_server_json).collect::<Vec<_>>(),
            "announcementTtlSecs": announcement_ttl_secs,
            "maxClockSkewSecs": max_clock_skew_secs,
            "maxPeersPerQuery": max_peers_per_query,
            "requestTimeoutSecs": request_timeout_secs,
        }),
    }
}

fn rendezvous_server_json(server: &iroh::EndpointAddr) -> serde_json::Value {
    serde_json::json!({
        "endpointId": server.id.to_string(),
        "addrs": server.ip_addrs().map(ToString::to_string).collect::<Vec<_>>(),
        "relayUrls": server.relay_urls().map(ToString::to_string).collect::<Vec<_>>(),
    })
}

fn relay_json(relay: &mneme_sync::RelayPreference) -> serde_json::Value {
    match relay {
        mneme_sync::RelayPreference::Disabled => serde_json::json!({
            "mode": "disabled",
            "relayUrls": [],
        }),
        mneme_sync::RelayPreference::Default => serde_json::json!({
            "mode": "default-public",
            "relayUrls": [],
        }),
        mneme_sync::RelayPreference::Custom(url) => serde_json::json!({
            "mode": "custom",
            "relayUrls": [url.to_string()],
        }),
        mneme_sync::RelayPreference::PrivateOnly(allowlist) => serde_json::json!({
            "mode": "private-only",
            "relayUrls": allowlist.relay_urls().map(ToString::to_string).collect::<Vec<_>>(),
        }),
    }
}

#[cfg(test)]
mod tests {
    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn custom_relay_ticket_maps_to_fail_closed_private_only() -> TestResult {
        let url: iroh::RelayUrl = "https://relay.example.internal/".parse()?;
        let (no_relay, options) =
            super::relay_default_from_ticket(&mneme_sync::RelayPreference::Custom(url.clone()));
        assert!(!no_relay);
        assert_eq!(
            options.relay_mode,
            Some(super::super::relay::ModeArg::PrivateOnly)
        );
        assert_eq!(options.relay_urls, vec![url.to_string()]);
        Ok(())
    }

    #[test]
    fn explicit_no_relay_discovery_prevents_ticket_from_enabling_relays() -> TestResult {
        let key = mneme_sync::generate_secret_key()?;
        let url: iroh::RelayUrl = "https://relay.example.internal/".parse()?;
        let allowlist = mneme_sync::PrivateRelayAllowlist::new([url.clone()])?;
        let endpoint = iroh::EndpointAddr::new(key.public()).with_relay_url(url);
        let scope = mneme_sync::parse_scope_id("project:cedar")?;
        let ticket = mneme_sync::VaultPairingTicket::new(
            endpoint,
            "vault-test",
            vec![scope],
            mneme_sync::PairingDiscoveryMode::OfflineLoopback,
            mneme_sync::RelayPreference::PrivateOnly(allowlist),
            1_700_000_000,
        )?;
        let cli_relay = super::super::relay::Options::default();
        for mode in [
            super::super::DiscoveryArg::Offline,
            super::super::DiscoveryArg::Mdns,
            super::super::DiscoveryArg::BlindedDht,
            super::super::DiscoveryArg::PrivateRendezvous,
        ] {
            let effective = super::effective_transport(
                &ticket,
                Some(mode),
                &cli_relay,
                super::RelayOverride::FromTicket,
            );
            assert_eq!(effective.discovery, Some(mode));
            assert!(effective.no_relay);
            assert!(effective.relay.relay_mode.is_none());
            assert!(effective.relay.relay_urls.is_empty());
        }
        Ok(())
    }
}
