//! Relay policy for `mneme sync`: which Iroh relays an endpoint may use, how
//! a candidate private relay is judged usable, and which relay URLs a peer
//! route may name.
//!
//! [`Preference::PrivateOnly`] is fail-closed: the endpoint is given the
//! engine's [`mneme_sync::RelayPreference::PrivateOnly`] allowlist of the
//! listed private relays that passed both relay probes, a peer route may name
//! only a relay on that allowlist (matched by scheme, host, port and base
//! path, and always forwarded as the configured URL), and when no listed
//! relay passes, relays are disabled instead of falling back to the public n0
//! relays or keeping a failed relay.
//!
//! Only configured base URLs are forwarded for relay transport: the endpoint
//! and every peer route carry the listed URL itself, never one derived from
//! it. Under `PrivateOnly` the pinned engine (`mneme-core@0819287`) builds
//! every relay config with `quic: None` (no QUIC address discovery on UDP
//! 7842), turns off Iroh's captive-portal check and port mapping, resolves
//! relay hosts without public fallback nameservers, rewrites or strips every
//! registered peer relay URL against the allowlist, and refuses a connect
//! whose target names a relay that is not exactly configured. mDNS, the DHT
//! and gossip are not used.

/// The public relay domain Iroh's default relays live under. A private relay
/// list naming one of them is refused.
const PUBLIC_RELAY_DOMAIN: &str = "n0.iroh.link";
/// Most header fields an upgrade answer may carry: the response decoder of
/// Iroh's relay client (`tokio-websockets` 0.13.3) has exactly 25 header
/// slots and refuses an answer with more.
const MAX_UPGRADE_ANSWER_HEADERS: usize = 25;
/// Most `--relay-url`s one command accepts; every one is probed at once, so
/// this also bounds probe fan-out.
const MAX_RELAY_URLS: usize = 8;
/// Most `--peer-relay`s one command accepts.
const MAX_PEER_RELAYS: usize = 8;
/// The relay health path Iroh's own net report measures (`iroh-relay`'s
/// `RELAY_PROBE_PATH`); a relay answers it `200 OK` with
/// `Access-Control-Allow-Origin: *`.
const RELAY_PING_PATH: &str = "ping";
/// The path an Iroh relay accepts its WebSocket relay protocol on
/// (`iroh-relay`'s `RELAY_RELATIVE_PATH`).
const RELAY_TRANSPORT_PATH: &str = "relay";
/// The relay protocol versions the transport probe offers, most preferred
/// first; a relay must select exactly one of them.
const OFFERED_RELAY_PROTOCOLS: [&str; 2] = ["iroh-relay-v2", "iroh-relay-v1"];

/// `--relay-mode` choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every accepted relay mode selects one relay preference.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum ModeArg {
    /// Iroh's default public n0 relays.
    DefaultPublic,
    /// The listed private relays first; the n0 relays when none answers.
    PrivatePreferred,
    /// Only the listed private relays; never the n0 relays, mDNS or the DHT.
    PrivateOnly,
}

/// Relay options shared by `sync serve`, `sync pull` and `sync doctor`.
#[derive(clap::Args, Clone, Debug, Default)]
pub(crate) struct Options {
    /// Relay policy, overriding the relays the discovery mode implies.
    #[arg(long = "relay-mode", value_enum)]
    pub(crate) relay_mode: Option<ModeArg>,
    /// Private relay URL (`https://host[:port][/path]` or `http://host[:port][/path]`);
    /// repeat (at most 8) to list fallbacks in order.
    #[arg(long = "relay-url", value_name = "URL", requires = "relay_mode")]
    pub(crate) relay_urls: Vec<String>,
}

/// Which relays an endpoint may use.
#[derive(Clone, Debug, PartialEq, Eq)]
// Every accepted preference is one `--relay-mode` choice, and `select`
// decides each policy explicitly.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Preference {
    /// Iroh's default public n0 relays.
    DefaultPublic,
    /// The private relays in order, then the n0 relays when none answers.
    PrivatePreferred { relay_urls: Vec<iroh::RelayUrl> },
    /// The private relays in order and nothing else.
    PrivateOnly { relay_urls: Vec<iroh::RelayUrl> },
}

impl Preference {
    /// The preference `args` name, or `None` when no `--relay-mode` was given.
    ///
    /// Every `--relay-url` is validated in command-line order (up to
    /// [`MAX_RELAY_URLS`]), then deduplicated by [`DialTarget`] while preserving
    /// first-seen order so each distinct relay is probed and selected at most
    /// once.
    pub(crate) fn from_args(args: &Options) -> Result<Option<Self>, String> {
        let Some(mode) = args.relay_mode else {
            return Ok(None);
        };
        if args.relay_urls.len() > MAX_RELAY_URLS {
            return Err(format!("at most {MAX_RELAY_URLS} --relay-url values"));
        }
        debug_assert!(
            args.relay_urls.len() <= MAX_RELAY_URLS,
            "the probe fan-out is capped above"
        );
        let parsed = args
            .relay_urls
            .iter()
            .enumerate()
            .map(|(index, text)| private_url(index, text))
            .collect::<Result<Vec<_>, _>>()?;
        let relay_urls = deduplicate_relays(parsed);
        debug_assert!(
            relay_urls.len() <= args.relay_urls.len(),
            "deduplicating --relay-url values never adds entries"
        );
        match mode {
            ModeArg::DefaultPublic if relay_urls.is_empty() => Ok(Some(Self::DefaultPublic)),
            ModeArg::DefaultPublic => {
                Err("--relay-mode default-public takes no --relay-url".to_owned())
            }
            _ if relay_urls.is_empty() => Err(format!(
                "--relay-mode {} needs at least one --relay-url",
                mode_name(mode)
            )),
            ModeArg::PrivatePreferred => Ok(Some(Self::PrivatePreferred { relay_urls })),
            ModeArg::PrivateOnly => Ok(Some(Self::PrivateOnly { relay_urls })),
        }
    }

    /// The mode name as `--relay-mode` spells it.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::DefaultPublic => mode_name(ModeArg::DefaultPublic),
            Self::PrivatePreferred { .. } => mode_name(ModeArg::PrivatePreferred),
            Self::PrivateOnly { .. } => mode_name(ModeArg::PrivateOnly),
        }
    }

    /// The private relays, in the order they are tried.
    pub(crate) fn relay_urls(&self) -> &[iroh::RelayUrl] {
        match self {
            Self::DefaultPublic => &[],
            Self::PrivatePreferred { relay_urls } | Self::PrivateOnly { relay_urls } => relay_urls,
        }
    }

    /// Whether this preference forbids every relay outside its private list.
    pub(crate) fn is_private_only(&self) -> bool {
        matches!(self, Self::PrivateOnly { .. })
    }

    /// The engine relay setting given how the private relays answered, in
    /// the order of [`Self::relay_urls`]. Every listed relay is probed, so
    /// one URL or several select the same way. Only a relay that passed both
    /// the HTTP ping and the relay transport probe is chosen; a bare TCP or
    /// ping answer is not enough. Private-preferred gives the endpoint the
    /// first such relay. Private-only gives it the engine's private relay
    /// allowlist of every such relay, and with none disables relays, so
    /// nothing is sent to a relay that failed.
    pub(crate) fn select(&self, probes: &[Probe]) -> Result<Selection, String> {
        let mut usable = probes.iter().filter(|probe| probe.is_usable()).peekable();
        let selection = match (self, usable.peek()) {
            (Self::DefaultPublic, _) => Selection::public(SelectionStatus::PublicDefault),
            (Self::PrivatePreferred { .. }, Some(probe)) => {
                Selection::private(&probe.url, SelectionStatus::Private)
            }
            (Self::PrivatePreferred { .. }, None) => {
                Selection::public(SelectionStatus::PublicFallback)
            }
            (Self::PrivateOnly { .. }, Some(_)) => {
                let allowlist =
                    mneme_sync::PrivateRelayAllowlist::new(usable.map(|probe| probe.url.clone()))
                        .map_err(|error| format!("private relay allowlist: {error}"))?;
                Selection {
                    engine: mneme_sync::RelayPreference::PrivateOnly(allowlist),
                    status: SelectionStatus::Private,
                }
            }
            (Self::PrivateOnly { .. }, None) => Selection {
                engine: mneme_sync::RelayPreference::Disabled,
                status: SelectionStatus::FailClosedBlocked,
            },
        };
        Ok(selection)
    }

    /// Validate the `--peer-relay` URLs a peer route names. One that matches
    /// a listed private relay (see [`DialTarget`]) is replaced by that listed
    /// URL, so the route carries the configured relay and never the
    /// caller's spelling of it. Under [`Self::PrivateOnly`] every one must
    /// match.
    pub(crate) fn peer_relays(&self, texts: &[String]) -> Result<Vec<iroh::RelayUrl>, String> {
        if texts.len() > MAX_PEER_RELAYS {
            return Err(format!("at most {MAX_PEER_RELAYS} --peer-relay values"));
        }
        debug_assert!(
            texts.len() <= MAX_PEER_RELAYS,
            "the peer route length is capped above"
        );
        let relays = texts
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let url = parse_url(&UrlArg {
                    option: "--peer-relay",
                    index,
                    text,
                })?;
                match (self.configured(&url), self.is_private_only()) {
                    (Some(configured), _) => Ok(configured.clone()),
                    (None, false) => Ok(url),
                    (None, true) => Err(format!(
                        "--peer-relay #{} is not one of the --relay-url private relays \
                         (scheme, host, port and path must match); --relay-mode \
                         private-only never contacts another relay",
                        index.saturating_add(1)
                    )),
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        debug_assert_eq!(
            relays.len(),
            texts.len(),
            "every --peer-relay yields one URL"
        );
        Ok(relays)
    }

    /// The listed private relay `url` names, compared by [`DialTarget`].
    pub(crate) fn configured(&self, url: &iroh::RelayUrl) -> Option<&iroh::RelayUrl> {
        let wanted = DialTarget::of(url);
        self.relay_urls()
            .iter()
            .find(|allowed| DialTarget::of(allowed) == wanted)
    }
}

/// Remove duplicate relay URLs that dial the same [`DialTarget`], keeping the
/// first listed spelling of each.
fn deduplicate_relays(urls: Vec<iroh::RelayUrl>) -> Vec<iroh::RelayUrl> {
    let mut seen = Vec::with_capacity(urls.len());
    let mut unique = Vec::with_capacity(urls.len());
    for url in urls {
        let target = DialTarget::of(&url);
        if !seen.contains(&target) {
            seen.push(target);
            unique.push(url);
        }
    }
    debug_assert_eq!(unique.len(), seen.len());
    unique
}

fn mode_name(mode: ModeArg) -> &'static str {
    match mode {
        ModeArg::DefaultPublic => "default-public",
        ModeArg::PrivatePreferred => "private-preferred",
        ModeArg::PrivateOnly => "private-only",
    }
}

/// The relay a URL dials, canonicalized: the scheme; the lower-case host
/// without a trailing dot; the port, the scheme's default made explicit; and
/// the base path. A `RelayUrl` already ends its path in `/`, as Iroh requires
/// before joining `relay` and `ping` onto it, so `/private` and `/private/`
/// are one relay while `/other/` and `/private/sub/` are other relays behind
/// the same origin.
#[derive(Debug, PartialEq, Eq)]
struct DialTarget {
    scheme: String,
    host: String,
    port: Option<u16>,
    path: String,
}

impl DialTarget {
    fn of(url: &iroh::RelayUrl) -> Self {
        Self {
            scheme: url.scheme().to_ascii_lowercase(),
            host: host_of(url)
                .unwrap_or_default()
                .trim_end_matches('.')
                .to_ascii_lowercase(),
            port: url.port_or_known_default(),
            path: url.path().to_owned(),
        }
    }
}

/// One relay URL argument: the option that carried it, its zero-based
/// position there, and its text.
struct UrlArg<'a> {
    option: &'static str,
    index: usize,
    text: &'a str,
}

impl UrlArg<'_> {
    /// The position as error messages spell it (`--relay-url #2`).
    fn position(&self) -> String {
        option_position(self.option, self.index)
    }
}

/// A `--relay-url`: a valid relay URL that is not one of Iroh's public relays.
fn private_url(index: usize, text: &str) -> Result<iroh::RelayUrl, String> {
    let arg = UrlArg {
        option: "--relay-url",
        index,
        text,
    };
    let url = parse_url(&arg)?;
    if is_public(&url) {
        return Err(format!(
            "{} names a public n0 relay, not a private one",
            arg.position()
        ));
    }
    Ok(url)
}

/// Whether `url` is one of Iroh's public n0 relays: its host is
/// [`PUBLIC_RELAY_DOMAIN`] or a subdomain of it, compared without regard to
/// case or a trailing `.`.
pub(super) fn is_public(url: &iroh::RelayUrl) -> bool {
    let domain = DialTarget::of(url).host;
    domain == PUBLIC_RELAY_DOMAIN || domain.ends_with(&format!(".{PUBLIC_RELAY_DOMAIN}"))
}

/// Validate one relay URL passed via `option` at zero-based `index`, never
/// echoing the URL on error.
pub(crate) fn parse_relay_url(
    option: &'static str,
    index: usize,
    text: &str,
) -> Result<iroh::RelayUrl, String> {
    parse_url(&UrlArg {
        option,
        index,
        text,
    })
}

/// A relay URL: `http` or `https`, a host, and no credentials, query or
/// fragment. Errors name the option and the rejected component and never
/// repeat the URL, which may carry a password or token.
fn parse_url(arg: &UrlArg<'_>) -> Result<iroh::RelayUrl, String> {
    let position = arg.position();
    let url: iroh::RelayUrl = arg
        .text
        .parse()
        .map_err(|_| format!("{position} is not a valid URL"))?;
    let rejected = if !matches!(url.scheme(), "http" | "https") {
        Some("scheme (use http or https)")
    } else if host_of(&url).is_none() {
        Some("host (none given)")
    } else if !url.username().is_empty() || url.password().is_some() {
        Some("credentials (not allowed)")
    } else if url.query().is_some() {
        Some("query (not allowed)")
    } else if url.fragment().is_some() {
        Some("fragment (not allowed)")
    } else {
        None
    };
    match rejected {
        Some(component) => Err(format!("{position} rejected: {component}")),
        None => {
            debug_assert!(matches!(url.scheme(), "http" | "https"));
            debug_assert!(host_of(&url).is_some());
            Ok(url)
        }
    }
}

fn option_position(option: &str, index: usize) -> String {
    format!("{option} #{}", index.saturating_add(1))
}

/// The host to resolve, without the brackets of an IPv6 literal.
fn host_of(url: &iroh::RelayUrl) -> Option<String> {
    let host = url.host_str()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then(|| host.to_owned())
}

/// How a relay selection came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// The doctor reports exactly these selection values; they are the report's
// own closed vocabulary.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum SelectionStatus {
    /// Relays are off; only direct paths are used.
    Disabled,
    /// The n0 relays were asked for.
    PublicDefault,
    /// A private relay was chosen.
    Private,
    /// No private relay passed the relay probes and the n0 relays stand in.
    PublicFallback,
    /// No private relay passed the relay probes under private-only: relays
    /// are disabled, so neither a failed private relay nor the n0 relays
    /// carry any traffic, and only direct paths remain.
    FailClosedBlocked,
}

impl SelectionStatus {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::PublicDefault => "public_default",
            Self::Private => "private",
            Self::PublicFallback => "public_fallback",
            Self::FailClosedBlocked => "fail_closed_blocked",
        }
    }
}

/// The engine relay setting a preference resolved to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub(crate) engine: mneme_sync::RelayPreference,
    pub(crate) status: SelectionStatus,
}

impl Selection {
    fn public(status: SelectionStatus) -> Self {
        Self {
            engine: mneme_sync::RelayPreference::Default,
            status,
        }
    }

    fn private(url: &iroh::RelayUrl, status: SelectionStatus) -> Self {
        Self {
            engine: mneme_sync::RelayPreference::Custom(url.clone()),
            status,
        }
    }

    /// Whether the endpoint was given the relay `url` names exactly: the one
    /// custom relay, or a relay on the private-only allowlist.
    pub(crate) fn gives(&self, url: &iroh::RelayUrl) -> bool {
        match &self.engine {
            mneme_sync::RelayPreference::Custom(selected) => selected == url,
            mneme_sync::RelayPreference::PrivateOnly(allowlist) => allowlist.is_configured(url),
            mneme_sync::RelayPreference::Default | mneme_sync::RelayPreference::Disabled => false,
        }
    }
}

/// The result of one probe step.
#[derive(Clone, Debug, PartialEq, Eq)]
// A probe step either answers in time or records why it did not; nothing
// else is a probe outcome.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum ProbeOutcome {
    /// The step succeeded in `rtt_micros`.
    Reachable { rtt_micros: u64 },
    /// The step failed or did not finish within the deadline.
    Unreachable { reason: String },
}

impl ProbeOutcome {
    pub(crate) fn is_reachable(&self) -> bool {
        matches!(self, Self::Reachable { .. })
    }
}

/// One private relay and how it answered, each step recorded on its own:
/// whether its port accepts TCP (a diagnostic only), whether `GET /ping`
/// answers as an Iroh relay's does (HTTP health), and whether its WebSocket
/// relay endpoint accepts the relay protocol upgrade (relay transport).
/// Selection needs both HTTP steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Probe {
    pub(crate) url: iroh::RelayUrl,
    pub(crate) tcp_connect: ProbeOutcome,
    pub(crate) http_ping: ProbeOutcome,
    pub(crate) relay_transport: ProbeOutcome,
}

impl Probe {
    /// Whether the relay passed both the HTTP ping and the relay transport
    /// probe. A healthy `/ping` in front of a broken relay upstream is not
    /// enough.
    pub(crate) fn is_usable(&self) -> bool {
        matches!(
            (&self.http_ping, &self.relay_transport),
            (
                ProbeOutcome::Reachable { .. },
                ProbeOutcome::Reachable { .. }
            )
        )
    }
}

/// The steps of one relay probe, each `None` until it finishes.
#[derive(Clone)]
struct Outcomes {
    tcp_connect: Option<ProbeOutcome>,
    http_ping: Option<ProbeOutcome>,
    relay_transport: Option<ProbeOutcome>,
}

impl Outcomes {
    /// No step finished yet.
    const PENDING: Self = Self {
        tcp_connect: None,
        http_ping: None,
        relay_transport: None,
    };

    /// Only the TCP step, finished.
    fn tcp(outcome: ProbeOutcome) -> Self {
        Self {
            tcp_connect: Some(outcome),
            ..Self::PENDING
        }
    }

    /// Only the HTTP ping step, finished.
    fn ping(outcome: ProbeOutcome) -> Self {
        Self {
            http_ping: Some(outcome),
            ..Self::PENDING
        }
    }

    /// Only the relay transport step, finished.
    fn transport(outcome: ProbeOutcome) -> Self {
        Self {
            relay_transport: Some(outcome),
            ..Self::PENDING
        }
    }

    /// Keep each step `finished` reports beside those already recorded.
    fn merge(&mut self, finished: Self) {
        self.tcp_connect = finished.tcp_connect.or(self.tcp_connect.take());
        self.http_ping = finished.http_ping.or(self.http_ping.take());
        self.relay_transport = finished.relay_transport.or(self.relay_transport.take());
    }

    /// The probe, with every step that did not finish reported as timed out.
    fn into_probe(self, url: &iroh::RelayUrl) -> Probe {
        let timed_out = || unanswered("timed out");
        Probe {
            url: url.clone(),
            tcp_connect: self.tcp_connect.unwrap_or_else(timed_out),
            http_ping: self.http_ping.unwrap_or_else(timed_out),
            relay_transport: self.relay_transport.unwrap_or_else(timed_out),
        }
    }
}

/// Probe every relay in `urls` (at most [`MAX_RELAY_URLS`]) at once, each
/// step in its own task. One absolute deadline, `timeout`, covers them all,
/// and each step's outcome is kept as soon as it finishes: a listener that
/// accepts TCP but never answers HTTP reports TCP reachable and both HTTP
/// steps timed out. `fill_nonce` draws each transport probe's own
/// `Sec-WebSocket-Key`, so no two relays see the same nonce.
pub(crate) async fn probe_relays(
    urls: &[iroh::RelayUrl],
    timeout: std::time::Duration,
    mut fill_nonce: impl FnMut(&mut [u8]) -> Result<(), getrandom::Error>,
) -> Vec<Probe> {
    let urls = urls.get(..MAX_RELAY_URLS).unwrap_or(urls);
    debug_assert!(urls.len() <= MAX_RELAY_URLS, "the probe fan-out is capped");
    let client = probe_client(timeout);
    let keys = urls
        .iter()
        .map(|_| fresh_websocket_key(&mut fill_nonce))
        .collect::<Vec<_>>();
    let mut set = tokio::task::JoinSet::new();
    for ((index, url), key) in urls.iter().enumerate().zip(keys) {
        spawn_steps(&mut set, &client, index, url, key);
    }
    let mut outcomes = vec![Outcomes::PENDING; urls.len()];
    let collect = async {
        while let Some(joined) = set.join_next().await {
            if let Ok((index, finished)) = joined
                && let Some(slot) = outcomes.get_mut(index)
            {
                slot.merge(finished);
            }
        }
    };
    if tokio::time::timeout(timeout, collect).await.is_err() {
        set.abort_all();
    }
    let probes: Vec<Probe> = urls
        .iter()
        .zip(outcomes)
        .map(|(url, outcomes)| outcomes.into_probe(url))
        .collect();
    debug_assert_eq!(probes.len(), urls.len(), "each relay yields one probe");
    probes
}

/// Spawn the three steps of probing the relay at `index`, each in its own
/// task that reports only its own outcome. `key` is this relay's own
/// `Sec-WebSocket-Key`, or why no nonce could be drawn for it.
fn spawn_steps(
    set: &mut tokio::task::JoinSet<(usize, Outcomes)>,
    client: &Result<reqwest::Client, String>,
    index: usize,
    url: &iroh::RelayUrl,
    key: Result<String, ProbeOutcome>,
) {
    let tcp_url = url.clone();
    set.spawn(async move { (index, Outcomes::tcp(probe_tcp(&tcp_url).await)) });
    let (ping_client, ping_url) = (client.clone(), url.clone());
    set.spawn(async move {
        let outcome = probe_http_ping(ping_client.as_ref(), &ping_url).await;
        (index, Outcomes::ping(outcome))
    });
    let (transport_client, transport_url) = (client.clone(), url.clone());
    set.spawn(async move {
        let outcome = probe_transport(transport_client.as_ref(), &transport_url, key).await;
        (index, Outcomes::transport(outcome))
    });
}

/// An HTTP(S) client for the relay probes: Iroh's TLS roots and crypto
/// provider, HTTP/1.1 only (the relay protocol upgrades an HTTP/1.1
/// request, as Iroh's relay client does), no proxy, no redirects, bounded
/// by `timeout`.
fn probe_client(timeout: std::time::Duration) -> Result<reqwest::Client, String> {
    let tls = iroh::tls::CaTlsConfig::embedded()
        .client_config(iroh::tls::default_provider())
        .map_err(|error| format!("tls config: {error}"))?;
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .http1_only()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|error| format!("http client: {error}"))
}

/// `GET <relay>/ping`, which an Iroh relay answers `200 OK` with
/// `Access-Control-Allow-Origin: *`. A listener that accepts TCP but does not
/// speak the relay's HTTP fails here. This is HTTP health only: it says
/// nothing about the relay's WebSocket transport.
async fn probe_http_ping(
    client: Result<&reqwest::Client, &String>,
    url: &iroh::RelayUrl,
) -> ProbeOutcome {
    let client = match client {
        Ok(client) => client,
        Err(reason) => return unanswered(reason),
    };
    let target = match url.join(RELAY_PING_PATH) {
        Ok(target) => target,
        Err(_) => return unanswered("no ping URL"),
    };
    debug_assert!(
        matches!(url.scheme(), "http" | "https"),
        "a relay URL is http or https"
    );
    let started = crate::clock::monotonic_now();
    let response = match client.get(target).send().await {
        Ok(response) => response,
        Err(error) => return http_failure("relay ping", &error),
    };
    let finished = crate::clock::monotonic_now();
    debug_assert!(finished >= started, "the monotonic clock never runs back");
    let rtt = finished.saturating_duration_since(started);
    let status = response.status();
    let has_cors = response
        .headers()
        .get(reqwest::header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|value| value.to_str().ok())
        == Some("*");
    if status != reqwest::StatusCode::OK {
        return unanswered(&format!("relay ping answered HTTP {}", status.as_u16()));
    }
    if !has_cors {
        return unanswered("relay ping answer lacks the relay's CORS header");
    }
    ProbeOutcome::Reachable {
        rtt_micros: micros(rtt),
    }
}

/// Ask the relay's WebSocket endpoint, `<relay>/relay`, to upgrade to the
/// Iroh relay protocol the way Iroh's relay client does, with a
/// `Sec-WebSocket-Key` from a fresh random nonce, and require a complete RFC
/// 6455 acceptance (see [`upgrade_refusal`]). This verifies that the relay
/// transport endpoint, not only the `/ping` health route, answers this
/// request through whatever proxy fronts it. The probe presents no endpoint
/// key and stops at the upgrade, before the relay's authenticated handshake,
/// so it uses no identity and a key-admitted relay answers it too. The QUIC
/// relay path is not probed.
async fn probe_transport(
    client: Result<&reqwest::Client, &String>,
    url: &iroh::RelayUrl,
    key: Result<String, ProbeOutcome>,
) -> ProbeOutcome {
    let key = match key {
        Ok(key) => key,
        Err(outcome) => return outcome,
    };
    debug_assert_eq!(
        key.len(),
        24,
        "a 16-byte nonce encodes as 24 base64 characters"
    );
    let expected_accept = super::websocket::accept_for(&key);
    debug_assert_eq!(
        expected_accept.len(),
        28,
        "a SHA-1 accept encodes as 28 base64 characters"
    );
    let request = match transport_request(client, url, &key) {
        Ok(request) => request,
        Err(outcome) => return outcome,
    };
    let started = crate::clock::monotonic_now();
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => return http_failure("relay upgrade", &error),
    };
    let rtt = crate::clock::monotonic_now().saturating_duration_since(started);
    match upgrade_refusal(&response, &expected_accept) {
        Some(reason) => unanswered(&reason),
        None => ProbeOutcome::Reachable {
            rtt_micros: micros(rtt),
        },
    }
}

/// A `Sec-WebSocket-Key` from sixteen bytes drawn by `fill_nonce`, so a
/// cached or replayed answer cannot carry the matching accept value.
fn fresh_websocket_key(
    fill_nonce: &mut impl FnMut(&mut [u8]) -> Result<(), getrandom::Error>,
) -> Result<String, ProbeOutcome> {
    let mut nonce = [0_u8; 16];
    fill_nonce(&mut nonce).map_err(|_| unanswered("no random nonce for the relay upgrade"))?;
    Ok(super::websocket::encode_key(nonce))
}

/// The upgrade request Iroh's relay client sends to `<relay>/relay`,
/// carrying `key`.
fn transport_request(
    client: Result<&reqwest::Client, &String>,
    url: &iroh::RelayUrl,
    key: &str,
) -> Result<reqwest::RequestBuilder, ProbeOutcome> {
    let client = client.map_err(|reason| unanswered(reason))?;
    let target = url
        .join(RELAY_TRANSPORT_PATH)
        .map_err(|_| unanswered("no relay transport URL"))?;
    Ok(client
        .get(target)
        .header(reqwest::header::CONNECTION, "Upgrade")
        .header(reqwest::header::UPGRADE, "websocket")
        .header(reqwest::header::SEC_WEBSOCKET_VERSION, "13")
        .header(reqwest::header::SEC_WEBSOCKET_KEY, key)
        .header(
            reqwest::header::SEC_WEBSOCKET_PROTOCOL,
            OFFERED_RELAY_PROTOCOLS.join(","),
        ))
}

/// Why `response` is not an Iroh relay accepting this upgrade, or `None`
/// when it is. All of RFC 6455 §4.2.2's acceptance is required: status `101
/// Switching Protocols`, a single `Upgrade: websocket`, a `Connection`
/// header whose token list includes `upgrade` (both compared without regard
/// to case), a single `Sec-WebSocket-Accept` equal to `expected_accept`, the
/// value derived from this request's key, a single `Sec-WebSocket-Protocol`
/// naming one of [`OFFERED_RELAY_PROTOCOLS`], and no
/// `Sec-WebSocket-Extensions`, since the probe offers none. The answer may
/// carry at most [`MAX_UPGRADE_ANSWER_HEADERS`] header fields, the most
/// Iroh's relay client parses, so the probe accepts no answer that client
/// would refuse.
fn upgrade_refusal(response: &reqwest::Response, expected_accept: &str) -> Option<String> {
    let status = response.status();
    if status != reqwest::StatusCode::SWITCHING_PROTOCOLS {
        return Some(format!("relay upgrade answered HTTP {}", status.as_u16()));
    }
    let headers = response.headers();
    handshake_check(headers, expected_accept)
        .and_then(|()| protocol_check(headers))
        .err()
}

/// Whether the header count and the RFC 6455 §4.2.2 handshake headers
/// accept this request's upgrade, or why not.
fn handshake_check(
    headers: &reqwest::header::HeaderMap,
    expected_accept: &str,
) -> Result<(), String> {
    debug_assert_eq!(
        expected_accept.len(),
        28,
        "a SHA-1 accept encodes as 28 base64 characters"
    );
    // `HeaderMap::len` counts every field, a repeated name once per field.
    let field_count = headers.len();
    debug_assert!(
        headers.keys_len() <= field_count,
        "every header name holds at least one field"
    );
    if field_count > MAX_UPGRADE_ANSWER_HEADERS {
        return Err(format!(
            "relay upgrade answer has {field_count} headers, more than the \
             {MAX_UPGRADE_ANSWER_HEADERS} Iroh's relay client parses"
        ));
    }
    let upgrade = sole_value(headers, &reqwest::header::UPGRADE, "Upgrade")?;
    let is_websocket =
        upgrade.is_some_and(|upgrade| upgrade.trim().eq_ignore_ascii_case("websocket"));
    if !is_websocket {
        return Err("relay upgrade answer lacks Upgrade: websocket".to_owned());
    }
    if !has_connection_upgrade(headers) {
        return Err("relay upgrade answer lacks Connection: upgrade".to_owned());
    }
    let accept = sole_value(
        headers,
        &reqwest::header::SEC_WEBSOCKET_ACCEPT,
        "Sec-WebSocket-Accept",
    )?;
    if accept != Some(expected_accept) {
        return Err("relay upgrade answer has the wrong Sec-WebSocket-Accept".to_owned());
    }
    Ok(())
}

/// Whether the upgrade answer selects exactly one protocol the probe
/// offered, from [`OFFERED_RELAY_PROTOCOLS`], and no extension, or why not.
fn protocol_check(headers: &reqwest::header::HeaderMap) -> Result<(), String> {
    if headers.contains_key(reqwest::header::SEC_WEBSOCKET_EXTENSIONS) {
        return Err(
            "relay upgrade answer selects a Sec-WebSocket-Extensions the probe never offered"
                .to_owned(),
        );
    }
    let protocol = sole_value(
        headers,
        &reqwest::header::SEC_WEBSOCKET_PROTOCOL,
        "Sec-WebSocket-Protocol",
    )?;
    let is_offered_protocol =
        protocol.is_some_and(|protocol| OFFERED_RELAY_PROTOCOLS.contains(&protocol));
    if !is_offered_protocol {
        return Err("relay upgrade answer selects no offered iroh-relay protocol".to_owned());
    }
    Ok(())
}

/// The value of the header `name`, spelled `label` in a refusal: `None`
/// when it is absent or not visible ASCII, a refusal when the answer
/// carries the field more than once, since a client that reads another of
/// the copies would see a different answer.
fn sole_value<'a>(
    headers: &'a reqwest::header::HeaderMap,
    name: &reqwest::header::HeaderName,
    label: &str,
) -> Result<Option<&'a str>, String> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(format!("relay upgrade answer repeats {label}"));
    }
    Ok(first.and_then(|value| value.to_str().ok()))
}

/// Whether some `Connection` header's comma-separated token list holds
/// `upgrade`, compared without regard to case.
fn has_connection_upgrade(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get_all(reqwest::header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|tokens| tokens.split(','))
        .any(|token| token.trim().eq_ignore_ascii_case("upgrade"))
}

/// A transport failure of the `step` request, classified without echoing
/// the URL.
fn http_failure(step: &str, error: &reqwest::Error) -> ProbeOutcome {
    let kind = if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "connect failed"
    } else if error.is_request() || error.is_body() || error.is_decode() {
        "no HTTP answer"
    } else {
        "request failed"
    };
    unanswered(&format!("{step} {kind}"))
}

/// Open and drop one TCP connection to the relay's host and port. This is a
/// diagnostic: it never makes a relay usable on its own.
async fn probe_tcp(url: &iroh::RelayUrl) -> ProbeOutcome {
    let Some(host) = host_of(url) else {
        return unanswered("no host");
    };
    let Some(port) = url.port_or_known_default() else {
        return unanswered("no port");
    };
    let addrs = match tokio::net::lookup_host((host.as_str(), port)).await {
        Ok(addrs) => addrs,
        Err(error) => return unanswered(&format!("resolve: {error}")),
    };
    connect_any(addrs).await
}

/// Connect to each resolved address in turn, timing the first connection
/// that is accepted; the last refusal is the reason when none is.
async fn connect_any(addrs: impl Iterator<Item = std::net::SocketAddr>) -> ProbeOutcome {
    let mut last = "no address".to_owned();
    for addr in addrs {
        let started = crate::clock::monotonic_now();
        match tokio::net::TcpStream::connect(addr).await {
            Ok(_stream) => {
                return ProbeOutcome::Reachable {
                    rtt_micros: micros(
                        crate::clock::monotonic_now().saturating_duration_since(started),
                    ),
                };
            }
            Err(error) => last = format!("connect: {error}"),
        }
    }
    unanswered(&last)
}

fn unanswered(reason: &str) -> ProbeOutcome {
    ProbeOutcome::Unreachable {
        reason: reason.to_owned(),
    }
}

/// Whole microseconds, saturating at `u64::MAX`.
pub(crate) fn micros(duration: std::time::Duration) -> u64 {
    duration
        .as_secs()
        .saturating_mul(1_000_000)
        .saturating_add(u64::from(duration.subsec_micros()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn from_args_deduplicates_relay_urls_preserving_first_seen_order() -> Result<(), String> {
        let options = super::Options {
            relay_mode: Some(super::ModeArg::PrivateOnly),
            relay_urls: vec![
                "https://relay-a.example:443/private".to_owned(),
                "https://relay-a.example/private/".to_owned(),
                "https://RELAY-A.EXAMPLE./private/".to_owned(),
                "https://relay-b.example/".to_owned(),
                "https://relay-b.example".to_owned(),
                "https://relay-a.example/other".to_owned(),
            ],
        };
        let preference = super::Preference::from_args(&options)?
            .ok_or_else(|| "expected a preference".to_owned())?;
        let urls: Vec<String> = preference
            .relay_urls()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            urls,
            vec![
                "https://relay-a.example/private/",
                "https://relay-b.example/",
                "https://relay-a.example/other/",
            ]
        );
        Ok(())
    }
}
