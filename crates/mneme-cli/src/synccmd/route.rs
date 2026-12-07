//! The transport `sync serve`, `sync pull` and `sync doctor` share: which
//! discovery runs, which relay the endpoint uses, and which addresses a peer
//! route may carry. All three build it here, so the doctor diagnoses the
//! route sync takes.
//!
//! Under `--relay-mode private-only` every way a relay URL can reach Iroh is
//! closed to anything but the private list, and every refusal happens before
//! any network use: mDNS and the DHT, which would carry a peer's own relay
//! URL, are refused; `--bootstrap` is refused because the gossip topic, whose
//! peer data also carries relay URLs, is not joined; and a `--peer-relay` must
//! name a listed private relay and is forwarded as that listed URL. After the
//! relay probes, a `--peer-relay` whose relay failed them is left out of the
//! route, and the endpoint gets a relay only if one passed.
//!
//! With the pinned engine (`mneme-core@50aa72f`), an allowed relay URL still
//! reaches Iroh through `RelayUrl::into()` (`mneme-sync/src/protocol.rs:49–54`),
//! which enables Iroh's auxiliary QUIC address discovery (UDP 7842) and
//! captive-portal (`http://<relay-host>/generate_204`) probes against the
//! configured relay host. Removing those at endpoint construction is tracked
//! in Wave 3 `mneme-core`.

/// One command's resolved transport.
pub(crate) struct TransportPlan {
    pub(crate) discovery: super::DiscoveryArg,
    /// The relay mode as reported: a `--relay-mode` name, or what the
    /// discovery mode implies (`default-public` or `disabled`).
    pub(crate) mode: &'static str,
    pub(crate) preference: Option<super::relay::RelayPreference>,
    pub(crate) probes: Vec<super::relay::RelayProbe>,
    pub(crate) selection: super::relay::RelaySelection,
    pub(crate) peer_relays: Vec<iroh::RelayUrl>,
    /// `--peer-relay` URLs left out of the route because, under
    /// private-only, the relay they name failed its probes.
    pub(crate) blocked_peer_relays: Vec<iroh::RelayUrl>,
}

/// What a command asked for.
pub(crate) struct TransportRequest<'a> {
    pub(crate) discovery: Option<super::DiscoveryArg>,
    pub(crate) no_relay: bool,
    pub(crate) relay: &'a super::relay::RelayArgs,
    pub(crate) peer_relays: &'a [String],
    /// Gossip bootstrap peers (`sync serve --bootstrap`).
    pub(crate) bootstrap: &'a [iroh::EndpointId],
    pub(crate) probe_timeout: std::time::Duration,
}

impl TransportPlan {
    /// Validate `request` without touching the network, then probe every
    /// listed private relay. Doctor, serve and pull probe alike, so one
    /// private URL selects the same way in all three.
    pub(crate) async fn resolve(request: TransportRequest<'_>) -> Result<Self, String> {
        let preference = super::relay::RelayPreference::from_args(request.relay)?;
        let discovery = resolve_discovery(request.discovery, preference.as_ref())?;
        check_bootstrap(preference.as_ref(), request.bootstrap)?;
        let (mode, implied) = implied_selection(discovery, request.no_relay);
        let peer_relays = preference
            .as_ref()
            .unwrap_or(&super::relay::RelayPreference::DefaultPublic)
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
                blocked_peer_relays: Vec::new(),
            });
        };
        let probes =
            super::relay::probe_relays(preference.relay_urls(), request.probe_timeout).await;
        let (peer_relays, blocked_peer_relays) =
            usable_peer_relays(&preference, &probes, peer_relays);
        Ok(Self {
            discovery,
            mode: preference.name(),
            selection: preference.select(&probes),
            preference: Some(preference),
            probes,
            peer_relays,
            blocked_peer_relays,
        })
    }

    /// Whether only the listed private relays may ever be contacted.
    pub(crate) fn is_private_only(&self) -> bool {
        self.preference
            .as_ref()
            .is_some_and(super::relay::RelayPreference::is_private_only)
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
}

/// Refuse gossip bootstrap peers under private-only, where the gossip topic
/// is not joined. Checked while planning, before any relay is probed.
fn check_bootstrap(
    preference: Option<&super::relay::RelayPreference>,
    bootstrap: &[iroh::EndpointId],
) -> Result<(), String> {
    let is_private_only = preference.is_some_and(super::relay::RelayPreference::is_private_only);
    if is_private_only && !bootstrap.is_empty() {
        return Err(
            "--relay-mode private-only does not join the gossip topic, whose peer \
             data can name relays outside the private list; drop --bootstrap"
                .to_owned(),
        );
    }
    Ok(())
}

/// Under private-only, the `--peer-relay` URLs whose relay passed its
/// probes and those left out, so no route sends traffic to a relay that
/// failed; under any other preference, all of them.
fn usable_peer_relays(
    preference: &super::relay::RelayPreference,
    probes: &[super::relay::RelayProbe],
    peer_relays: Vec<iroh::RelayUrl>,
) -> (Vec<iroh::RelayUrl>, Vec<iroh::RelayUrl>) {
    if !preference.is_private_only() {
        return (peer_relays, Vec::new());
    }
    peer_relays.into_iter().partition(|url| {
        probes
            .iter()
            .filter(|probe| probe.is_usable())
            .any(|probe| probe.url == *url)
    })
}

/// The discovery mode to run. Private-only runs no ambient discovery: it
/// defaults to `offline` and refuses `mdns` and `mdns-dht`, because both
/// hand Iroh the peer's own relay URL, which may be a public relay.
fn resolve_discovery(
    requested: Option<super::DiscoveryArg>,
    preference: Option<&super::relay::RelayPreference>,
) -> Result<super::DiscoveryArg, String> {
    let private_only = preference.is_some_and(super::relay::RelayPreference::is_private_only);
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
) -> (&'static str, super::relay::RelaySelection) {
    let (_, engine) = discovery.into_modes();
    let engine = if no_relay {
        mneme_sync::RelayPreference::Disabled
    } else {
        engine
    };
    let (mode, status) = match engine {
        mneme_sync::RelayPreference::Default => (
            "default-public",
            super::relay::SelectionStatus::PublicDefault,
        ),
        mneme_sync::RelayPreference::Disabled | mneme_sync::RelayPreference::Custom(_) => {
            ("disabled", super::relay::SelectionStatus::Disabled)
        }
    };
    (mode, super::relay::RelaySelection { engine, status })
}
