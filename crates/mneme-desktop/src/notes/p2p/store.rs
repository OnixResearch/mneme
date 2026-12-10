//! P2P sync status summary, CLI builders, private file store, and input validation.

use super::*;
use std::io::{Read as _, Write as _};

/// Live sync status and forget-barrier propagation projection for the desktop UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncStatusSummary {
    pub local_endpoint_id: String,
    pub vault_id: String,
    pub enrolled_peers: u32,
    pub active_peers: u32,
    pub revoked_peers: u32,
    pub pending_three_way_conflicts: u32,
    pub pending_total_conflicts: u32,
    pub auto_merged_count: u32,
    pub current_erasure_generation: u64,
    pub peers_behind_forget_barrier: u32,
    pub last_sync_outcome: String,
    pub discovery_mode: DiscoveryMode,
    pub relay_mode: RelayMode,
    pub doctor_command: Option<Vec<String>>,
    pub serve_command: Option<Vec<String>>,
    pub pull_command: Option<Vec<String>>,
    pub ping_command: Option<Vec<String>>,
    pub ticket_command: Option<Vec<String>>,
}

/// Which `mneme sync` subcommand to build an argument vector for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub enum SyncCliAction {
    Doctor,
    Serve,
    Pull,
}

/// Build a zero-secret dry-run CLI invocation vector for `mneme sync doctor`,
/// `serve`, or `pull`, validating `settings` fail-closed first.
pub fn build_cli_command(
    action: SyncCliAction,
    workspace_root: &std::path::Path,
    scope: &str,
    settings: &P2pSyncSettings,
    peer_id: Option<&str>,
) -> Result<Vec<String>, P2pError> {
    settings.validate()?;
    let scope = validate_single_scope(scope)?;
    let root = validate_workspace_root_arg(workspace_root)?;
    let mut args = Vec::with_capacity(24);
    args.push("mneme".to_owned());
    args.push("sync".to_owned());
    match action {
        SyncCliAction::Doctor => {
            args.push("doctor".to_owned());
            args.push(root);
        }
        SyncCliAction::Serve => {
            args.push("serve".to_owned());
            args.push(root);
            args.push("--scope".to_owned());
            args.push(scope);
        }
        SyncCliAction::Pull => {
            let peer = peer_id.ok_or_else(|| {
                P2pError::InvalidSettings("sync pull requires an enrolled peer id".to_owned())
            })?;
            let peer = normalize_endpoint_id(peer)?;
            args.push("pull".to_owned());
            args.push(root);
            args.push("--scope".to_owned());
            args.push(scope);
            args.push("--peer".to_owned());
            args.push(peer);
        }
    }
    append_transport_cli_flags(&mut args, settings, true)?;
    if action == SyncCliAction::Doctor
        && let Some(peer) = peer_id
    {
        args.push("--peer".to_owned());
        args.push(normalize_endpoint_id(peer)?);
    }
    Ok(args)
}

/// Format a dry-run CLI argv slice for human display, single-quoting any
/// argument that contains whitespace or is empty.
#[must_use]
pub fn format_cli_preview(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| {
            if arg.is_empty() || arg.chars().any(char::is_whitespace) {
                let escaped = arg.replace('\'', "'\\''");
                format!("'{escaped}'")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn validate_workspace_root_arg(
    workspace_root: &std::path::Path,
) -> Result<String, P2pError> {
    let raw = workspace_root.to_str().ok_or_else(|| {
        P2pError::InvalidSettings("workspace root path must be valid UTF-8".to_owned())
    })?;
    if raw.is_empty() || raw.trim() != raw {
        return Err(P2pError::InvalidSettings(
            "workspace root path must be non-empty without leading or trailing whitespace"
                .to_owned(),
        ));
    }
    if raw.starts_with('-') {
        return Err(P2pError::InvalidSettings(
            "workspace root path must not start with '-'".to_owned(),
        ));
    }
    if raw
        .chars()
        .any(|ch| ch.is_control() || is_shell_metachar(ch))
    {
        return Err(P2pError::InvalidSettings(
            "workspace root path contains forbidden control or shell characters".to_owned(),
        ));
    }
    if contains_secret_marker(raw) {
        return Err(P2pError::SecretMaterialRejected);
    }
    Ok(raw.to_owned())
}

pub(super) fn append_transport_cli_flags(
    args: &mut Vec<String>,
    settings: &P2pSyncSettings,
    include_blinded_dht_key_placeholder: bool,
) -> Result<(), P2pError> {
    args.push("--discovery".to_owned());
    args.push(settings.discovery_mode.cli_arg().to_owned());
    args.push("--relay-mode".to_owned());
    args.push(settings.relay_mode.cli_arg().to_owned());
    if matches!(
        settings.relay_mode,
        RelayMode::PrivateOnly | RelayMode::Custom
    ) {
        for relay in &settings.private_relay_urls {
            args.push("--relay-url".to_owned());
            args.push(validate_private_relay_url(relay)?);
        }
    }
    match settings.discovery_mode {
        DiscoveryMode::PrivateRendezvous => {
            args.push("--topic-key-file".to_owned());
            args.push("<TOPIC_KEY_PATH>".to_owned());
            for peer in &settings.rendezvous_peers {
                args.push("--rendezvous-peer".to_owned());
                args.push(normalize_endpoint_id(peer)?);
            }
        }
        DiscoveryMode::BlindedDht => {
            if include_blinded_dht_key_placeholder {
                args.push("--namespace-key-file".to_owned());
                args.push("<NAMESPACE_KEY_PATH>".to_owned());
            }
        }
        DiscoveryMode::MdnsOnly | DiscoveryMode::MdnsAndDht | DiscoveryMode::OfflineLoopback => {}
    }
    Ok(())
}

/// Derive a deterministic non-secret vault identifier for `workspace_root` and `scope`.
#[must_use]
pub fn derive_vault_id(workspace_root: &std::path::Path, scope: &mneme_core::ScopeId) -> String {
    let canonical =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let mut input = Vec::with_capacity(
        canonical
            .as_os_str()
            .as_encoded_bytes()
            .len()
            .saturating_add(64),
    );
    input.extend_from_slice(b"mneme.p2p.vault-id.v1\0");
    input.extend_from_slice(canonical.as_os_str().as_encoded_bytes());
    input.push(0);
    input.extend_from_slice(scope.to_string().as_bytes());
    mneme_core::ContentDigest::of_source_bytes(&input).to_hex()
}

/// Derive a deterministic non-secret 64-hex local endpoint identifier for a workspace.
#[must_use]
pub fn derive_local_endpoint_id(workspace_root: &std::path::Path) -> String {
    let canonical =
        std::fs::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());
    let mut input = Vec::with_capacity(
        canonical
            .as_os_str()
            .as_encoded_bytes()
            .len()
            .saturating_add(32),
    );
    input.extend_from_slice(b"mneme.p2p.local-endpoint.v1\0");
    input.extend_from_slice(canonical.as_os_str().as_encoded_bytes());
    mneme_core::ContentDigest::of_source_bytes(&input).to_hex()
}

/// Convert an injected [`mneme_store::Clock`] reading to Unix epoch seconds
/// (clamped to `>= 1` so timestamps stay strictly positive).
#[must_use]
pub fn epoch_secs_from_clock(clock: &dyn mneme_store::Clock) -> i64 {
    const NANOS_PER_SEC: i64 = 1_000_000_000;
    clock.now().nanos().div_euclid(NANOS_PER_SEC).max(1)
}

/// Atomic, symlink-refusing persistence for [`P2pSyncState`] inside
/// `<workspace_root>/sync/p2p-state.json`.
pub struct P2pSyncStore;

impl P2pSyncStore {
    /// Path to the persisted P2P state file for `workspace_root`.
    #[must_use]
    pub fn state_path(workspace_root: &std::path::Path) -> std::path::PathBuf {
        workspace_root.join(SYNC_SETTINGS_DIR).join(P2P_STATE_FILE)
    }

    /// Load persisted P2P sync state via `O_DIRECTORY | O_NOFOLLOW` dirfd and
    /// `openat(O_NOFOLLOW)`, refusing symlinks, non-regular files, oversized
    /// files, vault/endpoint mismatches, and invalid/secret-bearing state.
    ///
    /// Returns a fresh default state when the file does not yet exist.
    pub fn load(
        workspace_root: &std::path::Path,
        local_endpoint_id: String,
        vault_id: String,
    ) -> Result<P2pSyncState, P2pError> {
        let expected_local_endpoint_id = normalize_endpoint_id(&local_endpoint_id)?;
        let expected_vault_id = validate_vault_id(&vault_id)?;
        let dir = workspace_root.join(SYNC_SETTINGS_DIR);
        let dir_fd = match rustix::fs::open(
            &dir,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::DIRECTORY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(errno) if errno == rustix::io::Errno::NOENT => {
                return P2pSyncState::fresh(expected_local_endpoint_id, expected_vault_id);
            }
            Err(errno) => {
                return Err(P2pError::Io(format!(
                    "could not open sync settings directory safely: {errno}"
                )));
            }
        };

        let fd = match rustix::fs::openat(
            &dir_fd,
            P2P_STATE_FILE,
            rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        ) {
            Ok(fd) => fd,
            Err(errno) if errno == rustix::io::Errno::NOENT => {
                return P2pSyncState::fresh(expected_local_endpoint_id, expected_vault_id);
            }
            Err(errno) => {
                return Err(P2pError::Io(format!(
                    "could not open sync state safely: {errno}"
                )));
            }
        };
        let file = std::fs::File::from(fd);
        let metadata = file
            .metadata()
            .map_err(|error| P2pError::Io(error.to_string()))?;
        if !metadata.file_type().is_file() {
            return Err(P2pError::Io(
                "sync state path is not a regular file".to_owned(),
            ));
        }
        let mut bytes = Vec::with_capacity(4096);
        file.take(MAX_STATE_FILE_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|error| P2pError::Io(error.to_string()))?;
        let byte_len = u64::try_from(bytes.len())
            .map_err(|_| P2pError::Io("sync state file exceeds size limit".to_owned()))?;
        if byte_len > MAX_STATE_FILE_BYTES {
            return Err(P2pError::Io(
                "sync state file exceeds size limit".to_owned(),
            ));
        }
        let text = String::from_utf8(bytes)
            .map_err(|_| P2pError::InvalidSettings("sync state is not valid UTF-8".to_owned()))?;
        if contains_secret_marker(&text) {
            return Err(P2pError::SecretMaterialRejected);
        }
        let state: P2pSyncState = serde_json::from_str(&text)
            .map_err(|_| P2pError::InvalidSettings("sync state JSON is malformed".to_owned()))?;
        state.validate()?;
        if state.vault_id != expected_vault_id {
            return Err(P2pError::CrossVaultTicket);
        }
        if state.local_endpoint_id != expected_local_endpoint_id {
            return Err(P2pError::InvalidSettings(
                "sync state belongs to a different local endpoint".to_owned(),
            ));
        }
        Ok(state)
    }

    /// Persist `state` atomically via `0o700` sync dir + `O_DIRECTORY | O_NOFOLLOW`
    /// dirfd + `openat(O_NOFOLLOW | O_CREAT | O_EXCL, 0o600)` + `sync_all` +
    /// `renameat` + `fsync(dirfd)`.
    pub fn save(workspace_root: &std::path::Path, state: &P2pSyncState) -> Result<(), P2pError> {
        state.validate()?;
        let encoded = serde_json::to_string_pretty(state)
            .map_err(|_| P2pError::InvalidSettings("could not encode sync state".to_owned()))?;
        let encoded_len = u64::try_from(encoded.len())
            .map_err(|_| P2pError::Io("sync state exceeds size limit".to_owned()))?;
        if encoded_len > MAX_STATE_FILE_BYTES {
            return Err(P2pError::Io(
                "sync state exceeds maximum file size".to_owned(),
            ));
        }
        if contains_secret_marker(&encoded) {
            return Err(P2pError::SecretMaterialRejected);
        }
        let dir = workspace_root.join(SYNC_SETTINGS_DIR);
        create_sync_dir_private(&dir)?;
        let dir_fd = rustix::fs::open(
            &dir,
            rustix::fs::OFlags::RDONLY
                | rustix::fs::OFlags::DIRECTORY
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::empty(),
        )
        .map_err(|errno| {
            P2pError::Io(format!(
                "refusing to write sync state through non-directory or symlink: {errno}"
            ))
        })?;

        match rustix::fs::statat(
            &dir_fd,
            P2P_STATE_FILE,
            rustix::fs::AtFlags::SYMLINK_NOFOLLOW,
        ) {
            Ok(stat)
                if rustix::fs::FileType::from_raw_mode(stat.st_mode)
                    == rustix::fs::FileType::RegularFile => {}
            Ok(_) => {
                return Err(P2pError::Io(
                    "refusing to overwrite non-regular or symlink sync state file".to_owned(),
                ));
            }
            Err(errno) if errno == rustix::io::Errno::NOENT => {}
            Err(errno) => return Err(P2pError::Io(errno.to_string())),
        }

        let serial = TEMP_FILE_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let temp_name = format!(".p2p-state.{}.{serial}.tmp", std::process::id());
        let fd = rustix::fs::openat(
            &dir_fd,
            &temp_name,
            rustix::fs::OFlags::WRONLY
                | rustix::fs::OFlags::CREATE
                | rustix::fs::OFlags::EXCL
                | rustix::fs::OFlags::NOFOLLOW
                | rustix::fs::OFlags::CLOEXEC,
            rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
        )
        .map_err(|errno| P2pError::Io(format!("could not create staging sync file: {errno}")))?;
        let mut file = std::fs::File::from(fd);
        let write_result = file
            .write_all(encoded.as_bytes())
            .and_then(|()| file.sync_all());
        drop(file);
        if let Err(error) = write_result {
            if let Err(cleanup) =
                rustix::fs::unlinkat(&dir_fd, &temp_name, rustix::fs::AtFlags::empty())
            {
                return Err(P2pError::Io(format!("{error}; cleanup failed: {cleanup}")));
            }
            return Err(P2pError::Io(error.to_string()));
        }
        if let Err(error) = rustix::fs::renameat(&dir_fd, &temp_name, &dir_fd, P2P_STATE_FILE) {
            if let Err(cleanup) =
                rustix::fs::unlinkat(&dir_fd, &temp_name, rustix::fs::AtFlags::empty())
            {
                return Err(P2pError::Io(format!("{error}; cleanup failed: {cleanup}")));
            }
            return Err(P2pError::Io(error.to_string()));
        }
        rustix::fs::fsync(&dir_fd)
            .map_err(|errno| P2pError::Io(format!("could not fsync sync directory: {errno}")))?;
        Ok(())
    }
}

pub(super) fn create_sync_dir_private(dir: &std::path::Path) -> Result<(), P2pError> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    match builder.create(dir) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(P2pError::Io(error.to_string())),
    }
}

pub(super) fn contains_secret_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    SECRET_MARKERS.iter().any(|marker| lower.contains(marker))
}

/// Normalize and validate a 64-hex Ed25519 endpoint identifier (non-all-zero).
pub fn normalize_endpoint_id(raw: &str) -> Result<String, P2pError> {
    let trimmed = raw.trim();
    if trimmed.len() != ENDPOINT_ID_HEX_LEN || !trimmed.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(P2pError::MalformedTicket(
            "endpoint_id must be 64 hexadecimal characters".to_owned(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.bytes().all(|byte| byte == b'0') {
        return Err(P2pError::MalformedTicket(
            "endpoint_id must not be all-zero".to_owned(),
        ));
    }
    Ok(lower)
}

pub(super) fn normalize_endpoint_ids(raw: Vec<String>) -> Result<Vec<String>, P2pError> {
    if raw.len() > MAX_RENDEZVOUS_PEERS_USIZE {
        return Err(P2pError::InvalidSettings(format!(
            "at most {MAX_RENDEZVOUS_PEERS} rendezvous peers are allowed"
        )));
    }
    let mut normalized = Vec::with_capacity(raw.len());
    for entry in raw {
        let id = normalize_endpoint_id(&entry)?;
        if !normalized.iter().any(|existing| existing == &id) {
            normalized.push(id);
        }
    }
    Ok(normalized)
}

pub(super) fn validate_vault_id(raw: &str) -> Result<String, P2pError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_VAULT_ID_CHARS
        || trimmed
            .bytes()
            .any(|byte| !byte.is_ascii_graphic() || byte == b' ')
    {
        return Err(P2pError::MalformedTicket(
            "vault_id must be a non-empty bounded ASCII identifier".to_owned(),
        ));
    }
    Ok(trimmed.to_owned())
}

pub(super) fn validate_label(raw: &str) -> Result<String, P2pError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(P2pError::InvalidSettings(
            "peer label must not be empty".to_owned(),
        ));
    }
    if trimmed.chars().count() > MAX_LABEL_CHARS_USIZE || trimmed.chars().any(char::is_control) {
        return Err(P2pError::InvalidSettings(format!(
            "peer label must be at most {MAX_LABEL_CHARS} printable characters"
        )));
    }
    if contains_secret_marker(trimmed) {
        return Err(P2pError::SecretMaterialRejected);
    }
    Ok(trimmed.to_owned())
}

pub(super) fn validate_single_scope(raw: &str) -> Result<String, P2pError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('*') {
        return Err(P2pError::OverScopedTicket(
            "empty or wildcard scopes are forbidden".to_owned(),
        ));
    }
    let (class, local) = trimmed.split_once(':').ok_or_else(|| {
        P2pError::MalformedTicket("scope must have the form <class>:<local>".to_owned())
    })?;
    let class = mneme_core::ScopeClass::parse(class)
        .ok_or_else(|| P2pError::MalformedTicket("unknown scope class".to_owned()))?;
    let parsed = mneme_core::ScopeId::new(class, local)
        .map_err(|_| P2pError::MalformedTicket("invalid scope local identifier".to_owned()))?;
    Ok(parsed.to_string())
}

pub(super) fn normalize_scopes(raw: Vec<String>) -> Result<Vec<String>, P2pError> {
    if raw.is_empty() {
        return Err(P2pError::OverScopedTicket(
            "at least one explicit scope is required".to_owned(),
        ));
    }
    if raw.len() > MAX_TICKET_SCOPES_USIZE {
        return Err(P2pError::OverScopedTicket(format!(
            "at most {MAX_TICKET_SCOPES} scopes are allowed"
        )));
    }
    let mut normalized = Vec::with_capacity(raw.len());
    for scope in raw {
        let valid = validate_single_scope(&scope)?;
        if !normalized.iter().any(|existing| existing == &valid) {
            normalized.push(valid);
        }
    }
    Ok(normalized)
}

/// Validate and normalize one relay URL (`https://...` or loopback `http://`).
///
/// Rejects credentials, query strings, fragments, secret markers, backslashes,
/// shell metacharacters, invalid hosts/ports, and loopback prefix spoofing.
pub fn validate_relay_url(raw: &str) -> Result<String, P2pError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_URL_CHARS_USIZE
        || trimmed
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(P2pError::InvalidSettings(
            "relay URL must be a non-empty bounded URL without whitespace".to_owned(),
        ));
    }
    if trimmed.contains('@')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || contains_secret_marker(trimmed)
    {
        return Err(P2pError::SecretMaterialRejected);
    }
    if trimmed.chars().any(is_shell_metachar) {
        return Err(P2pError::InvalidSettings(
            "relay URL contains forbidden characters".to_owned(),
        ));
    }
    let _ = parse_relay_url_host(trimmed)?;
    Ok(trimmed.trim_end_matches('/').to_owned())
}

/// Validate a private relay or private rendezvous URL, additionally refusing
/// Iroh's public default relay domain (`n0.iroh.link` / `*.n0.iroh.link`).
pub fn validate_private_relay_url(raw: &str) -> Result<String, P2pError> {
    let normalized = validate_relay_url(raw)?;
    let host = parse_relay_url_host(&normalized)?;
    if is_public_n0_relay_host(host) {
        return Err(P2pError::PolicyViolation(
            "public n0.iroh.link relays are forbidden in private relay or rendezvous URLs"
                .to_owned(),
        ));
    }
    Ok(normalized)
}

pub(super) fn is_shell_metachar(ch: char) -> bool {
    matches!(
        ch,
        ';' | '|' | '`' | '$' | '\'' | '"' | '&' | '<' | '>' | '\\' | '(' | ')' | '*' | '!'
    )
}

pub(super) fn is_public_n0_relay_host(host: &str) -> bool {
    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    lower == "n0.iroh.link" || lower.ends_with(".n0.iroh.link")
}

pub(super) fn parse_relay_url_host(url: &str) -> Result<&str, P2pError> {
    if let Some(rest) = url.strip_prefix("https://") {
        let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
        let host = parse_https_authority(authority)?;
        if !path.is_empty() && !is_safe_rfc3986_path(path) {
            return Err(P2pError::InvalidSettings(
                "relay URL path contains disallowed characters".to_owned(),
            ));
        }
        return Ok(host);
    }
    if let Some(rest) = url.strip_prefix("http://") {
        let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
        let host = parse_loopback_http_authority(authority)?;
        if !path.is_empty() && !is_safe_rfc3986_path(path) {
            return Err(P2pError::InvalidSettings(
                "relay URL path contains disallowed characters".to_owned(),
            ));
        }
        return Ok(host);
    }
    Err(P2pError::InvalidSettings(
        "relay URL must use https:// (or loopback http://127.0.0.1 / localhost)".to_owned(),
    ))
}

pub(super) fn parse_https_authority(authority: &str) -> Result<&str, P2pError> {
    if authority.is_empty() {
        return Err(P2pError::InvalidSettings(
            "relay URL is missing host".to_owned(),
        ));
    }
    if let Some(after_open) = authority.strip_prefix('[') {
        let Some((ipv6_host, after_close)) = after_open.split_once(']') else {
            return Err(P2pError::InvalidSettings(
                "relay URL has malformed bracketed IPv6 host".to_owned(),
            ));
        };
        if ipv6_host.parse::<std::net::Ipv6Addr>().is_err() {
            return Err(P2pError::InvalidSettings(
                "relay URL has invalid IPv6 host".to_owned(),
            ));
        }
        if !after_close.is_empty() {
            let Some(port) = after_close.strip_prefix(':') else {
                return Err(P2pError::InvalidSettings(
                    "relay URL has malformed characters after IPv6 host".to_owned(),
                ));
            };
            validate_url_port(port)?;
        }
        return Ok(ipv6_host);
    }
    if authority.contains('[') || authority.contains(']') {
        return Err(P2pError::InvalidSettings(
            "relay URL has unexpected IPv6 bracket".to_owned(),
        ));
    }
    let (host, port_opt) = match authority.split_once(':') {
        Some((host, port)) => {
            if port.contains(':') {
                return Err(P2pError::InvalidSettings(
                    "relay URL has multiple port delimiters".to_owned(),
                ));
            }
            (host, Some(port))
        }
        None => (authority, None),
    };
    if let Some(port) = port_opt {
        validate_url_port(port)?;
    }
    if !is_valid_ipv4_or_dns_host(host) {
        return Err(P2pError::InvalidSettings(
            "relay URL has invalid host".to_owned(),
        ));
    }
    Ok(host)
}

pub(super) fn parse_loopback_http_authority(authority: &str) -> Result<&str, P2pError> {
    for loopback in ["127.0.0.1", "localhost", "[::1]"] {
        if let Some(rest) = authority.strip_prefix(loopback) {
            if rest.is_empty() {
                return Ok(loopback);
            }
            if let Some(port) = rest.strip_prefix(':') {
                validate_url_port(port)?;
                return Ok(loopback);
            }
            return Err(P2pError::InvalidSettings(
                "plaintext http:// relay URL must use exact loopback host".to_owned(),
            ));
        }
    }
    Err(P2pError::InvalidSettings(
        "relay URL must use https:// (or loopback http://127.0.0.1 / localhost)".to_owned(),
    ))
}

pub(super) fn validate_url_port(port: &str) -> Result<(), P2pError> {
    if !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|value| value > 0)
    {
        Ok(())
    } else {
        Err(P2pError::InvalidSettings(
            "relay URL port must be an integer between 1 and 65535".to_owned(),
        ))
    }
}

pub(super) fn is_valid_ipv4_or_dns_host(host: &str) -> bool {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let trimmed = host.strip_suffix('.').unwrap_or(host);
    if trimmed.is_empty() || trimmed.len() > 253 {
        return false;
    }
    let mut last_label = "";
    for label in trimmed.split('.') {
        if label.is_empty() || label.len() > 63 {
            return false;
        }
        let bytes = label.as_bytes();
        let valid_edges = bytes.first().is_some_and(u8::is_ascii_alphanumeric)
            && bytes.last().is_some_and(u8::is_ascii_alphanumeric);
        if !valid_edges
            || !bytes
                .iter()
                .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
        {
            return false;
        }
        last_label = label;
    }
    !last_label.bytes().all(|byte| byte.is_ascii_digit())
}

pub(super) fn is_safe_rfc3986_path(path: &str) -> bool {
    if path.split('/').any(|segment| segment == "..") {
        return false;
    }
    path.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'.' | b'_' | b'-' | b'~')
    })
}

pub(super) fn normalize_relay_urls(raw: Vec<String>) -> Result<Vec<String>, P2pError> {
    if raw.len() > MAX_RELAY_URLS_USIZE {
        return Err(P2pError::InvalidSettings(format!(
            "at most {MAX_RELAY_URLS} relay URLs are allowed"
        )));
    }
    let mut normalized = Vec::with_capacity(raw.len());
    for url in raw {
        let valid = validate_relay_url(&url)?;
        if !normalized.iter().any(|existing| existing == &valid) {
            normalized.push(valid);
        }
    }
    Ok(normalized)
}
