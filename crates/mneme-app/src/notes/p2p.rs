//! Pure functional desktop P2P sync, peer pairing, and scoped trust model.
//!
//! This module owns:
//! - Canonical versioned peer pairing descriptors ([`PairingTicket`], schema
//!   `mneme.pairing-ticket/v1`), strictly bounded and fail-closed on malformed,
//!   expired, cross-vault, over-scoped, or secret-bearing payloads;
//! - Scoped peer trust and capability state ([`PeerTrustEntry`],
//!   [`P2pSyncSettings`], [`P2pSyncState`]) with monotonic attenuation,
//!   revocation, forget-barrier generation tracking, and `O_NOFOLLOW` + atomic
//!   temp-and-rename persistence under `<workspace_root>/sync/`;
//! - Live sync status projection ([`SyncStatusSummary`]) and zero-secret CLI
//!   command builders matching `mneme sync doctor` / `serve` / `pull`.

mod store;
pub use store::*;

/// Canonical versioned schema identifier for pairing tickets.
pub const PAIRING_TICKET_SCHEMA: &str = "mneme.pairing-ticket/v1";

/// Storage format identifier for persisted desktop P2P sync state.
pub const P2P_STATE_FORMAT: &str = "mneme.p2p-sync-state";

/// Storage format version for persisted desktop P2P sync state.
pub const P2P_STATE_VERSION: u32 = 1;

/// Subdirectory inside the workspace root holding P2P sync state.
pub const SYNC_SETTINGS_DIR: &str = "sync";

/// Persisted P2P sync settings & trust state file name.
pub const P2P_STATE_FILE: &str = "p2p-state.json";

/// Maximum serialized byte size of one pairing ticket.
pub const MAX_TICKET_BYTES: u32 = 4096;

/// Maximum scopes listed in one pairing ticket or peer trust entry.
pub const MAX_TICKET_SCOPES: u32 = 32;

/// Maximum private relay URLs configured or carried by one ticket.
pub const MAX_RELAY_URLS: u32 = 8;

/// Maximum private rendezvous peer endpoint IDs configured.
pub const MAX_RENDEZVOUS_PEERS: u32 = 8;

/// Maximum peer trust entries stored per workspace.
pub const MAX_ENROLLED_PEERS: u32 = 128;

/// Maximum human-readable characters in a peer label.
pub const MAX_LABEL_CHARS: u32 = 64;

/// Maximum characters in one relay URL.
pub const MAX_URL_CHARS: u32 = 256;

/// Maximum validity window of a newly issued pairing ticket (30 days).
pub const MAX_TICKET_TTL_SECS: i64 = 30 * 24 * 60 * 60;

/// Default validity window of a newly issued pairing ticket (1 hour).
pub const DEFAULT_TICKET_TTL_SECS: i64 = 3600;

/// Maximum byte size of the persisted P2P sync state file.
const MAX_STATE_FILE_BYTES: u64 = 256 * 1024;
const MAX_TICKET_BYTES_USIZE: usize = 4096;
const MAX_TICKET_SCOPES_USIZE: usize = 32;
const MAX_RELAY_URLS_USIZE: usize = 8;
const MAX_RENDEZVOUS_PEERS_USIZE: usize = 8;
const MAX_ENROLLED_PEERS_USIZE: usize = 128;
const MAX_LABEL_CHARS_USIZE: usize = 64;
const MAX_URL_CHARS_USIZE: usize = 256;

/// Hex length of a 32-byte Ed25519 endpoint identifier.
const ENDPOINT_ID_HEX_LEN: usize = 64;

/// Maximum characters of a vault identifier.
const MAX_VAULT_ID_CHARS: usize = 128;

/// Maximum characters of a recorded last-sync outcome summary.
const MAX_OUTCOME_CHARS: usize = 256;

/// Maximum characters of a recorded peer last-synced revision identifier.
const MAX_REVISION_CHARS: usize = 128;

/// Substrings that indicate forbidden secret or credential material.
const SECRET_MARKERS: [&str; 17] = [
    "secret_key",
    "secretkey",
    "private_key",
    "privatekey",
    "namespace_key",
    "namespacekey",
    "topic_key",
    "topickey",
    "signing_key",
    "signingkey",
    "ed25519_secret",
    "begin private key",
    "-----begin",
    "password",
    "bearer ",
    "api_key",
    "access_token",
];

/// Monotonic atomic counter for unique temp file names during atomic saves.
static TEMP_FILE_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

/// Fail-closed validation and persistence errors for desktop P2P sync.
///
/// No variant ever echoes secret key bytes or untrusted secret-bearing input.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum P2pError {
    MalformedTicket(String),
    SecretMaterialRejected,
    TicketExpired,
    CrossVaultTicket,
    OverScopedTicket(String),
    PolicyViolation(String),
    PeerConflict(String),
    PeerNotFound(String),
    InvalidSettings(String),
    Io(String),
}

impl std::fmt::Display for P2pError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MalformedTicket(reason) => {
                write!(formatter, "malformed pairing ticket: {reason}")
            }
            Self::SecretMaterialRejected => write!(
                formatter,
                "pairing ticket rejected: secret or credential material is forbidden"
            ),
            Self::TicketExpired => write!(formatter, "pairing ticket has expired"),
            Self::CrossVaultTicket => {
                write!(formatter, "pairing ticket belongs to a different vault")
            }
            Self::OverScopedTicket(reason) => {
                write!(formatter, "pairing ticket exceeds allowed scopes: {reason}")
            }
            Self::PolicyViolation(reason) => write!(formatter, "sync policy refusal: {reason}"),
            Self::PeerConflict(reason) => write!(formatter, "peer trust conflict: {reason}"),
            Self::PeerNotFound(reason) => write!(formatter, "peer not found: {reason}"),
            Self::InvalidSettings(reason) => {
                write!(formatter, "invalid P2P sync settings: {reason}")
            }
            Self::Io(reason) => write!(formatter, "P2P sync persistence error: {reason}"),
        }
    }
}

impl std::error::Error for P2pError {}

/// Peer discovery mode matching `mneme sync --discovery`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum DiscoveryMode {
    #[serde(rename = "private-rendezvous")]
    PrivateRendezvous,
    #[serde(rename = "blinded-dht")]
    BlindedDht,
    #[serde(rename = "mdns-only")]
    MdnsOnly,
    #[serde(rename = "mdns-and-dht")]
    MdnsAndDht,
    #[default]
    #[serde(rename = "offline-loopback")]
    OfflineLoopback,
}

/// Alias for [`DiscoveryMode`] used by mobile sync controls.
pub type P2pDiscoveryMode = DiscoveryMode;

impl DiscoveryMode {
    /// All discovery modes selectable in desktop settings.
    pub const ALL: [Self; 5] = [
        Self::PrivateRendezvous,
        Self::BlindedDht,
        Self::MdnsOnly,
        Self::MdnsAndDht,
        Self::OfflineLoopback,
    ];

    /// Canonical wire and CLI flag value (`mneme sync --discovery <mode>`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PrivateRendezvous => "private-rendezvous",
            Self::BlindedDht => "blinded-dht",
            Self::MdnsOnly => "mdns-only",
            Self::MdnsAndDht => "mdns-and-dht",
            Self::OfflineLoopback => "offline-loopback",
        }
    }

    /// CLI argument value accepted by `mneme sync doctor`/`serve`/`pull`.
    #[must_use]
    pub const fn cli_arg(self) -> &'static str {
        match self {
            Self::PrivateRendezvous => "private-rendezvous",
            Self::BlindedDht => "blinded-dht",
            Self::MdnsOnly => "mdns",
            Self::MdnsAndDht => "mdns-dht",
            Self::OfflineLoopback => "offline",
        }
    }

    /// Human-readable UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PrivateRendezvous => "Private Rendezvous",
            Self::BlindedDht => "Blinded DHT",
            Self::MdnsOnly => "mDNS Only (LAN)",
            Self::MdnsAndDht => "mDNS + Public DHT",
            Self::OfflineLoopback => "Offline Loopback",
        }
    }

    /// Whether this discovery mode uses ambient broadcast/public discovery
    /// forbidden under [`RelayMode::PrivateOnly`].
    #[must_use]
    pub const fn is_ambient(self) -> bool {
        matches!(self, Self::MdnsOnly | Self::MdnsAndDht)
    }
}

/// Relay confinement mode matching `mneme sync --relay-mode`.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum RelayMode {
    #[serde(rename = "private-only")]
    PrivateOnly,
    #[serde(rename = "custom")]
    Custom,
    #[default]
    #[serde(rename = "default")]
    Default,
}

impl RelayMode {
    /// All relay modes selectable in desktop settings.
    pub const ALL: [Self; 3] = [Self::PrivateOnly, Self::Custom, Self::Default];

    /// CLI flag value (`mneme sync --relay-mode <mode>`).
    #[must_use]
    pub const fn cli_arg(self) -> &'static str {
        match self {
            Self::PrivateOnly => "private-only",
            Self::Custom => "private-preferred",
            Self::Default => "default-public",
        }
    }

    /// Human-readable UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::PrivateOnly => "Private Only",
            Self::Custom => "Custom Relays",
            Self::Default => "Default Relays",
        }
    }
}

/// Scoped capability authority granted to an enrolled peer.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum PeerAuthority {
    #[serde(rename = "read-only")]
    ReadOnly,
    #[default]
    #[serde(rename = "sync-pull")]
    SyncPull,
    #[serde(rename = "sync-push")]
    SyncPush,
}

impl PeerAuthority {
    /// All authority levels in ascending privilege order.
    pub const ALL: [Self; 3] = [Self::ReadOnly, Self::SyncPull, Self::SyncPush];

    /// Numeric privilege rank for monotonic attenuation checks.
    #[must_use]
    pub const fn rank(self) -> u8 {
        match self {
            Self::ReadOnly => 1,
            Self::SyncPull => 2,
            Self::SyncPush => 3,
        }
    }

    /// Whether `self` may monotonically attenuate to `target` without escalation.
    #[must_use]
    pub const fn can_attenuate_to(self, target: Self) -> bool {
        target.rank() <= self.rank()
    }

    /// CLI argument value matching `mneme sync cap grant --authority`.
    #[must_use]
    pub const fn cli_arg(self) -> &'static str {
        match self {
            Self::ReadOnly => "read-only",
            Self::SyncPull => "sync-pull",
            Self::SyncPush => "sync-push",
        }
    }

    /// Human-readable UI label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ReadOnly => "Read-Only",
            Self::SyncPull => "Sync Pull",
            Self::SyncPush => "Sync Push",
        }
    }
}

/// Canonical versioned peer pairing descriptor (`mneme.pairing-ticket/v1`).
///
/// Carries only public identity, vault/scope binding, discovery policy,
/// optional relay URLs, and expiry — never secret keys.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairingTicket {
    pub schema: String,
    pub endpoint_id: String,
    pub vault_id: String,
    pub scopes: Vec<String>,
    pub discovery_mode: DiscoveryMode,
    #[serde(default)]
    pub relay_urls: Vec<String>,
    pub expires_at: i64,
}

/// Validation context supplied by the local vault when importing a ticket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketValidationContext {
    pub expected_vault_id: String,
    pub allowed_scopes: Vec<String>,
    pub now_epoch_secs: i64,
    pub settings: P2pSyncSettings,
}

impl PairingTicket {
    /// Construct and validate a new pairing ticket with `schema = mneme.pairing-ticket/v1`.
    pub fn new(
        endpoint_id: &str,
        vault_id: &str,
        scopes: Vec<String>,
        discovery_mode: DiscoveryMode,
        relay_urls: Vec<String>,
        expires_at: i64,
    ) -> Result<Self, P2pError> {
        let ticket = Self {
            schema: PAIRING_TICKET_SCHEMA.to_owned(),
            endpoint_id: normalize_endpoint_id(endpoint_id)?,
            vault_id: validate_vault_id(vault_id)?,
            scopes: normalize_scopes(scopes)?,
            discovery_mode,
            relay_urls: normalize_relay_urls(relay_urls)?,
            expires_at,
        };
        ticket.validate_structure()?;
        Ok(ticket)
    }

    /// Encode this pairing ticket as canonical JSON, validating bounds and
    /// verifying that zero secret markers appear in the output.
    pub fn encode_json(&self) -> Result<String, P2pError> {
        self.validate_structure()?;
        let encoded = serde_json::to_string(self)
            .map_err(|_| P2pError::MalformedTicket("could not serialize ticket".to_owned()))?;
        if encoded.len() > MAX_TICKET_BYTES_USIZE {
            return Err(P2pError::MalformedTicket(format!(
                "ticket exceeds {MAX_TICKET_BYTES}-byte limit"
            )));
        }
        if contains_secret_marker(&encoded) {
            return Err(P2pError::SecretMaterialRejected);
        }
        Ok(encoded)
    }

    /// Encode this pairing ticket in compact single-line text form.
    pub fn encode_text(&self) -> Result<String, P2pError> {
        self.encode_json()
    }

    /// Parse and strictly validate a pairing ticket JSON/text payload against
    /// `ctx`, failing closed on malformed, secret-bearing, expired, cross-vault,
    /// over-scoped, or policy-incompatible tickets without echoing secret text.
    pub fn decode_and_validate(raw: &str, ctx: &TicketValidationContext) -> Result<Self, P2pError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(P2pError::MalformedTicket(
                "ticket input is empty".to_owned(),
            ));
        }
        if trimmed.len() > MAX_TICKET_BYTES_USIZE {
            return Err(P2pError::MalformedTicket(format!(
                "ticket exceeds {MAX_TICKET_BYTES}-byte limit"
            )));
        }
        if contains_secret_marker(trimmed) {
            return Err(P2pError::SecretMaterialRejected);
        }
        let parsed: Self = serde_json::from_str(trimmed).map_err(|_| {
            P2pError::MalformedTicket("invalid JSON or unknown ticket field".to_owned())
        })?;
        let normalized = Self {
            schema: parsed.schema,
            endpoint_id: normalize_endpoint_id(&parsed.endpoint_id)?,
            vault_id: validate_vault_id(&parsed.vault_id)?,
            scopes: normalize_scopes(parsed.scopes)?,
            discovery_mode: parsed.discovery_mode,
            relay_urls: normalize_relay_urls(parsed.relay_urls)?,
            expires_at: parsed.expires_at,
        };
        normalized.validate_against(ctx)?;
        Ok(normalized)
    }

    fn validate_structure(&self) -> Result<(), P2pError> {
        if self.schema != PAIRING_TICKET_SCHEMA {
            return Err(P2pError::MalformedTicket(format!(
                "expected schema {PAIRING_TICKET_SCHEMA}"
            )));
        }
        let _ = normalize_endpoint_id(&self.endpoint_id)?;
        let _ = validate_vault_id(&self.vault_id)?;
        let _ = normalize_scopes(self.scopes.clone())?;
        let _ = normalize_relay_urls(self.relay_urls.clone())?;
        if self.expires_at <= 0 {
            return Err(P2pError::MalformedTicket(
                "expires_at must be a positive Unix timestamp".to_owned(),
            ));
        }
        Ok(())
    }

    fn validate_against(&self, ctx: &TicketValidationContext) -> Result<(), P2pError> {
        self.validate_structure()?;
        ctx.settings.validate()?;
        if self.vault_id != ctx.expected_vault_id {
            return Err(P2pError::CrossVaultTicket);
        }
        if self.expires_at <= ctx.now_epoch_secs {
            return Err(P2pError::TicketExpired);
        }
        let max_expiry = ctx.now_epoch_secs.saturating_add(MAX_TICKET_TTL_SECS);
        if self.expires_at > max_expiry {
            return Err(P2pError::MalformedTicket(
                "ticket expiry exceeds maximum allowed TTL".to_owned(),
            ));
        }
        let allowed = normalize_scopes(ctx.allowed_scopes.clone())?;
        for scope in &self.scopes {
            if !allowed.iter().any(|permitted| permitted == scope) {
                return Err(P2pError::OverScopedTicket(format!(
                    "scope {scope} is not authorized by this vault"
                )));
            }
        }
        if ctx.settings.relay_mode == RelayMode::PrivateOnly && self.discovery_mode.is_ambient() {
            return Err(P2pError::PolicyViolation(format!(
                "private-only relay mode refuses ambient discovery ({})",
                self.discovery_mode.as_str()
            )));
        }
        if matches!(
            ctx.settings.relay_mode,
            RelayMode::PrivateOnly | RelayMode::Custom
        ) {
            for relay in &self.relay_urls {
                ctx.settings.validate_relay_url_allowed(relay)?;
            }
        }
        Ok(())
    }
}

/// Scoped peer trust and capability record persisted per workspace.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerTrustEntry {
    pub peer_id: String,
    pub label: String,
    pub scopes: Vec<String>,
    pub authority: PeerAuthority,
    pub revoked: bool,
    pub last_synced_revision: Option<String>,
    pub forget_barrier_generation: u64,
}

/// Workspace P2P discovery and relay confinement policy.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct P2pSyncSettings {
    pub discovery_mode: DiscoveryMode,
    pub relay_mode: RelayMode,
    #[serde(default)]
    pub private_relay_urls: Vec<String>,
    #[serde(default)]
    pub rendezvous_peers: Vec<String>,
}

impl P2pSyncSettings {
    /// Fail-closed validation matching `mneme sync doctor` confinement rules.
    pub fn validate(&self) -> Result<(), P2pError> {
        if self.private_relay_urls.len() > MAX_RELAY_URLS_USIZE {
            return Err(P2pError::InvalidSettings(format!(
                "at most {MAX_RELAY_URLS} relay URLs are allowed"
            )));
        }
        for relay in &self.private_relay_urls {
            if relay.trim() != relay || relay.chars().any(char::is_control) {
                return Err(P2pError::InvalidSettings(
                    "relay URL must not contain leading/trailing whitespace or control characters"
                        .to_owned(),
                ));
            }
            let _ = validate_relay_url(relay)?;
            if matches!(self.relay_mode, RelayMode::PrivateOnly | RelayMode::Custom) {
                let _ = validate_private_relay_url(relay)?;
            }
        }
        if self.rendezvous_peers.len() > MAX_RENDEZVOUS_PEERS_USIZE {
            return Err(P2pError::InvalidSettings(format!(
                "at most {MAX_RENDEZVOUS_PEERS} rendezvous peers are allowed"
            )));
        }
        for peer in &self.rendezvous_peers {
            if peer.trim() != peer || peer.chars().any(char::is_control) {
                return Err(P2pError::InvalidSettings(
                    "rendezvous peer must not contain whitespace or control characters".to_owned(),
                ));
            }
            let _ = normalize_endpoint_id(peer).map_err(|_| {
                P2pError::InvalidSettings(
                    "rendezvous peer must be a valid 64-hex endpoint id".to_owned(),
                )
            })?;
        }
        match self.relay_mode {
            RelayMode::PrivateOnly => {
                if self.discovery_mode.is_ambient() {
                    return Err(P2pError::PolicyViolation(format!(
                        "private-only relay mode refuses ambient discovery ({})",
                        self.discovery_mode.as_str()
                    )));
                }
                if self.private_relay_urls.is_empty() {
                    return Err(P2pError::PolicyViolation(
                        "private-only relay mode requires at least one private relay URL"
                            .to_owned(),
                    ));
                }
            }
            RelayMode::Custom => {
                if self.private_relay_urls.is_empty() {
                    return Err(P2pError::InvalidSettings(
                        "custom relay mode requires at least one relay URL".to_owned(),
                    ));
                }
            }
            RelayMode::Default => {}
        }
        if self.discovery_mode == DiscoveryMode::PrivateRendezvous
            && self.rendezvous_peers.is_empty()
        {
            return Err(P2pError::InvalidSettings(
                "private-rendezvous discovery requires at least one rendezvous peer".to_owned(),
            ));
        }
        Ok(())
    }

    /// Check whether `url` is allowed by the current relay allowlist.
    pub fn validate_relay_url_allowed(&self, url: &str) -> Result<(), P2pError> {
        let normalized = if matches!(self.relay_mode, RelayMode::PrivateOnly | RelayMode::Custom) {
            validate_private_relay_url(url)?
        } else {
            validate_relay_url(url)?
        };
        if matches!(self.relay_mode, RelayMode::PrivateOnly | RelayMode::Custom)
            && !self
                .private_relay_urls
                .iter()
                .any(|allowed| validate_relay_url(allowed).is_ok_and(|entry| entry == normalized))
        {
            return Err(P2pError::PolicyViolation(format!(
                "relay URL {normalized} is not in the configured private relay allowlist"
            )));
        }
        Ok(())
    }
}

/// Complete persisted desktop/mobile P2P sync state for one workspace.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct P2pSyncState {
    pub format: String,
    pub version: u32,
    pub local_endpoint_id: String,
    pub vault_id: String,
    pub settings: P2pSyncSettings,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendezvous_url: Option<String>,
    #[serde(default)]
    pub peers: Vec<PeerTrustEntry>,
    #[serde(default)]
    pub last_sync_outcome: Option<String>,
}

impl P2pSyncState {
    /// Fresh default P2P state bound to `local_endpoint_id` and `vault_id`.
    pub fn fresh(local_endpoint_id: String, vault_id: String) -> Result<Self, P2pError> {
        Ok(Self {
            format: P2P_STATE_FORMAT.to_owned(),
            version: P2P_STATE_VERSION,
            local_endpoint_id: normalize_endpoint_id(&local_endpoint_id)?,
            vault_id: validate_vault_id(&vault_id)?,
            settings: P2pSyncSettings::default(),
            rendezvous_url: None,
            peers: Vec::new(),
            last_sync_outcome: None,
        })
    }

    /// Validate settings and all stored peer entries.
    pub fn validate(&self) -> Result<(), P2pError> {
        if self.format != P2P_STATE_FORMAT || self.version != P2P_STATE_VERSION {
            return Err(P2pError::InvalidSettings(
                "unsupported P2P sync state format or version".to_owned(),
            ));
        }
        let _ = normalize_endpoint_id(&self.local_endpoint_id)?;
        let _ = validate_vault_id(&self.vault_id)?;
        self.settings.validate()?;
        if let Some(url) = self.rendezvous_url.as_deref() {
            if url.trim() != url || url.chars().any(char::is_control) {
                return Err(P2pError::InvalidSettings(
                    "rendezvous URL must not contain whitespace or control characters".to_owned(),
                ));
            }
            let _ = validate_private_relay_url(url)?;
        }
        if self.peers.len() > MAX_ENROLLED_PEERS_USIZE {
            return Err(P2pError::InvalidSettings(format!(
                "peer count exceeds maximum ({MAX_ENROLLED_PEERS})"
            )));
        }
        let mut seen = std::collections::BTreeSet::new();
        for peer in &self.peers {
            let id = normalize_endpoint_id(&peer.peer_id)?;
            if !seen.insert(id) {
                return Err(P2pError::PeerConflict(
                    "duplicate peer_id in store".to_owned(),
                ));
            }
            let _ = validate_label(&peer.label)?;
            let _ = normalize_scopes(peer.scopes.clone())?;
        }
        Ok(())
    }

    /// Replace P2P settings after fail-closed validation.
    pub fn update_settings(&mut self, settings: P2pSyncSettings) -> Result<(), P2pError> {
        let normalized = P2pSyncSettings {
            discovery_mode: settings.discovery_mode,
            relay_mode: settings.relay_mode,
            private_relay_urls: normalize_relay_urls(settings.private_relay_urls)?,
            rendezvous_peers: normalize_endpoint_ids(settings.rendezvous_peers)?,
        };
        normalized.validate()?;
        self.settings = normalized;
        Ok(())
    }

    /// Validate and set (or clear when empty/`None`) the optional private rendezvous URL.
    pub fn set_rendezvous_url(&mut self, url: Option<&str>) -> Result<(), P2pError> {
        match url.map(str::trim).filter(|value| !value.is_empty()) {
            Some(raw) => {
                let normalized = validate_private_relay_url(raw)?;
                self.rendezvous_url = Some(normalized);
            }
            None => {
                self.rendezvous_url = None;
            }
        }
        Ok(())
    }

    /// Issue a new pairing ticket for this local endpoint and vault without
    /// embedding any secret key material.
    pub fn issue_pairing_ticket(
        &self,
        scopes: Vec<String>,
        now_epoch_secs: i64,
        ttl_secs: i64,
    ) -> Result<PairingTicket, P2pError> {
        self.settings.validate()?;
        if ttl_secs <= 0 || ttl_secs > MAX_TICKET_TTL_SECS {
            return Err(P2pError::MalformedTicket(format!(
                "ticket TTL must be between 1 and {MAX_TICKET_TTL_SECS} seconds"
            )));
        }
        let expires_at = now_epoch_secs
            .checked_add(ttl_secs)
            .ok_or_else(|| P2pError::MalformedTicket("ticket expiry overflows".to_owned()))?;
        let relay_urls = match self.settings.relay_mode {
            RelayMode::PrivateOnly | RelayMode::Custom => self.settings.private_relay_urls.clone(),
            RelayMode::Default => Vec::new(),
        };
        PairingTicket::new(
            &self.local_endpoint_id,
            &self.vault_id,
            scopes,
            self.settings.discovery_mode,
            relay_urls,
            expires_at,
        )
    }

    /// Enroll a peer from a validated [`PairingTicket`].
    ///
    /// Refuses duplicate enrollment (especially of a revoked peer) and
    /// enforces [`MAX_ENROLLED_PEERS`].
    pub fn enroll_peer(
        &mut self,
        ticket: &PairingTicket,
        label: &str,
        authority: PeerAuthority,
        current_forget_generation: u64,
    ) -> Result<&PeerTrustEntry, P2pError> {
        if self.peers.len() >= MAX_ENROLLED_PEERS_USIZE {
            return Err(P2pError::PeerConflict(format!(
                "maximum enrolled peer limit ({MAX_ENROLLED_PEERS}) reached"
            )));
        }
        if validate_vault_id(&ticket.vault_id)? != self.vault_id {
            return Err(P2pError::CrossVaultTicket);
        }
        let peer_id = normalize_endpoint_id(&ticket.endpoint_id)?;
        if peer_id == self.local_endpoint_id {
            return Err(P2pError::PeerConflict(
                "cannot enroll this device's own endpoint id".to_owned(),
            ));
        }
        if let Some(existing) = self.peers.iter().find(|entry| entry.peer_id == peer_id) {
            return Err(P2pError::PeerConflict(if existing.revoked {
                "peer was previously revoked; revoked peers cannot be silently re-enrolled"
                    .to_owned()
            } else {
                "peer is already enrolled".to_owned()
            }));
        }
        let clean_label = validate_label(label)?;
        let scopes = normalize_scopes(ticket.scopes.clone())?;
        self.peers.push(PeerTrustEntry {
            peer_id,
            label: clean_label,
            scopes,
            authority,
            revoked: false,
            last_synced_revision: None,
            forget_barrier_generation: current_forget_generation,
        });
        self.peers
            .last()
            .ok_or_else(|| P2pError::Io("peer entry missing after insert".to_owned()))
    }

    /// Monotonically attenuate an active peer's scopes and/or authority.
    ///
    /// Widening scopes, escalating authority, or modifying a revoked peer is
    /// refused fail-closed.
    pub fn attenuate_peer(
        &mut self,
        peer_id: &str,
        new_scopes: Vec<String>,
        new_authority: PeerAuthority,
    ) -> Result<&PeerTrustEntry, P2pError> {
        let normalized_id = normalize_endpoint_id(peer_id)?;
        let normalized_scopes = normalize_scopes(new_scopes)?;
        let entry = self
            .peers
            .iter_mut()
            .find(|peer| peer.peer_id == normalized_id)
            .ok_or_else(|| P2pError::PeerNotFound(normalized_id.clone()))?;
        if entry.revoked {
            return Err(P2pError::PeerConflict(
                "cannot attenuate a revoked peer".to_owned(),
            ));
        }
        if !entry.authority.can_attenuate_to(new_authority) {
            return Err(P2pError::PolicyViolation(format!(
                "cannot escalate peer authority from {} to {}",
                entry.authority.label(),
                new_authority.label()
            )));
        }
        for scope in &normalized_scopes {
            if !entry.scopes.iter().any(|existing| existing == scope) {
                return Err(P2pError::OverScopedTicket(format!(
                    "attenuation cannot add scope {scope}"
                )));
            }
        }
        entry.scopes = normalized_scopes;
        entry.authority = new_authority;
        Ok(entry)
    }

    /// Revoke a peer and record the current erasure/forget barrier generation.
    pub fn revoke_peer(
        &mut self,
        peer_id: &str,
        current_forget_generation: u64,
    ) -> Result<&PeerTrustEntry, P2pError> {
        let normalized_id = normalize_endpoint_id(peer_id)?;
        let entry = self
            .peers
            .iter_mut()
            .find(|peer| peer.peer_id == normalized_id)
            .ok_or_else(|| P2pError::PeerNotFound(normalized_id.clone()))?;
        entry.revoked = true;
        entry.forget_barrier_generation = current_forget_generation;
        Ok(entry)
    }

    /// Grant an explicit scope to an active enrolled peer, enforcing bounds and
    /// refusing revoked peers or wildcard/malformed scopes.
    pub fn grant_peer_scope(
        &mut self,
        peer_id: &str,
        scope: &str,
    ) -> Result<&PeerTrustEntry, P2pError> {
        let normalized_id = normalize_endpoint_id(peer_id)?;
        let valid_scope = validate_single_scope(scope)?;
        let entry = self
            .peers
            .iter_mut()
            .find(|peer| peer.peer_id == normalized_id)
            .ok_or_else(|| P2pError::PeerNotFound(normalized_id.clone()))?;
        if entry.revoked {
            return Err(P2pError::PeerConflict(
                "cannot grant scope to a revoked peer".to_owned(),
            ));
        }
        if entry.scopes.iter().any(|existing| existing == &valid_scope) {
            return Ok(entry);
        }
        if entry.scopes.len() >= MAX_TICKET_SCOPES_USIZE {
            return Err(P2pError::OverScopedTicket(format!(
                "at most {MAX_TICKET_SCOPES} scopes are allowed per peer"
            )));
        }
        entry.scopes.push(valid_scope);
        Ok(entry)
    }

    /// Revoke one explicit scope from an active enrolled peer.
    ///
    /// Refuses removing a peer's last remaining scope so trust entries never
    /// become empty; revoke or remove the peer instead.
    pub fn revoke_peer_scope(
        &mut self,
        peer_id: &str,
        scope: &str,
    ) -> Result<&PeerTrustEntry, P2pError> {
        let normalized_id = normalize_endpoint_id(peer_id)?;
        let valid_scope = validate_single_scope(scope)?;
        let entry = self
            .peers
            .iter_mut()
            .find(|peer| peer.peer_id == normalized_id)
            .ok_or_else(|| P2pError::PeerNotFound(normalized_id.clone()))?;
        if entry.revoked {
            return Err(P2pError::PeerConflict(
                "cannot modify scopes on a revoked peer".to_owned(),
            ));
        }
        let Some(position) = entry
            .scopes
            .iter()
            .position(|existing| existing == &valid_scope)
        else {
            return Err(P2pError::PeerNotFound(format!(
                "scope {valid_scope} is not granted to peer"
            )));
        };
        if entry.scopes.len() <= 1 {
            return Err(P2pError::OverScopedTicket(
                "cannot revoke the peer's last remaining scope; revoke or remove the peer instead"
                    .to_owned(),
            ));
        }
        let _ = entry.scopes.remove(position);
        Ok(entry)
    }

    /// Remove an active peer trust entry from this workspace's local trust table.
    ///
    /// Revoked peers cannot be removed so their revocation tombstone and
    /// `forget_barrier_generation` are preserved against silent re-enrollment.
    pub fn remove_peer(&mut self, peer_id: &str) -> Result<PeerTrustEntry, P2pError> {
        let normalized_id = normalize_endpoint_id(peer_id)?;
        let Some(position) = self
            .peers
            .iter()
            .position(|peer| peer.peer_id == normalized_id)
        else {
            return Err(P2pError::PeerNotFound(normalized_id));
        };
        if self.peers.get(position).is_some_and(|peer| peer.revoked) {
            return Err(P2pError::PeerConflict(
                "cannot remove a revoked peer; revocation tombstone and forget-barrier generation must be retained"
                    .to_owned(),
            ));
        }
        Ok(self.peers.remove(position))
    }

    /// Build a zero-secret dry-run CLI invocation vector for
    /// `mneme sync ping <root> --peer <endpoint_id> ...`, honoring
    /// `PrivateOnly` confinement, custom relays, and private rendezvous
    /// settings without emitting any secret key material.
    pub fn build_ping_cli_command(
        &self,
        workspace_root: &std::path::Path,
        peer: &PeerTrustEntry,
    ) -> Result<Vec<String>, P2pError> {
        self.settings.validate()?;
        if peer.revoked {
            return Err(P2pError::PeerConflict(
                "cannot build ping command for a revoked peer".to_owned(),
            ));
        }
        let peer_id = normalize_endpoint_id(&peer.peer_id)?;
        let root = validate_workspace_root_arg(workspace_root)?;
        let mut args = Vec::with_capacity(24);
        args.push("mneme".to_owned());
        args.push("sync".to_owned());
        args.push("ping".to_owned());
        args.push(root);
        args.push("--peer".to_owned());
        args.push(peer_id);
        append_transport_cli_flags(&mut args, &self.settings, true)?;
        Ok(args)
    }

    /// Build a zero-secret dry-run CLI invocation vector for
    /// `mneme sync ticket mint <root> --scope ...`, honoring `PrivateOnly`
    /// confinement, discovery, and relay settings without emitting any secret
    /// key material.
    pub fn build_ticket_cli_command(
        &self,
        workspace_root: &std::path::Path,
        scopes: &[String],
    ) -> Result<Vec<String>, P2pError> {
        self.settings.validate()?;
        let normalized_scopes = normalize_scopes(scopes.to_vec())?;
        let root = validate_workspace_root_arg(workspace_root)?;
        let mut args = Vec::with_capacity(24);
        args.push("mneme".to_owned());
        args.push("sync".to_owned());
        args.push("ticket".to_owned());
        args.push("mint".to_owned());
        args.push(root);
        for scope in normalized_scopes {
            args.push("--scope".to_owned());
            args.push(scope);
        }
        append_transport_cli_flags(&mut args, &self.settings, false)?;
        Ok(args)
    }

    /// Record the latest sync outcome and update a peer's revision and
    /// forget-barrier generation when `peer_id` is supplied.
    pub fn record_sync_outcome(
        &mut self,
        peer_id: Option<&str>,
        revision: Option<&str>,
        forget_generation: u64,
        summary: &str,
    ) {
        let clean: String = summary
            .trim()
            .chars()
            .filter(|character| !character.is_control())
            .take(MAX_OUTCOME_CHARS)
            .collect();
        if !clean.is_empty() && !contains_secret_marker(&clean) {
            self.last_sync_outcome = Some(clean);
        }
        if let Some(peer_id) = peer_id
            && let Ok(normalized) = normalize_endpoint_id(peer_id)
            && let Some(entry) = self
                .peers
                .iter_mut()
                .find(|peer| peer.peer_id == normalized && !peer.revoked)
        {
            if let Some(rev) = revision {
                let clean_rev: String = rev
                    .trim()
                    .chars()
                    .filter(|character| !character.is_control())
                    .take(MAX_REVISION_CHARS)
                    .collect();
                if !clean_rev.is_empty() && !contains_secret_marker(&clean_rev) {
                    entry.last_synced_revision = Some(clean_rev);
                }
            }
            entry.forget_barrier_generation =
                entry.forget_barrier_generation.max(forget_generation);
        }
    }

    /// Build the live status and forget-barrier propagation summary.
    #[must_use]
    pub fn status_summary(
        &self,
        workspace_root: &std::path::Path,
        scope: &str,
        current_erasure_generation: u64,
        pending_three_way_conflicts: u32,
        pending_total_conflicts: u32,
        auto_merged_count: u32,
    ) -> SyncStatusSummary {
        let mut enrolled_peers = 0u32;
        let mut active_peers = 0u32;
        let mut revoked_peers = 0u32;
        let mut peers_behind_forget_barrier = 0u32;
        let mut first_active_peer: Option<&PeerTrustEntry> = None;

        for peer in &self.peers {
            enrolled_peers = enrolled_peers.saturating_add(1);
            if peer.revoked {
                revoked_peers = revoked_peers.saturating_add(1);
            } else {
                active_peers = active_peers.saturating_add(1);
                if first_active_peer.is_none() {
                    first_active_peer = Some(peer);
                }
                if peer.forget_barrier_generation < current_erasure_generation {
                    peers_behind_forget_barrier = peers_behind_forget_barrier.saturating_add(1);
                }
            }
        }

        let first_active_peer_id = first_active_peer.map(|peer| peer.peer_id.as_str());
        let doctor_command = build_cli_command(
            SyncCliAction::Doctor,
            workspace_root,
            scope,
            &self.settings,
            first_active_peer_id,
        )
        .ok();
        let serve_command = build_cli_command(
            SyncCliAction::Serve,
            workspace_root,
            scope,
            &self.settings,
            None,
        )
        .ok();
        let pull_command = first_active_peer_id.and_then(|peer| {
            build_cli_command(
                SyncCliAction::Pull,
                workspace_root,
                scope,
                &self.settings,
                Some(peer),
            )
            .ok()
        });
        let ping_command = first_active_peer
            .and_then(|peer| self.build_ping_cli_command(workspace_root, peer).ok());
        let ticket_command = self
            .build_ticket_cli_command(workspace_root, &[scope.to_owned()])
            .ok();

        SyncStatusSummary {
            local_endpoint_id: self.local_endpoint_id.clone(),
            vault_id: self.vault_id.clone(),
            enrolled_peers,
            active_peers,
            revoked_peers,
            pending_three_way_conflicts,
            pending_total_conflicts,
            auto_merged_count,
            current_erasure_generation,
            peers_behind_forget_barrier,
            last_sync_outcome: self
                .last_sync_outcome
                .clone()
                .unwrap_or_else(|| "No P2P sync recorded yet".to_owned()),
            discovery_mode: self.settings.discovery_mode,
            relay_mode: self.settings.relay_mode,
            doctor_command,
            serve_command,
            pull_command,
            ping_command,
            ticket_command,
        }
    }
}
