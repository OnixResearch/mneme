//! Fail-closed Iroh endpoint confinement (`Disabled` / `PrivateOnly`) and
//! endpoint ticket codec for `mnemed`.
//!
//! Mirrors `mneme-sync`'s `RelayPreference::PrivateOnly` confinement:
//! - uses `iroh::endpoint::presets::Minimal` (no n0 DNS, no ambient relays);
//! - disables QUIC address discovery (`quic: None` via `PrivateRelayAllowlist::relay_map()`),
//!   captive-portal checks, and gateway port mapping;
//! - disables public DNS fallback resolvers (Cloudflare, Google, Quad9);
//! - refuses ambient discovery (`MdnsOnly` / `MdnsAndDht`) under `PrivateOnly`;
//! - installs a fail-closed `EndpointHooks` dial policy rejecting any target
//!   carrying an unallowlisted relay URL (or any relay URL under `Disabled`).

use std::str::FromStr as _;

/// Prefix on serialized endpoint tickets.
const TICKET_PREFIX: &str = "mneme-iroh-v1:";

/// Largest encoded ticket payload accepted.
const MAX_TICKET_BYTES: usize = 8 * 1024;

/// Maximum direct socket addresses carried by one ticket.
const MAX_TICKET_ADDRS: usize = 32;

/// Maximum relay URLs carried by one ticket.
const MAX_TICKET_RELAYS: usize = 16;

/// Public Iroh n0 relay domain refused under `--iroh-relay-mode private-only`.
const PUBLIC_N0_RELAY_SUFFIX: &str = "n0.iroh.link";

/// Relay mode flag for `mneme daemon serve --iroh` and `mneme daemon iroh`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum RelayModeArg {
    /// Disable relays completely (direct UDP / loopback only; fail-closed default).
    #[default]
    Disabled,
    /// Confine relay traffic strictly to explicit `--iroh-relay-url` private relays.
    PrivateOnly,
    /// Use Iroh's default relay servers.
    Default,
}

/// Validate CLI relay options into a [`mneme_sync::RelayPreference`].
pub(super) fn build_relay_preference(
    mode: RelayModeArg,
    relay_urls: &[String],
) -> Result<mneme_sync::RelayPreference, super::super::DaemonError> {
    match mode {
        RelayModeArg::Disabled => {
            if !relay_urls.is_empty() {
                return Err(super::super::DaemonError::new(
                    "--iroh-relay-url cannot be used with --iroh-relay-mode disabled",
                ));
            }
            Ok(mneme_sync::RelayPreference::Disabled)
        }
        RelayModeArg::Default => {
            if !relay_urls.is_empty() {
                return Err(super::super::DaemonError::new(
                    "--iroh-relay-url requires --iroh-relay-mode private-only",
                ));
            }
            Ok(mneme_sync::RelayPreference::Default)
        }
        RelayModeArg::PrivateOnly => {
            if relay_urls.is_empty() {
                return Err(super::super::DaemonError::new(
                    "--iroh-relay-mode private-only requires at least one --iroh-relay-url",
                ));
            }
            let mut parsed = Vec::with_capacity(relay_urls.len());
            for (index, raw) in relay_urls.iter().enumerate() {
                let url = iroh::RelayUrl::from_str(raw.trim()).map_err(|_| {
                    super::super::DaemonError::new(format!(
                        "--iroh-relay-url #{index} is not a valid relay URL"
                    ))
                })?;
                if is_public_n0_relay(&url) {
                    return Err(super::super::DaemonError::new(format!(
                        "--iroh-relay-url #{index} names a public n0 relay, refused under private-only"
                    )));
                }
                parsed.push(url);
            }
            let allowlist = mneme_sync::PrivateRelayAllowlist::new(parsed).map_err(|error| {
                super::super::DaemonError::new(format!("private relay allowlist: {error}"))
            })?;
            Ok(mneme_sync::RelayPreference::PrivateOnly(allowlist))
        }
    }
}

/// Whether `url` names one of Iroh's public `n0.iroh.link` relay servers.
pub(super) fn is_public_n0_relay(url: &iroh::RelayUrl) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    host.eq_ignore_ascii_case(PUBLIC_N0_RELAY_SUFFIX)
        || host
            .to_ascii_lowercase()
            .ends_with(&format!(".{PUBLIC_N0_RELAY_SUFFIX}"))
}

/// Bind an `iroh::Endpoint` confined to `relay` and `discovery`, using only
/// `memory_lookup` for explicit peer addresses.
pub(super) async fn bind_confined_endpoint(
    secret_key: iroh::SecretKey,
    discovery: mneme_sync::DiscoveryMode,
    relay: &mneme_sync::RelayPreference,
    bind_addrs: &[std::net::SocketAddr],
    memory_lookup: &iroh::address_lookup::memory::MemoryLookup,
) -> Result<iroh::Endpoint, super::super::DaemonError> {
    if relay.private_allowlist().is_some()
        && discovery != mneme_sync::DiscoveryMode::OfflineLoopback
    {
        return Err(super::super::DaemonError::new(format!(
            "private-only relays refuse ambient {discovery:?} discovery"
        )));
    }
    let mut builder = iroh::Endpoint::builder(iroh::endpoint::presets::Minimal)
        .secret_key(secret_key)
        .address_lookup(memory_lookup.clone());

    match relay {
        mneme_sync::RelayPreference::Disabled => {
            builder = builder
                .relay_mode(iroh::RelayMode::Disabled)
                .net_report_config(iroh::NetReportConfig::minimal())
                .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
                .dns_resolver(private_dns_resolver())
                .hooks(NoRelayDialPolicy);
        }
        mneme_sync::RelayPreference::PrivateOnly(allowlist) => {
            let mut net_report = iroh::NetReportConfig::minimal();
            net_report.https_probes = true;
            builder = builder
                .relay_mode(iroh::RelayMode::Custom(allowlist.relay_map()))
                .net_report_config(net_report)
                .portmapper_config(iroh::endpoint::PortmapperConfig::Disabled)
                .dns_resolver(private_dns_resolver())
                .hooks(PrivateRelayDialPolicy {
                    allowlist: allowlist.clone(),
                });
        }
        mneme_sync::RelayPreference::Custom(url) => {
            builder = builder.relay_mode(iroh::RelayMode::Custom(url.clone().into()));
        }
        mneme_sync::RelayPreference::Default => {
            builder = builder.relay_mode(iroh::RelayMode::Default);
        }
    }

    for addr in bind_addrs {
        builder = builder.bind_addr(*addr).map_err(|error| {
            super::super::DaemonError::new(format!("invalid --iroh-bind {addr}: {error}"))
        })?;
    }

    let endpoint = builder.bind().await.map_err(|error| {
        super::super::DaemonError::new(format!("bind Iroh QUIC endpoint: {error}"))
    })?;

    if matches!(
        relay,
        mneme_sync::RelayPreference::Disabled | mneme_sync::RelayPreference::PrivateOnly(_)
    ) {
        confine_lookup(&endpoint, memory_lookup)?;
    }

    Ok(endpoint)
}

/// System-only DNS resolver without Cloudflare/Google/Quad9 fallback tiers.
fn private_dns_resolver() -> iroh::dns::DnsResolver {
    iroh::dns::DnsResolver::builder()
        .with_system_defaults()
        .disable_fallback()
        .build()
}

/// Ensure the endpoint's address-lookup registry holds strictly `memory_lookup`.
fn confine_lookup(
    endpoint: &iroh::Endpoint,
    memory_lookup: &iroh::address_lookup::memory::MemoryLookup,
) -> Result<(), super::super::DaemonError> {
    let services = endpoint.address_lookup().map_err(|error| {
        super::super::DaemonError::new(format!("endpoint address lookup: {error}"))
    })?;
    services.clear();
    services.add(memory_lookup.clone());
    if services.len() != 1 {
        return Err(super::super::DaemonError::new(format!(
            "confined address lookup holds {} services, expected 1",
            services.len()
        )));
    }
    Ok(())
}

/// Rejects every dial carrying any relay URL when relays are disabled.
#[derive(Debug)]
struct NoRelayDialPolicy;

impl iroh::endpoint::EndpointHooks for NoRelayDialPolicy {
    async fn before_connect(
        &self,
        remote: &iroh::EndpointAddr,
        _alpn: &[u8],
    ) -> iroh::endpoint::BeforeConnectOutcome {
        if remote.relay_urls().next().is_some() {
            return iroh::endpoint::BeforeConnectOutcome::Reject;
        }
        iroh::endpoint::BeforeConnectOutcome::Accept
    }
}

/// Rejects every dial carrying a relay URL not on `allowlist`.
#[derive(Debug)]
struct PrivateRelayDialPolicy {
    allowlist: mneme_sync::PrivateRelayAllowlist,
}

impl iroh::endpoint::EndpointHooks for PrivateRelayDialPolicy {
    async fn before_connect(
        &self,
        remote: &iroh::EndpointAddr,
        _alpn: &[u8],
    ) -> iroh::endpoint::BeforeConnectOutcome {
        if !self.allowlist.permits_endpoint_addr(remote) {
            return iroh::endpoint::BeforeConnectOutcome::Reject;
        }
        iroh::endpoint::BeforeConnectOutcome::Accept
    }
}

/// Self-contained addressing ticket for connecting to a remote `mnemed` over
/// Iroh QUIC. Carries network hints only, never trust or capability authority.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Ticket {
    pub(super) endpoint_id: String,
    pub(super) alpn: String,
    #[serde(default)]
    pub(super) addrs: Vec<String>,
    #[serde(default)]
    pub(super) relay_urls: Vec<String>,
}

impl Ticket {
    /// Build a ticket from a bound endpoint address and ALPN.
    pub(super) fn from_addr(addr: &iroh::EndpointAddr, alpn: &str) -> Self {
        let addrs = addr
            .ip_addrs()
            .take(MAX_TICKET_ADDRS)
            .map(ToString::to_string)
            .collect();
        let relay_urls = addr
            .relay_urls()
            .take(MAX_TICKET_RELAYS)
            .map(ToString::to_string)
            .collect();
        Self {
            endpoint_id: addr.id.to_string(),
            alpn: alpn.to_owned(),
            addrs,
            relay_urls,
        }
    }

    /// Encode this ticket as `mneme-iroh-v1:<base64url(json)>`.
    pub(super) fn encode(&self) -> Result<String, super::super::DaemonError> {
        let bytes = serde_json::to_vec(self)
            .map_err(|error| super::super::DaemonError::new(format!("encode ticket: {error}")))?;
        if bytes.len() > MAX_TICKET_BYTES {
            return Err(super::super::DaemonError::new(
                "encoded ticket exceeds maximum size",
            ));
        }
        Ok(format!(
            "{TICKET_PREFIX}{}",
            super::auth::base64url_encode(&bytes)
        ))
    }

    /// Decode and validate a ticket string into an [`iroh::EndpointAddr`].
    pub(super) fn decode_addr(
        text: &str,
        expected_alpn: &str,
    ) -> Result<iroh::EndpointAddr, super::super::DaemonError> {
        let payload = text.trim().strip_prefix(TICKET_PREFIX).ok_or_else(|| {
            super::super::DaemonError::new(format!("ticket must begin with '{TICKET_PREFIX}'"))
        })?;
        let bytes = super::auth::base64url_decode(payload, MAX_TICKET_BYTES).map_err(|reason| {
            super::super::DaemonError::new(format!("malformed ticket: {reason}"))
        })?;
        let json_text = std::str::from_utf8(&bytes)
            .map_err(|_| super::super::DaemonError::new("ticket is not valid UTF-8"))?;
        let unique = super::super::protocol::parse_unique(json_text).map_err(|error| {
            super::super::DaemonError::new(format!("malformed ticket JSON: {error}"))
        })?;
        let ticket: Self = serde_json::from_value(unique).map_err(|error| {
            super::super::DaemonError::new(format!("invalid ticket document: {error}"))
        })?;
        if ticket.alpn != expected_alpn {
            return Err(super::super::DaemonError::new(format!(
                "ticket ALPN '{}' does not match expected '{expected_alpn}'",
                ticket.alpn
            )));
        }
        if ticket.addrs.len() > MAX_TICKET_ADDRS || ticket.relay_urls.len() > MAX_TICKET_RELAYS {
            return Err(super::super::DaemonError::new(
                "ticket exceeds address limits",
            ));
        }
        let peer = mneme_sync::parse_endpoint_id(&ticket.endpoint_id).map_err(|error| {
            super::super::DaemonError::new(format!("ticket endpointId: {error}"))
        })?;
        let mut addr = iroh::EndpointAddr::new(peer);
        for raw_ip in &ticket.addrs {
            let sock = raw_ip.parse::<std::net::SocketAddr>().map_err(|error| {
                super::super::DaemonError::new(format!("ticket address '{raw_ip}': {error}"))
            })?;
            addr = addr.with_ip_addr(sock);
        }
        for raw_relay in &ticket.relay_urls {
            let relay = iroh::RelayUrl::from_str(raw_relay).map_err(|_| {
                super::super::DaemonError::new("ticket carries an invalid relay URL")
            })?;
            addr = addr.with_relay_url(relay);
        }
        Ok(addr)
    }
}
