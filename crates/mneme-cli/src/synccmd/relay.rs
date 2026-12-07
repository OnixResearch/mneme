//! Relay policy for `mneme sync`: which Iroh relays an endpoint may use, how
//! a candidate private relay is judged usable, and which relay URLs a peer
//! route may name.
//!
//! [`RelayPreference::PrivateOnly`] is fail-closed: the endpoint is given
//! only a listed private relay that passed both relay probes, a peer route
//! may name only a listed private relay (matched by scheme, host, port and
//! base path, and always forwarded as the configured URL), and when no listed
//! relay passes, relays are disabled instead of falling back to the public n0
//! relays or keeping a failed relay.
//!
//! What the pinned engine (`mneme-core@50aa72f`) still does with an allowed
//! relay: `mneme-sync/src/protocol.rs:49–54` turns the URL into an Iroh relay
//! map with `RelayUrl::into()`, which enables Iroh's QUIC address discovery
//! against the relay host on UDP 7842 and lets Iroh's network report send a
//! captive-portal `GET http://<relay-host>/generate_204`. Those auxiliary
//! probes go to the configured relay's host only, on those fixed ports; no
//! unlisted relay origin or path, no mDNS or DHT, and no gossip is contacted.
//! Turning them off at endpoint construction is tracked in Wave 3
//! `mneme-core`.

/// The public relay domain Iroh's default relays live under. A private relay
/// list naming one of them is refused.
const PUBLIC_RELAY_DOMAIN: &str = "n0.iroh.link";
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
/// The relay protocol versions the transport probe offers.
const RELAY_PROTOCOLS: &str = "iroh-relay-v2,iroh-relay-v1";
/// The prefix of the relay protocol a relay must accept.
const RELAY_PROTOCOL_PREFIX: &str = "iroh-relay-v";
/// The WebSocket key RFC 6455 §1.3 uses as its example. The probe never
/// speaks WebSocket after the handshake, so a fixed key is enough.
const WEBSOCKET_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
/// The `Sec-WebSocket-Accept` a server derives from [`WEBSOCKET_KEY`]
/// (RFC 6455 §1.3).
const WEBSOCKET_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

/// `--relay-mode` choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every accepted relay mode selects one relay preference.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum RelayModeArg {
    /// Iroh's default public n0 relays.
    DefaultPublic,
    /// The listed private relays first; the n0 relays when none answers.
    PrivatePreferred,
    /// Only the listed private relays; never the n0 relays, mDNS or the DHT.
    PrivateOnly,
}

/// Relay options shared by `sync serve`, `sync pull` and `sync doctor`.
#[derive(clap::Args, Clone, Debug, Default)]
pub(crate) struct RelayArgs {
    /// Relay policy, overriding the relays the discovery mode implies.
    #[arg(long = "relay-mode", value_enum)]
    pub(crate) relay_mode: Option<RelayModeArg>,
    /// Private relay URL (`https://host[:port][/path]` or `http://host[:port][/path]`);
    /// repeat (at most 8) to list fallbacks in order.
    #[arg(long = "relay-url", value_name = "URL", requires = "relay_mode")]
    pub(crate) relay_urls: Vec<String>,
}

/// Which relays an endpoint may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RelayPreference {
    /// Iroh's default public n0 relays.
    DefaultPublic,
    /// The private relays in order, then the n0 relays when none answers.
    PrivatePreferred { relay_urls: Vec<iroh::RelayUrl> },
    /// The private relays in order and nothing else.
    PrivateOnly { relay_urls: Vec<iroh::RelayUrl> },
}

impl RelayPreference {
    /// The preference `args` name, or `None` when no `--relay-mode` was given.
    pub(crate) fn from_args(args: &RelayArgs) -> Result<Option<Self>, String> {
        let Some(mode) = args.relay_mode else {
            return Ok(None);
        };
        if args.relay_urls.len() > MAX_RELAY_URLS {
            return Err(format!("at most {MAX_RELAY_URLS} --relay-url values"));
        }
        let relay_urls = args
            .relay_urls
            .iter()
            .enumerate()
            .map(|(index, text)| private_relay_url(index, text))
            .collect::<Result<Vec<_>, _>>()?;
        match mode {
            RelayModeArg::DefaultPublic if relay_urls.is_empty() => Ok(Some(Self::DefaultPublic)),
            RelayModeArg::DefaultPublic => {
                Err("--relay-mode default-public takes no --relay-url".to_owned())
            }
            _ if relay_urls.is_empty() => Err(format!(
                "--relay-mode {} needs at least one --relay-url",
                mode_name(mode)
            )),
            RelayModeArg::PrivatePreferred => Ok(Some(Self::PrivatePreferred { relay_urls })),
            RelayModeArg::PrivateOnly => Ok(Some(Self::PrivateOnly { relay_urls })),
        }
    }

    /// The mode name as `--relay-mode` spells it.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::DefaultPublic => mode_name(RelayModeArg::DefaultPublic),
            Self::PrivatePreferred { .. } => mode_name(RelayModeArg::PrivatePreferred),
            Self::PrivateOnly { .. } => mode_name(RelayModeArg::PrivateOnly),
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
    /// ping answer is not enough. Private-only with no such relay disables
    /// relays, so nothing is sent to a relay that failed.
    pub(crate) fn select(&self, probes: &[RelayProbe]) -> RelaySelection {
        let usable = probes.iter().find(|probe| probe.is_usable());
        match (self, usable) {
            (Self::DefaultPublic, _) => RelaySelection::public(SelectionStatus::PublicDefault),
            (Self::PrivatePreferred { .. }, Some(probe))
            | (Self::PrivateOnly { .. }, Some(probe)) => {
                RelaySelection::private(&probe.url, SelectionStatus::Private)
            }
            (Self::PrivatePreferred { .. }, None) => {
                RelaySelection::public(SelectionStatus::PublicFallback)
            }
            (Self::PrivateOnly { .. }, None) => RelaySelection {
                engine: mneme_sync::RelayPreference::Disabled,
                status: SelectionStatus::FailClosedBlocked,
            },
        }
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
        texts
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let url = relay_url("--peer-relay", index, text)?;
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
            .collect()
    }

    /// The listed private relay `url` names, compared by [`DialTarget`].
    pub(crate) fn configured(&self, url: &iroh::RelayUrl) -> Option<&iroh::RelayUrl> {
        let wanted = DialTarget::of(url);
        self.relay_urls()
            .iter()
            .find(|allowed| DialTarget::of(allowed) == wanted)
    }

    /// Whether `url` is one of the private relays, compared by [`DialTarget`].
    pub(crate) fn allows(&self, url: &iroh::RelayUrl) -> bool {
        self.configured(url).is_some()
    }
}

fn mode_name(mode: RelayModeArg) -> &'static str {
    match mode {
        RelayModeArg::DefaultPublic => "default-public",
        RelayModeArg::PrivatePreferred => "private-preferred",
        RelayModeArg::PrivateOnly => "private-only",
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
            host: relay_host(url)
                .unwrap_or_default()
                .trim_end_matches('.')
                .to_ascii_lowercase(),
            port: url.port_or_known_default(),
            path: url.path().to_owned(),
        }
    }
}

/// A `--relay-url`: a valid relay URL that is not one of Iroh's public relays.
fn private_relay_url(index: usize, text: &str) -> Result<iroh::RelayUrl, String> {
    let url = relay_url("--relay-url", index, text)?;
    let domain = DialTarget::of(&url).host;
    if domain == PUBLIC_RELAY_DOMAIN || domain.ends_with(&format!(".{PUBLIC_RELAY_DOMAIN}")) {
        return Err(format!(
            "{} names a public n0 relay, not a private one",
            option_position("--relay-url", index)
        ));
    }
    Ok(url)
}

/// A relay URL: `http` or `https`, a host, and no credentials, query or
/// fragment. Errors name the option and the rejected component and never
/// repeat the URL, which may carry a password or token.
fn relay_url(option: &str, index: usize, text: &str) -> Result<iroh::RelayUrl, String> {
    let position = option_position(option, index);
    let url: iroh::RelayUrl = text
        .parse()
        .map_err(|_| format!("{position} is not a valid URL"))?;
    let rejected = if !matches!(url.scheme(), "http" | "https") {
        Some("scheme (use http or https)")
    } else if relay_host(&url).is_none() {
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
        None => Ok(url),
    }
}

fn option_position(option: &str, index: usize) -> String {
    format!("{option} #{}", index.saturating_add(1))
}

/// The host to resolve, without the brackets of an IPv6 literal.
fn relay_host(url: &iroh::RelayUrl) -> Option<String> {
    let host = url.host_str()?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    (!host.is_empty()).then(|| host.to_owned())
}

/// How a relay selection came about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
pub(crate) struct RelaySelection {
    pub(crate) engine: mneme_sync::RelayPreference,
    pub(crate) status: SelectionStatus,
}

impl RelaySelection {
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
}

/// The result of one probe step.
#[derive(Clone, Debug, PartialEq, Eq)]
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
pub(crate) struct RelayProbe {
    pub(crate) url: iroh::RelayUrl,
    pub(crate) tcp_connect: ProbeOutcome,
    pub(crate) http_ping: ProbeOutcome,
    pub(crate) relay_transport: ProbeOutcome,
}

impl RelayProbe {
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
    fn into_probe(self, url: &iroh::RelayUrl) -> RelayProbe {
        let timed_out = || unanswered("timed out");
        RelayProbe {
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
/// steps timed out.
pub(crate) async fn probe_relays(
    urls: &[iroh::RelayUrl],
    timeout: std::time::Duration,
) -> Vec<RelayProbe> {
    let urls = urls.get(..MAX_RELAY_URLS).unwrap_or(urls);
    let client = probe_client(timeout);
    let mut set = tokio::task::JoinSet::new();
    for (index, url) in urls.iter().enumerate() {
        spawn_steps(&mut set, &client, index, url);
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
    urls.iter()
        .zip(outcomes)
        .map(|(url, outcomes)| outcomes.into_probe(url))
        .collect()
}

/// Spawn the three steps of probing the relay at `index`, each in its own
/// task that reports only its own outcome.
fn spawn_steps(
    set: &mut tokio::task::JoinSet<(usize, Outcomes)>,
    client: &Result<reqwest::Client, String>,
    index: usize,
    url: &iroh::RelayUrl,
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
        let outcome = probe_transport(transport_client.as_ref(), &transport_url).await;
        (index, Outcomes::transport(outcome))
    });
}

/// An HTTP(S) client for the relay probes: Iroh's TLS roots and crypto
/// provider, HTTP/1.1 only (the relay protocol upgrades an HTTP/1.1
/// request, as Iroh's relay client does), no proxy, no redirects, bounded
/// by `timeout`.
fn probe_client(timeout: std::time::Duration) -> Result<reqwest::Client, String> {
    let tls = iroh::tls::CaTlsConfig::default()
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
    let started = crate::clock::monotonic_now();
    let response = match client.get(target).send().await {
        Ok(response) => response,
        Err(error) => return http_failure("relay ping", &error),
    };
    let rtt = crate::clock::monotonic_now().saturating_duration_since(started);
    let status = response.status();
    let cors = response
        .headers()
        .get(reqwest::header::ACCESS_CONTROL_ALLOW_ORIGIN)
        .and_then(|value| value.to_str().ok())
        == Some("*");
    if status != reqwest::StatusCode::OK {
        return unanswered(&format!("relay ping answered HTTP {}", status.as_u16()));
    }
    if !cors {
        return unanswered("relay ping answer lacks the relay's CORS header");
    }
    ProbeOutcome::Reachable {
        rtt_micros: micros(rtt),
    }
}

/// Ask the relay's WebSocket endpoint, `<relay>/relay`, to upgrade to the
/// Iroh relay protocol the way Iroh's relay client does, and require `101
/// Switching Protocols` with the `Sec-WebSocket-Accept` derived from the
/// request key and an `iroh-relay-v*` protocol. This verifies that the
/// relay transport endpoint, not only the `/ping` health route, answers
/// through whatever proxy fronts it. The probe presents no endpoint key and
/// stops at the upgrade, before the relay's authenticated handshake, so it
/// uses no identity and a key-admitted relay answers it too. The QUIC relay
/// path is not probed.
async fn probe_transport(
    client: Result<&reqwest::Client, &String>,
    url: &iroh::RelayUrl,
) -> ProbeOutcome {
    let request = match transport_request(client, url) {
        Ok(request) => request,
        Err(outcome) => return outcome,
    };
    let started = crate::clock::monotonic_now();
    let response = match request.send().await {
        Ok(response) => response,
        Err(error) => return http_failure("relay upgrade", &error),
    };
    let rtt = crate::clock::monotonic_now().saturating_duration_since(started);
    match upgrade_refusal(&response) {
        Some(reason) => unanswered(&reason),
        None => ProbeOutcome::Reachable {
            rtt_micros: micros(rtt),
        },
    }
}

/// The upgrade request Iroh's relay client sends to `<relay>/relay`.
fn transport_request(
    client: Result<&reqwest::Client, &String>,
    url: &iroh::RelayUrl,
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
        .header(reqwest::header::SEC_WEBSOCKET_KEY, WEBSOCKET_KEY)
        .header(reqwest::header::SEC_WEBSOCKET_PROTOCOL, RELAY_PROTOCOLS))
}

/// Why `response` is not an Iroh relay accepting the upgrade, or `None`
/// when it is: `101`, the accept derived from [`WEBSOCKET_KEY`], and an
/// `iroh-relay-v*` protocol.
fn upgrade_refusal(response: &reqwest::Response) -> Option<String> {
    let status = response.status();
    if status != reqwest::StatusCode::SWITCHING_PROTOCOLS {
        return Some(format!("relay upgrade answered HTTP {}", status.as_u16()));
    }
    let header = |name: reqwest::header::HeaderName| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
    };
    if header(reqwest::header::SEC_WEBSOCKET_ACCEPT) != Some(WEBSOCKET_ACCEPT) {
        return Some("relay upgrade answer has the wrong Sec-WebSocket-Accept".to_owned());
    }
    let protocol = header(reqwest::header::SEC_WEBSOCKET_PROTOCOL);
    (!protocol.is_some_and(|protocol| protocol.starts_with(RELAY_PROTOCOL_PREFIX)))
        .then(|| "relay upgrade answer names no iroh-relay protocol".to_owned())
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
    let Some(host) = relay_host(url) else {
        return unanswered("no host");
    };
    let Some(port) = url.port_or_known_default() else {
        return unanswered("no port");
    };
    let addrs = match tokio::net::lookup_host((host.as_str(), port)).await {
        Ok(addrs) => addrs,
        Err(error) => return unanswered(&format!("resolve: {error}")),
    };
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
