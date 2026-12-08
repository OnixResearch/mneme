//! Fail-closed peer allowlist and capability verification for the Iroh QUIC
//! Streamable HTTP MCP transport.
//!
//! Every incoming request is gated by the peer's TLS-authenticated Ed25519
//! [`iroh::EndpointId`] (`connection.remote_id()`), never by caller-supplied
//! headers or JSON identity/scope fields. Authorization either admits a peer
//! via the live [`mneme_sync::PeerAllowlist`] or verifies an attenuated,
//! time-bounded, revocable [`mneme_sync::CapabilityToken`] carried in a single
//! `X-Mneme-Capability` header. Presenting an invalid, expired, revoked,
//! wrong-presenter, or out-of-scope capability token always fails closed even
//! when the peer appears on the allowlist.

/// Header carrying one base64url-encoded UTF-8 JSON [`mneme_sync::CapabilityToken`].
pub(super) const CAPABILITY_HEADER: &str = "x-mneme-capability";

/// Maximum persisted allowlist policy file bytes (mirrors `mneme-sync`).
const MAX_ALLOWLIST_FILE_BYTES: u64 = 256 * 1024;

/// Maximum capability token bytes accepted in `X-Mneme-Capability`.
const MAX_CAPABILITY_TOKEN_BYTES: usize = 64 * 1024;

/// Marker written after initial disk policy files are created, matching `mneme-sync`.
const POLICY_INITIALIZED_FILE: &str = ".policy-initialized";

/// Why an authorization check refused a request before routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum AuthRefusal {
    /// Malformed or duplicate security header (`400 Bad Request`).
    BadRequest(&'static str),
    /// Unauthorized peer, expired/revoked/forged token, or disallowed scope (`403 Forbidden`).
    Forbidden(&'static str),
    /// Durable policy files could not be read or verified (`503 Service Unavailable`).
    PolicyUnavailable(&'static str),
}

impl AuthRefusal {
    pub(super) const fn status(self) -> u16 {
        match self {
            Self::BadRequest(_) => 400,
            Self::Forbidden(_) => 403,
            Self::PolicyUnavailable(_) => 503,
        }
    }

    pub(super) const fn detail(self) -> &'static str {
        match self {
            Self::BadRequest(detail)
            | Self::Forbidden(detail)
            | Self::PolicyUnavailable(detail) => detail,
        }
    }
}

/// Effective authorization computed for one Iroh QUIC request.
pub(super) struct PeerGrant {
    pub(super) scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
    pub(super) access: super::super::mcp::Access,
    pub(super) token: Option<mneme_sync::CapabilityToken>,
}

/// Live allowlist and revocation source checked on every authorization decision.
#[derive(Clone)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(super) enum LivePolicy {
    /// In-memory shared policy (used in unit tests).
    #[cfg(test)]
    InMemory {
        allowlist: mneme_sync::SharedAllowlist,
        revocations: mneme_sync::SharedRevocationSet,
    },
    /// Disk-backed policy reloaded from `SyncPaths` on every authorization check.
    Durable(std::sync::Arc<DiskPolicy>),
}

impl LivePolicy {
    /// Open or initialize a disk-backed live policy under `paths`, optionally
    /// merging an additional `--revocations` file on every authorization check.
    pub(super) fn open_durable(
        paths: &mneme_sync::SyncPaths,
        extra_revocations: Option<&std::path::Path>,
    ) -> Result<Self, super::super::DaemonError> {
        let policy = DiskPolicy::open(paths, extra_revocations)?;
        Ok(Self::Durable(std::sync::Arc::new(policy)))
    }

    /// Snapshot the current peer allowlist and convergent revocation set.
    fn snapshot(
        &self,
    ) -> Result<(mneme_sync::PeerAllowlist, mneme_sync::RevocationSet), AuthRefusal> {
        match self {
            #[cfg(test)]
            Self::InMemory {
                allowlist,
                revocations,
            } => {
                let peers = allowlist
                    .snapshot()
                    .map_err(|_| AuthRefusal::PolicyUnavailable("peer allowlist unavailable"))?;
                let revs = revocations
                    .snapshot()
                    .map_err(|_| AuthRefusal::PolicyUnavailable("revocation set unavailable"))?;
                Ok((peers, revs))
            }
            Self::Durable(disk) => disk.snapshot(),
        }
    }
}

#[derive(Default)]
struct DiskPolicyCache {
    peer_bytes: Vec<u8>,
    revocation_bytes: Vec<u8>,
    extra_revocation_bytes: Vec<u8>,
    peers: mneme_sync::PeerAllowlist,
}

/// Disk-backed live policy mirroring `mneme-sync`'s fail-closed reload semantics.
pub(super) struct DiskPolicy {
    peers_path: std::path::PathBuf,
    revocations_path: std::path::PathBuf,
    extra_revocations_path: Option<std::path::PathBuf>,
    revocations: mneme_sync::SharedRevocationSet,
    cache: std::sync::Mutex<DiskPolicyCache>,
}

impl DiskPolicy {
    fn open(
        paths: &mneme_sync::SyncPaths,
        extra_revocations: Option<&std::path::Path>,
    ) -> Result<Self, super::super::DaemonError> {
        let _lock = paths.lock_policy().map_err(|error| {
            super::super::DaemonError::new(format!("lock sync policy: {error}"))
        })?;
        let peers_path = paths.allowlist_path();
        let revocations_path = paths.revocations_path();
        let initialized_path = paths.state_dir.join(POLICY_INITIALIZED_FILE);
        let is_initialized = path_exists(&initialized_path)?;
        if !is_initialized {
            if !path_exists(&peers_path)? {
                mneme_sync::PeerAllowlist::new()
                    .save(&peers_path)
                    .map_err(|error| {
                        super::super::DaemonError::new(format!("init peer allowlist: {error}"))
                    })?;
            }
            if !path_exists(&revocations_path)? {
                mneme_sync::RevocationSet::new()
                    .save(&revocations_path)
                    .map_err(|error| {
                        super::super::DaemonError::new(format!("init revocations: {error}"))
                    })?;
            }
        }
        let extra_revocations_path = extra_revocations
            .filter(|path| *path != revocations_path.as_path())
            .map(std::path::Path::to_path_buf);
        let policy = Self {
            peers_path,
            revocations_path,
            extra_revocations_path,
            revocations: mneme_sync::SharedRevocationSet::default(),
            cache: std::sync::Mutex::new(DiskPolicyCache::default()),
        };
        policy.snapshot().map_err(|refusal| {
            super::super::DaemonError::new(format!(
                "load sync policy in {}: {}",
                paths.state_dir.display(),
                refusal.detail()
            ))
        })?;
        if !is_initialized {
            write_marker(&initialized_path)?;
        }
        Ok(policy)
    }

    fn snapshot(
        &self,
    ) -> Result<(mneme_sync::PeerAllowlist, mneme_sync::RevocationSet), AuthRefusal> {
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| AuthRefusal::PolicyUnavailable("sync policy lock poisoned"))?;
        let peer_read = read_regular_bounded(&self.peers_path, MAX_ALLOWLIST_FILE_BYTES)
            .map_err(|_| AuthRefusal::PolicyUnavailable("peer allowlist policy unreadable"))?;
        let rev_read =
            read_regular_bounded(&self.revocations_path, mneme_sync::MAX_REVOCATION_SET_BYTES)
                .map_err(|_| AuthRefusal::PolicyUnavailable("revocation policy unreadable"))?;
        if peer_read.is_empty() || peer_read != cache.peer_bytes {
            let parsed = parse_allowlist_bytes(&peer_read)
                .map_err(|_| AuthRefusal::PolicyUnavailable("peer allowlist policy invalid"))?;
            cache.peers = parsed;
            cache.peer_bytes = peer_read;
        }
        if rev_read.is_empty() || rev_read != cache.revocation_bytes {
            let incoming = parse_revocation_bytes(&rev_read)
                .map_err(|_| AuthRefusal::PolicyUnavailable("revocation policy invalid"))?;
            self.revocations
                .merge_tombstones(&incoming)
                .map_err(|_| AuthRefusal::PolicyUnavailable("revocation signature invalid"))?;
            cache.revocation_bytes = rev_read;
        }
        if let Some(extra_path) = self.extra_revocations_path.as_deref() {
            let extra_read = read_regular_bounded(extra_path, mneme_sync::MAX_REVOCATION_SET_BYTES)
                .map_err(|_| AuthRefusal::PolicyUnavailable("revocation policy unreadable"))?;
            if extra_read.is_empty() || extra_read != cache.extra_revocation_bytes {
                let incoming = parse_revocation_bytes(&extra_read)
                    .map_err(|_| AuthRefusal::PolicyUnavailable("revocation policy invalid"))?;
                self.revocations
                    .merge_tombstones(&incoming)
                    .map_err(|_| AuthRefusal::PolicyUnavailable("revocation signature invalid"))?;
                cache.extra_revocation_bytes = extra_read;
            }
        }
        let peers = cache.peers.clone();
        drop(cache);
        let revocations = self
            .revocations
            .snapshot()
            .map_err(|_| AuthRefusal::PolicyUnavailable("revocation set unavailable"))?;
        Ok((peers, revocations))
    }
}

/// Fail-closed request authorizer bound to one Iroh MCP endpoint.
#[derive(Clone)]
pub(super) struct Authorizer {
    vault_id: String,
    endpoint_scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
    trusted_roots: std::collections::BTreeSet<iroh::EndpointId>,
    require_capability: bool,
    policy: LivePolicy,
    clock: std::sync::Arc<dyn mneme_store::Clock>,
}

impl Authorizer {
    pub(super) fn new(
        vault_id: String,
        endpoint_scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
        trusted_roots: std::collections::BTreeSet<iroh::EndpointId>,
        require_capability: bool,
        policy: LivePolicy,
        clock: std::sync::Arc<dyn mneme_store::Clock>,
    ) -> Self {
        debug_assert!(!vault_id.trim().is_empty(), "vault_id is non-empty");
        debug_assert!(
            !endpoint_scopes.is_empty(),
            "iroh endpoint serves at least one scope"
        );
        Self {
            vault_id,
            endpoint_scopes,
            trusted_roots,
            require_capability,
            policy,
            clock,
        }
    }

    pub(super) fn clock(&self) -> &dyn mneme_store::Clock {
        &*self.clock
    }

    /// Authorize one incoming HTTP request from TLS-authenticated `remote`.
    pub(super) fn authorize_request(
        &self,
        remote: iroh::EndpointId,
        headers: &[(String, String)],
    ) -> Result<PeerGrant, AuthRefusal> {
        let mut cap_headers = headers
            .iter()
            .filter(|(name, _)| name == CAPABILITY_HEADER)
            .map(|(_, value)| value.as_str());
        let first = cap_headers.next();
        if cap_headers.next().is_some() {
            return Err(AuthRefusal::BadRequest(
                "duplicate X-Mneme-Capability header",
            ));
        }
        let (peers, revocations) = self.policy.snapshot()?;
        if let Some(raw_token) = first {
            return self.authorize_with_capability(remote, raw_token, &revocations);
        }
        if self.require_capability {
            return Err(AuthRefusal::Forbidden("capability token required"));
        }
        self.authorize_allowlisted(remote, &peers)
    }

    /// Re-verify an active SSE stream's peer authorization before emitting another event.
    pub(super) fn recheck_live(
        &self,
        remote: iroh::EndpointId,
        token: Option<&mneme_sync::CapabilityToken>,
    ) -> bool {
        let Ok((peers, revocations)) = self.policy.snapshot() else {
            return false;
        };
        match token {
            Some(token) => self
                .verify_token_scopes(remote, token, &revocations)
                .is_ok_and(|(scopes, _)| !scopes.is_empty()),
            None if self.require_capability => false,
            None => self.authorize_allowlisted(remote, &peers).is_ok(),
        }
    }

    fn authorize_allowlisted(
        &self,
        remote: iroh::EndpointId,
        peers: &mneme_sync::PeerAllowlist,
    ) -> Result<PeerGrant, AuthRefusal> {
        if !peers.is_allowed(remote) {
            return Err(AuthRefusal::Forbidden("peer is not authorized"));
        }
        let scopes: std::collections::BTreeSet<mneme_core::ScopeId> = self
            .endpoint_scopes
            .iter()
            .filter(|scope| peers.allows_scope(remote, scope))
            .cloned()
            .collect();
        if scopes.is_empty() {
            return Err(AuthRefusal::Forbidden(
                "peer is not authorized for any endpoint scope",
            ));
        }
        Ok(PeerGrant {
            scopes,
            access: super::super::mcp::Access::ReadWrite,
            token: None,
        })
    }

    fn authorize_with_capability(
        &self,
        remote: iroh::EndpointId,
        raw_token: &str,
        revocations: &mneme_sync::RevocationSet,
    ) -> Result<PeerGrant, AuthRefusal> {
        let token = decode_capability_header(raw_token)?;
        let (scopes, access) = self.verify_token_scopes(remote, &token, revocations)?;
        if scopes.is_empty() {
            return Err(AuthRefusal::Forbidden("capability denied"));
        }
        Ok(PeerGrant {
            scopes,
            access,
            token: Some(token),
        })
    }

    fn verify_token_scopes(
        &self,
        remote: iroh::EndpointId,
        token: &mneme_sync::CapabilityToken,
        revocations: &mneme_sync::RevocationSet,
    ) -> Result<
        (
            std::collections::BTreeSet<mneme_core::ScopeId>,
            super::super::mcp::Access,
        ),
        AuthRefusal,
    > {
        let now_secs = mneme_sync::timestamp_to_epoch_secs(self.clock.now())
            .map_err(|_| AuthRefusal::PolicyUnavailable("system clock before unix epoch"))?;
        let mut allowed_scopes = std::collections::BTreeSet::new();
        let mut can_write = false;
        let mut last_revoked = false;
        for scope in &self.endpoint_scopes {
            let req = mneme_sync::VerificationRequest {
                token,
                presenter: remote,
                vault_id: &self.vault_id,
                scope,
                required_authority: mneme_sync::CapabilityAuthority::ReadOnly,
                now_secs,
                trusted_roots: &self.trusted_roots,
                revocations,
            };
            match mneme_sync::verify_capability(&req) {
                Ok(verified) => {
                    if verified
                        .authority
                        .permits(mneme_sync::CapabilityAuthority::SyncPush)
                    {
                        can_write = true;
                    }
                    allowed_scopes.insert(scope.clone());
                }
                Err(mneme_sync::Failure::CapabilityRevoked { .. }) => {
                    last_revoked = true;
                }
                Err(_) => {}
            }
        }
        if allowed_scopes.is_empty() {
            let reason = if last_revoked {
                "capability revoked"
            } else {
                "capability denied"
            };
            return Err(AuthRefusal::Forbidden(reason));
        }
        let access = if can_write {
            super::super::mcp::Access::ReadWrite
        } else {
            super::super::mcp::Access::ReadOnly
        };
        Ok((allowed_scopes, access))
    }
}

/// Encode `token` as an unpadded RFC 4648 base64url JSON string suitable for
/// the `X-Mneme-Capability` HTTP header.
pub(super) fn encode_capability_header(
    token: &mneme_sync::CapabilityToken,
) -> Result<String, super::super::DaemonError> {
    let bytes = serde_json::to_vec(token)
        .map_err(|error| super::super::DaemonError::new(format!("encode capability: {error}")))?;
    if bytes.len() > MAX_CAPABILITY_TOKEN_BYTES {
        return Err(super::super::DaemonError::new(
            "capability token exceeds maximum size",
        ));
    }
    Ok(base64url_encode(&bytes))
}

/// Decode one `X-Mneme-Capability` header value (base64url of UTF-8 JSON).
pub(super) fn decode_capability_header(
    value: &str,
) -> Result<mneme_sync::CapabilityToken, AuthRefusal> {
    let bytes = base64url_decode(value, MAX_CAPABILITY_TOKEN_BYTES)
        .map_err(|_| AuthRefusal::BadRequest("malformed X-Mneme-Capability header"))?;
    let text = std::str::from_utf8(&bytes)
        .map_err(|_| AuthRefusal::BadRequest("X-Mneme-Capability is not valid UTF-8"))?;
    let unique = super::super::protocol::parse_unique(text)
        .map_err(|_| AuthRefusal::BadRequest("malformed capability JSON"))?;
    let token: mneme_sync::CapabilityToken = serde_json::from_value(unique)
        .map_err(|_| AuthRefusal::BadRequest("invalid capability token document"))?;
    if token.schema != mneme_sync::CAPABILITY_SCHEMA {
        return Err(AuthRefusal::Forbidden("unsupported capability schema"));
    }
    Ok(token)
}

/// RFC 4648 URL-safe base64 encoding without padding.
pub(super) fn base64url_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(input.len().div_ceil(3).saturating_mul(4));
    for chunk in input.chunks(3) {
        let b0 = usize::from(chunk[0]);
        let b1 = usize::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = usize::from(chunk.get(2).copied().unwrap_or(0));
        out.push(char::from(TABLE[b0 >> 2]));
        out.push(char::from(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)]));
        if chunk.len() > 1 {
            out.push(char::from(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)]));
        }
        if chunk.len() > 2 {
            out.push(char::from(TABLE[b2 & 0x3f]));
        }
    }
    out
}

/// Strict RFC 4648 URL-safe base64 decoding (padded or unpadded), bounded to
/// `max_decoded_bytes` before allocation.
pub(super) fn base64url_decode(
    input: &str,
    max_decoded_bytes: usize,
) -> Result<Vec<u8>, &'static str> {
    if input.is_empty() {
        return Err("empty base64url");
    }
    let bytes = input.as_bytes();
    let stripped = match bytes {
        [rest @ .., b'=', b'='] => {
            if !bytes.len().is_multiple_of(4) {
                return Err("misaligned padding");
            }
            rest
        }
        [rest @ .., b'='] => {
            if !bytes.len().is_multiple_of(4) {
                return Err("misaligned padding");
            }
            rest
        }
        _ => bytes,
    };
    let remainder = stripped.len() % 4;
    if remainder == 1 {
        return Err("invalid base64url length");
    }
    let full_groups = stripped.len() / 4;
    let extra_bytes = match remainder {
        0 => 0,
        2 => 1,
        3 => 2,
        _ => return Err("invalid base64url length"),
    };
    let decoded_len = full_groups
        .checked_mul(3)
        .and_then(|n| n.checked_add(extra_bytes))
        .ok_or("base64url length overflow")?;
    if decoded_len > max_decoded_bytes {
        return Err("base64url exceeds maximum decoded size");
    }
    let mut out = Vec::with_capacity(decoded_len);
    for chunk in stripped.chunks(4) {
        let mut vals = [0_u8; 4];
        for (slot, &byte) in vals.iter_mut().zip(chunk.iter()) {
            *slot = decode_base64url_digit(byte).ok_or("invalid base64url character")?;
        }
        match chunk.len() {
            4 => {
                out.push((vals[0] << 2) | (vals[1] >> 4));
                out.push((vals[1] << 4) | (vals[2] >> 2));
                out.push((vals[2] << 6) | vals[3]);
            }
            3 => {
                if vals[2] & 0x03 != 0 {
                    return Err("non-canonical trailing bits");
                }
                out.push((vals[0] << 2) | (vals[1] >> 4));
                out.push((vals[1] << 4) | (vals[2] >> 2));
            }
            2 => {
                if vals[1] & 0x0f != 0 {
                    return Err("non-canonical trailing bits");
                }
                out.push((vals[0] << 2) | (vals[1] >> 4));
            }
            _ => return Err("invalid base64url chunk"),
        }
    }
    debug_assert_eq!(out.len(), decoded_len);
    Ok(out)
}

fn decode_base64url_digit(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn path_exists(path: &std::path::Path) -> Result<bool, super::super::DaemonError> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(super::super::DaemonError::new(format!(
            "inspect {}: {error}",
            path.display()
        ))),
    }
}

fn write_marker(path: &std::path::Path) -> Result<(), super::super::DaemonError> {
    use std::io::Write as _;
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .map_err(|error| {
        super::super::DaemonError::new(format!("create {}: {error}", path.display()))
    })?;
    let mut file = std::fs::File::from(fd);
    file.write_all(b"1\n")
        .and_then(|()| file.sync_all())
        .map_err(|error| {
            super::super::DaemonError::new(format!("write {}: {error}", path.display()))
        })
}

/// Read one regular policy file without following a symlink, bounded to `limit_bytes`.
fn read_regular_bounded(path: &std::path::Path, limit_bytes: u64) -> Result<Vec<u8>, ()> {
    use std::io::Read as _;
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|_| ())?;
    let file = std::fs::File::from(fd);
    let metadata = file.metadata().map_err(|_| ())?;
    if !metadata.file_type().is_file() || metadata.len() > limit_bytes {
        return Err(());
    }
    let mut bytes = Vec::new();
    file.take(limit_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|_| ())?;
    if u64::try_from(bytes.len())
        .ok()
        .is_none_or(|len| len > limit_bytes)
    {
        return Err(());
    }
    Ok(bytes)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AllowlistDoc {
    schema: String,
    peers: Vec<PeerEntryDoc>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PeerEntryDoc {
    node_id: String,
    #[serde(default)]
    label: Option<String>,
    allowance: mneme_sync::ScopeAllowance,
}

fn parse_allowlist_bytes(bytes: &[u8]) -> Result<mneme_sync::PeerAllowlist, ()> {
    const ALLOWLIST_SCHEMA: &str = "mneme.sync-peers.v1";
    let doc: AllowlistDoc = serde_json::from_slice(bytes).map_err(|_| ())?;
    if doc.schema != ALLOWLIST_SCHEMA {
        return Err(());
    }
    let mut list = mneme_sync::PeerAllowlist::new();
    for entry in doc.peers {
        let node_id = mneme_sync::parse_endpoint_id(&entry.node_id).map_err(|_| ())?;
        list.allow(mneme_sync::AllowedPeer {
            node_id,
            label: entry.label,
            allowance: entry.allowance,
        });
    }
    Ok(list)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RevocationSetDoc {
    schema: String,
    tombstones: Vec<mneme_sync::RevocationTombstone>,
}

fn parse_revocation_bytes(bytes: &[u8]) -> Result<Vec<mneme_sync::RevocationTombstone>, ()> {
    let doc: RevocationSetDoc = serde_json::from_slice(bytes).map_err(|_| ())?;
    if doc.schema != mneme_sync::REVOCATION_SET_SCHEMA {
        return Err(());
    }
    Ok(doc.tombstones)
}
