//! Relay policy for `mneme sync`: which Iroh relays an endpoint may use, and
//! which endpoints a self-hosted key-admitted relay lets in.
//!
//! [`RelayPreference::PrivateOnly`] is fail-closed: the endpoint is given
//! only the listed private relays, so an unreachable private relay leaves the
//! relay path blocked instead of falling back to the public n0 relays.

/// The public relay domain Iroh's default relays live under. A private relay
/// list naming one of them is refused.
const PUBLIC_RELAY_DOMAIN: &str = "n0.iroh.link";
/// Greatest per-client rate a key-admitted relay can enforce: `iroh-relay`
/// takes a nonzero `u32` of bytes per second.
const MAX_RATE_LIMIT_KIB_PER_SEC: u32 = u32::MAX / 1024;
/// Greatest number of concurrent peers an enrolled endpoint may declare,
/// matching the sync node's own connection ceiling.
const MAX_PEERS_PER_ENDPOINT: u32 = 64;

/// `--relay-mode` choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every accepted relay mode selects one relay preference.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum RelayModeArg {
    /// Iroh's default public n0 relays.
    DefaultPublic,
    /// The listed private relays first; the n0 relays when none answers.
    PrivatePreferred,
    /// Only the listed private relays; never the n0 relays.
    PrivateOnly,
}

/// Relay options shared by `sync serve`, `sync pull` and `sync doctor`.
#[derive(clap::Args, Clone, Debug, Default)]
pub(crate) struct RelayArgs {
    /// Relay policy, overriding the relays the discovery mode implies.
    #[arg(long = "relay-mode", value_enum)]
    pub(crate) relay_mode: Option<RelayModeArg>,
    /// Private relay URL (`https://host[:port]` or `http://host[:port]`); repeat to list
    /// fallbacks in order.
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
        let relay_urls = args
            .relay_urls
            .iter()
            .map(|text| validate_relay_url(text))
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

    /// Whether choosing a relay depends on which private relay answers.
    pub(crate) fn needs_probe(&self) -> bool {
        match self {
            Self::DefaultPublic => false,
            Self::PrivatePreferred { .. } => true,
            Self::PrivateOnly { relay_urls } => relay_urls.len() > 1,
        }
    }

    /// The engine relay setting given which private relays answered, in
    /// the order of [`Self::relay_urls`]. An empty `probes` means none was
    /// probed.
    pub(crate) fn select(&self, probes: &[RelayProbe]) -> RelaySelection {
        let reachable = probes.iter().find(|probe| probe.outcome.is_reachable());
        match (self, reachable) {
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
}

fn mode_name(mode: RelayModeArg) -> &'static str {
    match mode {
        RelayModeArg::DefaultPublic => "default-public",
        RelayModeArg::PrivatePreferred => "private-preferred",
        RelayModeArg::PrivateOnly => "private-only",
    }
}

/// A private relay URL: `http` or `https`, a host, no credentials, query or
/// fragment, and not one of Iroh's public relays.
fn validate_relay_url(text: &str) -> Result<iroh::RelayUrl, String> {
    let url: iroh::RelayUrl = text
        .parse()
        .map_err(|error| format!("invalid relay URL {text:?}: {error}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(format!("relay URL {text:?} must use http or https"));
    }
    let host = relay_host(&url).ok_or_else(|| format!("relay URL {text:?} names no host"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(format!("relay URL {text:?} must not carry credentials"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(format!(
            "relay URL {text:?} must not carry a query or fragment"
        ));
    }
    let domain = host.trim_end_matches('.').to_ascii_lowercase();
    if domain == PUBLIC_RELAY_DOMAIN || domain.ends_with(&format!(".{PUBLIC_RELAY_DOMAIN}")) {
        return Err(format!(
            "relay URL {text:?} is a public n0 relay, not a private one"
        ));
    }
    Ok(url)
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
    /// No private relay answered and the n0 relays stand in.
    PublicFallback,
    /// No private relay answered; the relay path stays on the private relay
    /// and the n0 relays are never used.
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

    /// Whether an endpoint bound with this selection may use an n0 relay.
    pub(crate) fn uses_public_relays(&self) -> bool {
        self.engine == mneme_sync::RelayPreference::Default
    }
}

/// The result of probing one private relay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProbeOutcome {
    /// A TCP connection to the relay's port opened in `rtt_micros`.
    Reachable { rtt_micros: u64 },
    /// The relay did not answer within the timeout, or refused.
    Unreachable { reason: String },
}

impl ProbeOutcome {
    pub(crate) fn is_reachable(&self) -> bool {
        matches!(self, Self::Reachable { .. })
    }
}

/// One private relay and how it answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RelayProbe {
    pub(crate) url: iroh::RelayUrl,
    pub(crate) outcome: ProbeOutcome,
}

/// Probe each relay in `urls` concurrently, each bounded by `timeout`.
pub(crate) async fn probe_relays(
    urls: &[iroh::RelayUrl],
    timeout: std::time::Duration,
) -> Vec<RelayProbe> {
    let mut set = tokio::task::JoinSet::new();
    for (index, url) in urls.iter().cloned().enumerate() {
        set.spawn(async move { (index, probe_relay(&url, timeout).await) });
    }
    let mut outcomes: Vec<Option<ProbeOutcome>> = vec![None; urls.len()];
    while let Some(joined) = set.join_next().await {
        if let Ok((index, outcome)) = joined
            && let Some(slot) = outcomes.get_mut(index)
        {
            *slot = Some(outcome);
        }
    }
    urls.iter()
        .zip(outcomes)
        .map(|(url, outcome)| RelayProbe {
            url: url.clone(),
            outcome: outcome.unwrap_or_else(|| unanswered("probe task failed")),
        })
        .collect()
}

/// Open and drop one TCP connection to the relay's host and port. Name
/// resolution and the connection share one deadline.
async fn probe_relay(url: &iroh::RelayUrl, timeout: std::time::Duration) -> ProbeOutcome {
    let Some(host) = relay_host(url) else {
        return unanswered("no host");
    };
    let Some(port) = url.port_or_known_default() else {
        return unanswered("no port");
    };
    let attempt = async {
        let addrs = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|error| format!("resolve: {error}"))?;
        let mut last = "no address".to_owned();
        for addr in addrs {
            let started = crate::clock::monotonic_now();
            match tokio::net::TcpStream::connect(addr).await {
                Ok(_stream) => {
                    return Ok(crate::clock::monotonic_now().saturating_duration_since(started));
                }
                Err(error) => last = format!("connect: {error}"),
            }
        }
        Err(last)
    };
    match tokio::time::timeout(timeout, attempt).await {
        Ok(Ok(rtt)) => ProbeOutcome::Reachable {
            rtt_micros: micros(rtt),
        },
        Ok(Err(reason)) => ProbeOutcome::Unreachable { reason },
        Err(_) => unanswered("timed out"),
    }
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

/// Which endpoints a key-admitted relay lets in, and the bounds it applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyAdmissionPolicy {
    pub(crate) enrolled_endpoints: std::collections::BTreeSet<String>,
    pub(crate) banned_endpoints: std::collections::BTreeSet<String>,
    pub(crate) max_peers_per_endpoint: u32,
    pub(crate) rate_limit_kib_per_sec: u32,
}

/// The JSON file `--admission-policy` reads; the NixOS relay module writes
/// the same shape.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PolicyFile {
    enrolled_endpoints: Vec<String>,
    #[serde(default)]
    banned_endpoints: Vec<String>,
    max_peers_per_endpoint: u32,
    rate_limit_kib_per_sec: u32,
}

/// What a key-admitted relay does with one endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Enrolled and not banned.
    Admitted,
    /// On the ban list, enrolled or not.
    Banned,
    /// Not on the enrolled list.
    NotEnrolled,
    /// Not an Ed25519 endpoint id.
    Malformed,
}

impl Admission {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Admitted => "admitted",
            Self::Banned => "banned",
            Self::NotEnrolled => "not_enrolled",
            Self::Malformed => "malformed",
        }
    }
}

impl KeyAdmissionPolicy {
    /// Read and validate a policy file.
    pub(crate) fn load(path: &std::path::Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("read admission policy {}: {error}", path.display()))?;
        let file: PolicyFile = serde_json::from_str(&text)
            .map_err(|error| format!("parse admission policy {}: {error}", path.display()))?;
        Self::new(file)
    }

    fn new(file: PolicyFile) -> Result<Self, String> {
        if file.enrolled_endpoints.is_empty() {
            return Err("admission policy enrolls no endpoint".to_owned());
        }
        if !(1..=MAX_PEERS_PER_ENDPOINT).contains(&file.max_peers_per_endpoint) {
            return Err(format!(
                "maxPeersPerEndpoint must be between 1 and {MAX_PEERS_PER_ENDPOINT}"
            ));
        }
        if !(1..=MAX_RATE_LIMIT_KIB_PER_SEC).contains(&file.rate_limit_kib_per_sec) {
            return Err(format!(
                "rateLimitKibPerSec must be between 1 and {MAX_RATE_LIMIT_KIB_PER_SEC}"
            ));
        }
        Ok(Self {
            enrolled_endpoints: canonical_ids(&file.enrolled_endpoints)?,
            banned_endpoints: canonical_ids(&file.banned_endpoints)?,
            max_peers_per_endpoint: file.max_peers_per_endpoint,
            rate_limit_kib_per_sec: file.rate_limit_kib_per_sec,
        })
    }

    /// Whether the relay lets `endpoint_id` in: a ban wins over enrollment,
    /// and an endpoint not enrolled is refused.
    pub(crate) fn admit_endpoint(&self, endpoint_id: &str) -> Admission {
        let Ok(id) = mneme_sync::parse_endpoint_id(endpoint_id.trim()) else {
            return Admission::Malformed;
        };
        let id = id.to_string();
        if self.banned_endpoints.contains(&id) {
            Admission::Banned
        } else if self.enrolled_endpoints.contains(&id) {
            Admission::Admitted
        } else {
            Admission::NotEnrolled
        }
    }
}

fn canonical_ids(texts: &[String]) -> Result<std::collections::BTreeSet<String>, String> {
    texts
        .iter()
        .map(|text| {
            mneme_sync::parse_endpoint_id(text.trim())
                .map(|id| id.to_string())
                .map_err(|error| format!("admission policy endpoint {text:?}: {error}"))
        })
        .collect()
}
