//! Relay policy for `mneme sync`: which Iroh relays an endpoint may use, how
//! a candidate private relay is judged usable, and which relay URLs a peer
//! route may name.
//!
//! [`RelayPreference::PrivateOnly`] is fail-closed: the endpoint is given
//! only the listed private relays, a peer route may name only a listed
//! private relay, and an unusable private relay leaves the relay path blocked
//! instead of falling back to the public n0 relays.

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
    /// Private relay URL (`https://host[:port]` or `http://host[:port]`); repeat (at most 8)
    /// to list fallbacks in order.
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

    /// Whether choosing a relay depends on which private relay answers.
    pub(crate) fn needs_probe(&self) -> bool {
        match self {
            Self::DefaultPublic => false,
            Self::PrivatePreferred { .. } => true,
            Self::PrivateOnly { relay_urls } => relay_urls.len() > 1,
        }
    }

    /// The engine relay setting given how the private relays answered, in
    /// the order of [`Self::relay_urls`]. An empty `probes` means none was
    /// probed. Only a relay that passed the relay protocol probe is chosen;
    /// a bare TCP answer is not enough.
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
            (Self::PrivateOnly { relay_urls }, None) => match relay_urls.first() {
                Some(url) if probes.is_empty() => {
                    RelaySelection::private(url, SelectionStatus::Private)
                }
                Some(url) => RelaySelection::private(url, SelectionStatus::FailClosedBlocked),
                None => RelaySelection {
                    engine: mneme_sync::RelayPreference::Disabled,
                    status: SelectionStatus::FailClosedBlocked,
                },
            },
        }
    }

    /// Validate the `--peer-relay` URLs a peer route names. Under
    /// [`Self::PrivateOnly`] each must be one of the private relays, compared
    /// by scheme, host and port.
    pub(crate) fn peer_relays(&self, texts: &[String]) -> Result<Vec<iroh::RelayUrl>, String> {
        if texts.len() > MAX_PEER_RELAYS {
            return Err(format!("at most {MAX_PEER_RELAYS} --peer-relay values"));
        }
        texts
            .iter()
            .enumerate()
            .map(|(index, text)| {
                let url = relay_url("--peer-relay", index, text)?;
                if self.is_private_only() && !self.allows(&url) {
                    return Err(format!(
                        "--peer-relay #{} is not one of the --relay-url private relays; \
                         --relay-mode private-only never contacts another relay",
                        index.saturating_add(1)
                    ));
                }
                Ok(url)
            })
            .collect()
    }

    /// Whether `url` is one of the private relays, compared by scheme, host
    /// and port.
    pub(crate) fn allows(&self, url: &iroh::RelayUrl) -> bool {
        let wanted = relay_key(url);
        self.relay_urls()
            .iter()
            .any(|allowed| relay_key(allowed) == wanted)
    }
}

fn mode_name(mode: RelayModeArg) -> &'static str {
    match mode {
        RelayModeArg::DefaultPublic => "default-public",
        RelayModeArg::PrivatePreferred => "private-preferred",
        RelayModeArg::PrivateOnly => "private-only",
    }
}

/// The scheme, host and port a relay URL dials, canonicalized: lower-case
/// host without a trailing dot, and the scheme's default port made explicit.
fn relay_key(url: &iroh::RelayUrl) -> (String, String, Option<u16>) {
    let host = relay_host(url)
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    (
        url.scheme().to_ascii_lowercase(),
        host,
        url.port_or_known_default(),
    )
}

/// A `--relay-url`: a valid relay URL that is not one of Iroh's public relays.
fn private_relay_url(index: usize, text: &str) -> Result<iroh::RelayUrl, String> {
    let url = relay_url("--relay-url", index, text)?;
    let (_, domain, _) = relay_key(&url);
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
    /// No private relay passed the relay probe and the n0 relays stand in.
    PublicFallback,
    /// No private relay passed the relay probe; the relay path stays on the
    /// private relay and the n0 relays are never used.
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

/// One private relay and how it answered: whether its port accepts a TCP
/// connection (a diagnostic only) and whether it answers the relay health
/// probe (what selection relies on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RelayProbe {
    pub(crate) url: iroh::RelayUrl,
    pub(crate) tcp_connect: ProbeOutcome,
    pub(crate) relay_http: ProbeOutcome,
}

impl RelayProbe {
    /// Whether the relay answered the relay health probe.
    pub(crate) fn is_usable(&self) -> bool {
        self.relay_http.is_reachable()
    }
}

/// Probe every relay in `urls` (at most [`MAX_RELAY_URLS`]) at once. One
/// deadline, `timeout`, covers the whole set; a relay still unanswered then
/// is reported as timed out.
pub(crate) async fn probe_relays(
    urls: &[iroh::RelayUrl],
    timeout: std::time::Duration,
) -> Vec<RelayProbe> {
    let client = probe_client(timeout);
    let mut set = tokio::task::JoinSet::new();
    for (index, url) in urls.iter().take(MAX_RELAY_URLS).cloned().enumerate() {
        let client = client.clone();
        set.spawn(async move {
            let (tcp_connect, relay_http) =
                tokio::join!(probe_tcp(&url), probe_relay_http(client.as_ref(), &url));
            (index, tcp_connect, relay_http)
        });
    }
    let mut outcomes: Vec<Option<(ProbeOutcome, ProbeOutcome)>> = vec![None; urls.len()];
    let collect = async {
        while let Some(joined) = set.join_next().await {
            if let Ok((index, tcp, http)) = joined
                && let Some(slot) = outcomes.get_mut(index)
            {
                *slot = Some((tcp, http));
            }
        }
    };
    if tokio::time::timeout(timeout, collect).await.is_err() {
        set.abort_all();
    }
    urls.iter()
        .zip(outcomes)
        .map(|(url, outcome)| {
            let (tcp_connect, relay_http) =
                outcome.unwrap_or_else(|| (unanswered("timed out"), unanswered("timed out")));
            RelayProbe {
                url: url.clone(),
                tcp_connect,
                relay_http,
            }
        })
        .collect()
}

/// An HTTP(S) client for the relay health probe: Iroh's TLS roots and
/// crypto provider, no proxy, no redirects, bounded by `timeout`.
fn probe_client(timeout: std::time::Duration) -> Result<reqwest::Client, String> {
    let tls = iroh::tls::CaTlsConfig::default()
        .client_config(iroh::tls::default_provider())
        .map_err(|error| format!("tls config: {error}"))?;
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|error| format!("http client: {error}"))
}

/// `GET <relay>/ping`, which an Iroh relay answers `200 OK` with
/// `Access-Control-Allow-Origin: *`. A listener that accepts TCP but does not
/// speak the relay's HTTP fails here.
async fn probe_relay_http(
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
        Err(error) => return http_failure(&error),
    };
    let rtt = crate::clock::monotonic_now().saturating_duration_since(started);
    let status = response.status();
    let cors = response
        .headers()
        .get("access-control-allow-origin")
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

/// A transport failure, classified without echoing the URL.
fn http_failure(error: &reqwest::Error) -> ProbeOutcome {
    let kind = if error.is_timeout() {
        "timed out"
    } else if error.is_connect() {
        "connect failed"
    } else if error.is_request() || error.is_body() || error.is_decode() {
        "no HTTP answer"
    } else {
        "request failed"
    };
    unanswered(&format!("relay ping {kind}"))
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
