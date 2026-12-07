//! The transport `sync serve`, `sync pull` and `sync doctor` share: which
//! discovery runs, which relay the endpoint uses, and which addresses a peer
//! route may carry. All three build it here, so the doctor diagnoses the
//! route sync takes.
//!
//! Under `--relay-mode private-only` every way a relay URL can reach Iroh is
//! closed to anything but the private list before any network use: mDNS and
//! the DHT, which would carry a peer's own relay URL, are refused; a
//! `--peer-relay` must name a listed private relay; and the gossip topic,
//! whose peer data also carries relay URLs, is not joined.

use super::relay;

/// One command's resolved transport.
pub(crate) struct TransportPlan {
    pub(crate) discovery: super::DiscoveryArg,
    /// The relay mode as reported: a `--relay-mode` name, or what the
    /// discovery mode implies (`default-public` or `disabled`).
    pub(crate) mode: &'static str,
    pub(crate) preference: Option<relay::RelayPreference>,
    pub(crate) probes: Vec<relay::RelayProbe>,
    pub(crate) selection: relay::RelaySelection,
    pub(crate) peer_relays: Vec<iroh::RelayUrl>,
}

/// What a command asked for.
pub(crate) struct TransportRequest<'a> {
    pub(crate) discovery: Option<super::DiscoveryArg>,
    pub(crate) no_relay: bool,
    pub(crate) relay: &'a relay::RelayArgs,
    pub(crate) peer_relays: &'a [String],
    /// Probe every listed private relay even when the choice does not
    /// depend on it (the doctor reports each one).
    pub(crate) probe_all: bool,
    pub(crate) probe_timeout: std::time::Duration,
}

impl TransportPlan {
    /// Validate `request` without touching the network, then probe the
    /// private relays the choice depends on.
    pub(crate) async fn resolve(request: TransportRequest<'_>) -> Result<Self, String> {
        let preference = relay::RelayPreference::from_args(request.relay)?;
        let discovery = resolve_discovery(request.discovery, preference.as_ref())?;
        let (mode, implied) = implied_selection(discovery, request.no_relay);
        let peer_relays = preference
            .as_ref()
            .unwrap_or(&relay::RelayPreference::DefaultPublic)
            .peer_relays(request.peer_relays)?;
        let relays_off =
            preference.is_none() && implied.engine == mneme_sync::RelayPreference::Disabled;
        if relays_off && !peer_relays.is_empty() {
            return Err(
                "--peer-relay needs relays: this discovery mode or --no-relay disables them"
                    .to_owned(),
            );
        }
        let Some(preference) = preference else {
            return Ok(Self {
                discovery,
                mode,
                preference: None,
                probes: Vec::new(),
                selection: implied,
                peer_relays,
            });
        };
        let probes = if request.probe_all || preference.needs_probe() {
            relay::probe_relays(preference.relay_urls(), request.probe_timeout).await
        } else {
            Vec::new()
        };
        Ok(Self {
            discovery,
            mode: preference.name(),
            selection: preference.select(&probes),
            preference: Some(preference),
            probes,
            peer_relays,
        })
    }

    /// Whether only the listed private relays may ever be contacted.
    pub(crate) fn is_private_only(&self) -> bool {
        self.preference
            .as_ref()
            .is_some_and(relay::RelayPreference::is_private_only)
    }

    /// The engine discovery and relay settings.
    pub(crate) fn engine_modes(&self) -> (mneme_sync::DiscoveryMode, mneme_sync::RelayPreference) {
        (self.discovery.into_modes().0, self.selection.engine.clone())
    }

    /// The explicit route to `peer`: its socket addresses and the validated
    /// `--peer-relay` URLs, or `None` when neither was given and the peer is
    /// found only through discovery.
    pub(crate) fn peer_route(
        &self,
        peer: iroh::EndpointId,
        addrs: &[std::net::SocketAddr],
    ) -> Option<iroh::EndpointAddr> {
        if addrs.is_empty() && self.peer_relays.is_empty() {
            return None;
        }
        let mut route = iroh::EndpointAddr::new(peer);
        for addr in addrs {
            route = route.with_ip_addr(*addr);
        }
        for url in &self.peer_relays {
            route = route.with_relay_url(url.clone());
        }
        Some(route)
    }

    /// Refuse gossip bootstrap peers under private-only, where the gossip
    /// topic is not joined.
    pub(crate) fn check_bootstrap(&self, bootstrap: &[iroh::EndpointId]) -> Result<(), String> {
        if self.is_private_only() && !bootstrap.is_empty() {
            return Err(
                "--relay-mode private-only does not join the gossip topic, whose peer \
                 data can name relays outside the private list; drop --bootstrap"
                    .to_owned(),
            );
        }
        Ok(())
    }
}

/// The discovery mode to run. Private-only runs no ambient discovery: it
/// defaults to `offline` and refuses `mdns` and `mdns-dht`, because both
/// hand Iroh the peer's own relay URL, which may be a public relay.
fn resolve_discovery(
    requested: Option<super::DiscoveryArg>,
    preference: Option<&relay::RelayPreference>,
) -> Result<super::DiscoveryArg, String> {
    let private_only = preference.is_some_and(relay::RelayPreference::is_private_only);
    match (requested, private_only) {
        (None, true) | (Some(super::DiscoveryArg::Offline), _) => Ok(super::DiscoveryArg::Offline),
        (Some(ambient), true) => Err(format!(
            "--relay-mode private-only refuses --discovery {}: ambient mDNS/DHT discovery can \
             name a relay outside the private list; use --discovery offline with --peer-addr \
             or --peer-relay",
            discovery_name(ambient)
        )),
        (Some(requested), false) => Ok(requested),
        (None, false) => Ok(super::DiscoveryArg::Mdns),
    }
}

/// The name `--discovery` spells.
pub(crate) fn discovery_name(discovery: super::DiscoveryArg) -> &'static str {
    match discovery {
        super::DiscoveryArg::Mdns => "mdns",
        super::DiscoveryArg::MdnsDht => "mdns-dht",
        super::DiscoveryArg::Offline => "offline",
    }
}

/// The relays a discovery mode and `--no-relay` imply without `--relay-mode`.
fn implied_selection(
    discovery: super::DiscoveryArg,
    no_relay: bool,
) -> (&'static str, relay::RelaySelection) {
    let (_, engine) = discovery.into_modes();
    let engine = if no_relay {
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
