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
//! relay probes, the endpoint is bound with the engine's
//! [`mneme_sync::RelayPreference::PrivateOnly`] allowlist of the relays that
//! passed them, a `--peer-relay` outside that allowlist is left out of the
//! route, and with no relay passing, relays are disabled. The engine
//! (`mneme-core@0819287`) enforces the same allowlist on its own: it runs no
//! QUIC address discovery or captive-portal check against a relay host,
//! strips unlisted relay URLs from registered peer addresses, and refuses a
//! connect whose target names an unlisted relay.

/// One command's resolved transport.
pub(crate) struct TransportPlan {
    pub(crate) discovery: super::DiscoveryArg,
    /// Validated engine discovery configuration (`BlindedDht`, `PrivateRendezvous`, etc.).
    pub(crate) engine_discovery: mneme_sync::DiscoveryMode,
    /// The relay mode as reported: a `--relay-mode` name, or what the
    /// discovery mode implies (`default-public` or `disabled`).
    pub(crate) mode: &'static str,
    pub(crate) preference: Option<super::relay::Preference>,
    pub(crate) probes: Vec<super::relay::Probe>,
    pub(crate) selection: super::relay::Selection,
    pub(crate) peer_relays: Vec<iroh::RelayUrl>,
    /// `--peer-relay` URLs left out of the route because, under
    /// private-only, the relay they name failed its probes and so is not on
    /// the engine's private relay allowlist.
    pub(crate) blocked_peer_relays: Vec<iroh::RelayUrl>,
    /// `--rendezvous-relay` URLs left out of private rendezvous server routes
    /// because, under private-only, the relay they name failed its probes.
    pub(crate) blocked_rendezvous_relays: Vec<iroh::RelayUrl>,
}

/// What a command asked for.
pub(crate) struct TransportRequest<'a> {
    pub(crate) discovery: Option<super::DiscoveryArg>,
    pub(crate) discovery_options: &'a super::discovery::DiscoveryOptions,
    pub(crate) no_relay: bool,
    pub(crate) relay: &'a super::relay::Options,
    pub(crate) peer_relays: &'a [String],
    /// Gossip bootstrap peers (`sync serve --bootstrap`).
    pub(crate) bootstrap: &'a [iroh::EndpointId],
    pub(crate) probe_timeout: std::time::Duration,
    /// Draws the nonce each relay transport probe sends as its
    /// `Sec-WebSocket-Key`: `getrandom::fill` in the shell.
    pub(crate) fill_nonce: fn(&mut [u8]) -> Result<(), getrandom::Error>,
}

impl TransportPlan {
    /// Validate `request` without touching the network, then probe every
    /// listed private relay. Doctor, serve and pull probe alike, so one
    /// private URL selects the same way in all three.
    pub(crate) async fn resolve(request: TransportRequest<'_>) -> Result<Self, String> {
        let preference = super::relay::Preference::from_args(request.relay)?;
        let discovery = resolve_discovery(request.discovery, preference.as_ref())?;
        check_bootstrap(preference.as_ref(), request.bootstrap)?;
        let (mode, implied) = implied_selection(discovery, request.no_relay);
        let is_relays_off =
            preference.is_none() && implied.engine == mneme_sync::RelayPreference::Disabled;
        let relay_constraint = if is_relays_off {
            super::discovery::RelayConstraint::Disabled
        } else {
            super::discovery::RelayConstraint::Enabled(preference.as_ref())
        };
        let mut engine_discovery =
            super::discovery::build_mode(discovery, request.discovery_options, relay_constraint)?;
        let peer_relays = preference
            .as_ref()
            .unwrap_or(&super::relay::Preference::DefaultPublic)
            .peer_relays(request.peer_relays)?;
        if is_relays_off && !peer_relays.is_empty() {
            return Err(
                "--peer-relay needs relays: this discovery mode or --no-relay disables them"
                    .to_owned(),
            );
        }
        let Some(preference) = preference else {
            return Ok(Self {
                discovery,
                engine_discovery,
                mode,
                preference: None,
                probes: Vec::new(),
                selection: implied,
                peer_relays,
                blocked_peer_relays: Vec::new(),
                blocked_rendezvous_relays: Vec::new(),
            });
        };
        let probes = super::relay::probe_relays(
            preference.relay_urls(),
            request.probe_timeout,
            request.fill_nonce,
        )
        .await;
        debug_assert_eq!(
            probes.len(),
            preference.relay_urls().len(),
            "every listed relay is probed"
        );
        let selection = preference.select(&probes)?;
        let peer_relay_count = peer_relays.len();
        let (peer_relays, blocked_peer_relays) =
            usable_peer_relays(&preference, &selection, peer_relays);
        debug_assert!(
            peer_relays.len() <= peer_relay_count,
            "blocking a peer relay never adds one"
        );
        let blocked_rendezvous_relays = super::discovery::finalize_private_rendezvous_relays(
            &mut engine_discovery,
            &preference,
            &selection,
        )?;
        Ok(Self {
            discovery,
            engine_discovery,
            mode: preference.name(),
            selection,
            preference: Some(preference),
            probes,
            peer_relays,
            blocked_peer_relays,
            blocked_rendezvous_relays,
        })
    }

    /// Whether only the listed private relays may ever be contacted.
    pub(crate) fn is_private_only(&self) -> bool {
        self.preference
            .as_ref()
            .is_some_and(super::relay::Preference::is_private_only)
    }

    /// The engine discovery and relay settings.
    pub(crate) fn engine_modes(&self) -> (mneme_sync::DiscoveryMode, mneme_sync::RelayPreference) {
        (self.engine_discovery.clone(), self.selection.engine.clone())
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
    preference: Option<&super::relay::Preference>,
    bootstrap: &[iroh::EndpointId],
) -> Result<(), String> {
    let is_private_only = preference.is_some_and(super::relay::Preference::is_private_only);
    if is_private_only && !bootstrap.is_empty() {
        return Err(
            "--relay-mode private-only does not join the gossip topic, whose peer \
             data can name relays outside the private list; drop --bootstrap"
                .to_owned(),
        );
    }
    Ok(())
}

/// Under private-only, the `--peer-relay` URLs on the engine's private relay
/// allowlist (the listed relays that passed their probes), each as the exact
/// configured URL, and those left out, so no route sends traffic to a relay
/// that failed and the engine never has to strip one; under any other
/// preference, all of them.
fn usable_peer_relays(
    preference: &super::relay::Preference,
    selection: &super::relay::Selection,
    peer_relays: Vec<iroh::RelayUrl>,
) -> (Vec<iroh::RelayUrl>, Vec<iroh::RelayUrl>) {
    if !preference.is_private_only() {
        return (peer_relays, Vec::new());
    }
    let Some(allowlist) = selection.engine.private_allowlist() else {
        return (Vec::new(), peer_relays);
    };
    let mut usable = Vec::with_capacity(peer_relays.len());
    let mut blocked = Vec::new();
    for url in peer_relays {
        match allowlist.configured_relay(&url) {
            Some(configured) => usable.push(configured.clone()),
            None => blocked.push(url),
        }
    }
    (usable, blocked)
}

/// The discovery mode to run. Private-only runs no ambient discovery: it
/// defaults to `offline` and refuses `mdns` and `mdns-dht`, because both
/// hand Iroh the peer's own relay URL, which may be a public relay.
/// `blinded-dht` and `private-rendezvous` confine Iroh's lookup registry and
/// are permitted under private-only.
pub(super) fn resolve_discovery(
    requested: Option<super::DiscoveryArg>,
    preference: Option<&super::relay::Preference>,
) -> Result<super::DiscoveryArg, String> {
    let is_private_only = preference.is_some_and(super::relay::Preference::is_private_only);
    match (requested, is_private_only) {
        (None, true) | (Some(super::DiscoveryArg::Offline), _) => Ok(super::DiscoveryArg::Offline),
        (Some(super::DiscoveryArg::BlindedDht), _) => Ok(super::DiscoveryArg::BlindedDht),
        (Some(super::DiscoveryArg::PrivateRendezvous), _) => {
            Ok(super::DiscoveryArg::PrivateRendezvous)
        }
        (Some(ambient), true) => Err(format!(
            "--relay-mode private-only refuses --discovery {}: ambient mDNS/DHT discovery can \
             name a relay outside the private list; use --discovery offline, blinded-dht, or \
             private-rendezvous",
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
        super::DiscoveryArg::BlindedDht => "blinded-dht",
        super::DiscoveryArg::PrivateRendezvous => "private-rendezvous",
    }
}

/// The relays a discovery mode and `--no-relay` imply without `--relay-mode`.
fn implied_selection(
    discovery: super::DiscoveryArg,
    no_relay: bool,
) -> (&'static str, super::relay::Selection) {
    let engine = if no_relay {
        mneme_sync::RelayPreference::Disabled
    } else {
        discovery.implied_relay()
    };
    let (mode, status) = match engine {
        mneme_sync::RelayPreference::Default => (
            "default-public",
            super::relay::SelectionStatus::PublicDefault,
        ),
        mneme_sync::RelayPreference::Disabled
        | mneme_sync::RelayPreference::Custom(_)
        | mneme_sync::RelayPreference::PrivateOnly(_) => {
            ("disabled", super::relay::SelectionStatus::Disabled)
        }
    };
    (mode, super::relay::Selection { engine, status })
}
