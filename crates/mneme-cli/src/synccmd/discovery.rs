//! Opt-in privacy-preserving peer discovery options and strict key-file
//! loading for `mneme sync` (`blinded-dht` and `private-rendezvous`).
//!
//! Secret discovery keys (`--namespace-key-file`, `--topic-key-file`) are
//! loaded exclusively from regular files opened with `O_NOFOLLOW`, bounded
//! reads, non-world-accessible Unix permissions, all-zero rejection, and
//! best-effort zeroization of transient buffers. Secret key bytes are never
//! echoed in errors, logs, or JSON reports.

/// Size in bytes of a 256-bit discovery secret key.
pub(crate) const SECRET_KEY_BYTES: usize = 32;
/// Largest secret key file read: 64 hex characters plus surrounding whitespace.
const MAX_SECRET_KEY_FILE_BYTES: u64 = 256;
/// Unix permission mask forbidding any `other`/world access on secret key files.
#[cfg(unix)]
const WORLD_ACCESS_MASK: u32 = 0o007;
/// Unix file mode permission bitmask (rwxrwxrwx) for error formatting.
#[cfg(unix)]
const UNIX_MODE_MASK: u32 = 0o777;
/// Number of leading tag bytes rendered as a non-secret hex fingerprint prefix.
const TAG_PREFIX_BYTES: usize = 8;
/// Domain separation tag for the non-secret blinded-DHT diagnostic fingerprint.
const BLINDED_TAG_DOMAIN: &[u8] = b"mneme.sync.blinded-dht.namespace-tag.v1\0";
/// Maximum `--rendezvous-addr` values accepted on one command line.
const MAX_RENDEZVOUS_ADDR_ARGS: usize = 128;
/// Maximum `--rendezvous-relay` values accepted on one command line.
const MAX_RENDEZVOUS_RELAY_ARGS: usize = 64;
/// Maximum `--rendezvous-peer` values accepted on one command line.
const MAX_RENDEZVOUS_PEER_ARGS: usize = 8;

/// Discovery options shared by `sync serve`, `sync pull`, and `sync doctor`.
#[derive(clap::Args, Clone, Debug, Default)]
pub(crate) struct DiscoveryOptions {
    /// Path to a 32-byte (raw or 64-hex) namespace secret key file for `--discovery blinded-dht`.
    #[arg(long = "namespace-key-file", value_name = "KEY_PATH")]
    pub(crate) namespace_key_file: Option<std::path::PathBuf>,
    /// Epoch rotation interval in seconds for `--discovery blinded-dht`.
    #[arg(long = "blinded-epoch-secs", value_name = "SECS")]
    pub(crate) blinded_epoch_secs: Option<u64>,
    /// Announcement TTL in seconds for `--discovery blinded-dht`.
    #[arg(long = "blinded-ttl-secs", value_name = "SECS")]
    pub(crate) blinded_ttl_secs: Option<u64>,
    /// Path to a 32-byte (raw or 64-hex) topic secret key file for `--discovery private-rendezvous`.
    #[arg(long = "topic-key-file", value_name = "KEY_PATH")]
    pub(crate) topic_key_file: Option<std::path::PathBuf>,
    /// Self-hosted rendezvous server Ed25519 EndpointId(s) for `--discovery private-rendezvous`.
    #[arg(long = "rendezvous-peer", value_name = "ENDPOINT_ID")]
    pub(crate) rendezvous_peers: Vec<String>,
    /// Direct socket address(es) for rendezvous server(s) as `<IP:PORT>` or `<ENDPOINT_ID>=<IP:PORT>`.
    #[arg(long = "rendezvous-addr", value_name = "[ENDPOINT_ID=]ADDR")]
    pub(crate) rendezvous_addrs: Vec<String>,
    /// Relay URL(s) for rendezvous server(s) as `<URL>` or `<ENDPOINT_ID>=<URL>`.
    #[arg(long = "rendezvous-relay", value_name = "[ENDPOINT_ID=]URL")]
    pub(crate) rendezvous_relays: Vec<String>,
    /// Announcement TTL in seconds for `--discovery private-rendezvous`.
    #[arg(long = "rendezvous-ttl-secs", value_name = "SECS")]
    pub(crate) rendezvous_ttl_secs: Option<u64>,
}

impl DiscoveryOptions {
    fn has_blinded_args(&self) -> bool {
        self.namespace_key_file.is_some()
            || self.blinded_epoch_secs.is_some()
            || self.blinded_ttl_secs.is_some()
    }

    fn has_rendezvous_args(&self) -> bool {
        self.topic_key_file.is_some()
            || !self.rendezvous_peers.is_empty()
            || !self.rendezvous_addrs.is_empty()
            || !self.rendezvous_relays.is_empty()
            || self.rendezvous_ttl_secs.is_some()
    }
}

/// Relay constraints known before network probes run.
#[derive(Clone, Copy)]
// Relays are either disabled or enabled with an optional explicit preference.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum RelayConstraint<'a> {
    /// Relays are disabled; no rendezvous server may carry a relay URL.
    Disabled,
    /// Relays are enabled under `preference` (or public default when `None`).
    Enabled(Option<&'a super::relay::Preference>),
}

/// Read a 32-byte secret key from `path` (raw 32 bytes or 64 hex characters
/// with optional surrounding whitespace), failing closed on symlinks, non-files,
/// world-accessible Unix permissions, oversized files, invalid encoding, or
/// all-zero keys. Never echoes key bytes in any error message.
pub(crate) fn load_secret_key_32(
    label: &str,
    path: &std::path::Path,
) -> Result<[u8; SECRET_KEY_BYTES], String> {
    use std::io::Read as _;

    let failure =
        |detail: &dyn std::fmt::Display| format!("read {label} {}: {detail}", path.display());
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| failure(&error))?;
    let file = std::fs::File::from(fd);
    let metadata = file.metadata().map_err(|error| failure(&error))?;
    if !metadata.file_type().is_file() {
        return Err(failure(&"not a regular file"));
    }
    check_key_permissions(label, path, &metadata)?;
    let mut bytes = Vec::new();
    let read_result = file
        .take(MAX_SECRET_KEY_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes);
    if let Err(error) = read_result {
        wipe_vec(&mut bytes);
        return Err(failure(&error));
    }
    let decoded = parse_secret_key_bytes(&bytes).map_err(|reason| failure(&reason));
    wipe_vec(&mut bytes);
    decoded
}

#[cfg(unix)]
pub(super) fn check_key_permissions(
    label: &str,
    path: &std::path::Path,
    metadata: &std::fs::Metadata,
) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt as _;

    let mode = metadata.permissions().mode();
    if mode & WORLD_ACCESS_MASK != 0 {
        return Err(format!(
            "read {label} {}: world-accessible permissions (mode {:04o}); restrict with chmod 600",
            path.display(),
            mode & UNIX_MODE_MASK
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
pub(super) fn check_key_permissions(
    _label: &str,
    _path: &std::path::Path,
    _metadata: &std::fs::Metadata,
) -> Result<(), String> {
    Ok(())
}

fn parse_secret_key_bytes(bytes: &[u8]) -> Result<[u8; SECRET_KEY_BYTES], String> {
    let length_bytes = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
    if length_bytes > MAX_SECRET_KEY_FILE_BYTES {
        return Err(format!("larger than {MAX_SECRET_KEY_FILE_BYTES} bytes"));
    }
    let mut key = if bytes.len() == SECRET_KEY_BYTES {
        let mut raw = [0_u8; SECRET_KEY_BYTES];
        raw.copy_from_slice(bytes);
        raw
    } else {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "expected 32 raw bytes or 64 hex characters".to_owned())?;
        let trimmed = text.trim();
        let mut lower = trimmed.to_ascii_lowercase();
        let decoded = mneme_core::decode_hex_32(&lower)
            .map_err(|_| "expected 32 raw bytes or 64 hex characters".to_owned());
        wipe_string(&mut lower);
        decoded?
    };
    if key.iter().all(|&byte| byte == 0) {
        wipe_key(&mut key);
        return Err("key must not be all zeros".to_owned());
    }
    Ok(key)
}

/// Best-effort zeroization of a 32-byte key buffer.
pub(crate) fn wipe_key(bytes: &mut [u8; SECRET_KEY_BYTES]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

pub(super) fn wipe_vec(bytes: &mut Vec<u8>) {
    bytes.fill(0);
    std::hint::black_box(bytes.as_slice());
    bytes.clear();
}

pub(super) fn wipe_string(text: &mut String) {
    let mut owned = std::mem::take(text).into_bytes();
    wipe_vec(&mut owned);
}

/// Non-secret 16-hex-character BLAKE3 fingerprint prefix for a blinded-DHT
/// namespace key, domain-separated from the protocol's slot/AEAD keys.
pub(crate) fn namespace_tag_prefix(namespace_key: &[u8; SECRET_KEY_BYTES]) -> String {
    let mut input = Vec::with_capacity(BLINDED_TAG_DOMAIN.len().saturating_add(SECRET_KEY_BYTES));
    input.extend_from_slice(BLINDED_TAG_DOMAIN);
    input.extend_from_slice(namespace_key);
    let digest = mneme_core::ContentDigest::of_source_bytes(&input);
    wipe_vec(&mut input);
    mneme_core::encode_hex_bytes(&digest.as_bytes()[..TAG_PREFIX_BYTES])
}

/// Non-secret 16-hex-character BLAKE3 public topic-tag prefix for a rendezvous
/// topic key (derived via [`mneme_sync::derive_rendezvous_topic_tag`]).
pub(crate) fn topic_tag_prefix(topic_key: &[u8; SECRET_KEY_BYTES]) -> String {
    let tag = mneme_sync::derive_rendezvous_topic_tag(topic_key);
    mneme_core::encode_hex_bytes(&tag[..TAG_PREFIX_BYTES])
}

/// Build and validate a [`mneme_sync::DiscoveryMode`] from CLI flags before
/// any network traffic occurs.
pub(crate) fn build_mode(
    discovery: super::DiscoveryArg,
    options: &DiscoveryOptions,
    relay_constraint: RelayConstraint<'_>,
) -> Result<mneme_sync::DiscoveryMode, String> {
    reject_mismatched_options(discovery, options)?;
    match discovery {
        super::DiscoveryArg::Mdns => Ok(mneme_sync::DiscoveryMode::MdnsOnly),
        super::DiscoveryArg::MdnsDht => Ok(mneme_sync::DiscoveryMode::MdnsAndDht),
        super::DiscoveryArg::Offline => Ok(mneme_sync::DiscoveryMode::OfflineLoopback),
        super::DiscoveryArg::BlindedDht => {
            build_blinded_config(options).map(mneme_sync::DiscoveryMode::BlindedDht)
        }
        super::DiscoveryArg::PrivateRendezvous => {
            build_rendezvous_config(options, relay_constraint)
                .map(mneme_sync::DiscoveryMode::PrivateRendezvous)
        }
    }
}

fn reject_mismatched_options(
    discovery: super::DiscoveryArg,
    options: &DiscoveryOptions,
) -> Result<(), String> {
    if discovery != super::DiscoveryArg::BlindedDht && options.has_blinded_args() {
        return Err(
            "--namespace-key-file, --blinded-epoch-secs, and --blinded-ttl-secs require \
             --discovery blinded-dht"
                .to_owned(),
        );
    }
    if discovery != super::DiscoveryArg::PrivateRendezvous && options.has_rendezvous_args() {
        return Err(
            "--topic-key-file, --rendezvous-peer, --rendezvous-addr, --rendezvous-relay, and \
             --rendezvous-ttl-secs require --discovery private-rendezvous"
                .to_owned(),
        );
    }
    Ok(())
}

fn build_blinded_config(
    options: &DiscoveryOptions,
) -> Result<mneme_sync::BlindedDhtConfig, String> {
    let Some(key_path) = options.namespace_key_file.as_deref() else {
        return Err("--discovery blinded-dht requires --namespace-key-file <KEY_PATH>".to_owned());
    };
    let mut key = load_secret_key_32("namespace key", key_path)?;
    let epoch_secs = options
        .blinded_epoch_secs
        .unwrap_or(mneme_sync::DEFAULT_BLINDED_EPOCH_SECS);
    let ttl_secs = options
        .blinded_ttl_secs
        .unwrap_or(mneme_sync::DEFAULT_BLINDED_TTL_SECS);
    let result = mneme_sync::BlindedDhtConfig::new(key)
        .and_then(|config| config.with_epoch_and_ttl(epoch_secs, ttl_secs))
        .map_err(|error| error.to_string());
    wipe_key(&mut key);
    result
}

fn build_rendezvous_config(
    options: &DiscoveryOptions,
    relay_constraint: RelayConstraint<'_>,
) -> Result<mneme_sync::PrivateRendezvousConfig, String> {
    let Some(key_path) = options.topic_key_file.as_deref() else {
        return Err(
            "--discovery private-rendezvous requires --topic-key-file <KEY_PATH>".to_owned(),
        );
    };
    if options.rendezvous_peers.is_empty() {
        return Err(
            "--discovery private-rendezvous requires at least one --rendezvous-peer <ENDPOINT_ID>"
                .to_owned(),
        );
    }
    let servers = build_rendezvous_servers(options, relay_constraint)?;
    let mut key = load_secret_key_32("topic key", key_path)?;
    let mut config_result = mneme_sync::PrivateRendezvousConfig::new(key, servers);
    wipe_key(&mut key);
    if let Some(ttl_secs) = options.rendezvous_ttl_secs {
        config_result =
            config_result.and_then(|config| config.with_announcement_ttl_secs(ttl_secs));
    }
    config_result.map_err(|error| error.to_string())
}

fn build_rendezvous_servers(
    options: &DiscoveryOptions,
    relay_constraint: RelayConstraint<'_>,
) -> Result<Vec<iroh::EndpointAddr>, String> {
    if options.rendezvous_peers.len() > MAX_RENDEZVOUS_PEER_ARGS {
        return Err(format!(
            "at most {MAX_RENDEZVOUS_PEER_ARGS} --rendezvous-peer values"
        ));
    }
    if options.rendezvous_addrs.len() > MAX_RENDEZVOUS_ADDR_ARGS {
        return Err(format!(
            "at most {MAX_RENDEZVOUS_ADDR_ARGS} --rendezvous-addr values"
        ));
    }
    if options.rendezvous_relays.len() > MAX_RENDEZVOUS_RELAY_ARGS {
        return Err(format!(
            "at most {MAX_RENDEZVOUS_RELAY_ARGS} --rendezvous-relay values"
        ));
    }
    let peers = parse_rendezvous_peers(&options.rendezvous_peers)?;
    let mut endpoints: Vec<iroh::EndpointAddr> =
        peers.iter().copied().map(iroh::EndpointAddr::new).collect();
    attach_rendezvous_addrs(&peers, &options.rendezvous_addrs, &mut endpoints)?;
    attach_rendezvous_relays(
        &peers,
        &options.rendezvous_relays,
        relay_constraint,
        &mut endpoints,
    )?;
    Ok(endpoints)
}

fn parse_rendezvous_peers(raw_peers: &[String]) -> Result<Vec<iroh::EndpointId>, String> {
    let mut peers = Vec::with_capacity(raw_peers.len());
    let mut seen = std::collections::BTreeSet::new();
    for (index, raw) in raw_peers.iter().enumerate() {
        let peer = mneme_sync::parse_endpoint_id(raw.trim()).map_err(|_| {
            format!(
                "--rendezvous-peer #{} is not an Ed25519 endpoint id",
                index.saturating_add(1)
            )
        })?;
        if !seen.insert(peer) {
            return Err(format!(
                "duplicate --rendezvous-peer #{}",
                index.saturating_add(1)
            ));
        }
        peers.push(peer);
    }
    Ok(peers)
}

fn attach_rendezvous_addrs(
    peers: &[iroh::EndpointId],
    raw_addrs: &[String],
    endpoints: &mut [iroh::EndpointAddr],
) -> Result<(), String> {
    for (index, raw) in raw_addrs.iter().enumerate() {
        let position = index.saturating_add(1);
        let (target_index, addr_text) = match raw.split_once('=') {
            Some((peer_text, addr_text)) => {
                let peer = mneme_sync::parse_endpoint_id(peer_text.trim()).map_err(|_| {
                    format!("--rendezvous-addr #{position} has invalid endpoint id prefix")
                })?;
                let slot = peer_slot(peers, peer).ok_or_else(|| {
                    format!(
                        "--rendezvous-addr #{position} names endpoint id not listed in --rendezvous-peer"
                    )
                })?;
                (slot, addr_text)
            }
            None if peers.len() == 1 => (0, raw.as_str()),
            None => {
                return Err(format!(
                    "--rendezvous-addr #{position} requires <ENDPOINT_ID>=<ADDR> when multiple --rendezvous-peer values are configured"
                ));
            }
        };
        let socket_addr = addr_text
            .trim()
            .parse::<std::net::SocketAddr>()
            .map_err(|error| format!("invalid --rendezvous-addr #{position}: {error}"))?;
        if let Some(endpoint) = endpoints.get_mut(target_index) {
            *endpoint = endpoint.clone().with_ip_addr(socket_addr);
        }
    }
    Ok(())
}

fn attach_rendezvous_relays(
    peers: &[iroh::EndpointId],
    raw_relays: &[String],
    relay_constraint: RelayConstraint<'_>,
    endpoints: &mut [iroh::EndpointAddr],
) -> Result<(), String> {
    if raw_relays.is_empty() {
        return Ok(());
    }
    let preference = match relay_constraint {
        RelayConstraint::Disabled => {
            return Err(
                "--rendezvous-relay needs relays: this discovery mode or --no-relay disables them"
                    .to_owned(),
            );
        }
        RelayConstraint::Enabled(preference) => preference,
    };
    let is_private_only = preference.is_some_and(super::relay::Preference::is_private_only);
    for (index, raw) in raw_relays.iter().enumerate() {
        let position = index.saturating_add(1);
        let (target_index, url_text) = split_peer_relay_arg(peers, raw, position)?;
        let parsed = super::relay::parse_relay_url("--rendezvous-relay", index, url_text)?;
        let selected_url = match (
            preference.and_then(|pref| pref.configured(&parsed)),
            is_private_only,
        ) {
            (Some(configured), _) => configured.clone(),
            (None, false) => parsed,
            (None, true) => {
                return Err(format!(
                    "--rendezvous-relay #{position} is not one of the --relay-url private relays \
                     (scheme, host, port and path must match); --relay-mode private-only never \
                     contacts another relay"
                ));
            }
        };
        if let Some(endpoint) = endpoints.get_mut(target_index) {
            *endpoint = endpoint.clone().with_relay_url(selected_url);
        }
    }
    Ok(())
}

fn split_peer_relay_arg<'a>(
    peers: &[iroh::EndpointId],
    raw: &'a str,
    position: usize,
) -> Result<(usize, &'a str), String> {
    if let Some((prefix, rest)) = raw.split_once('=')
        && !prefix.contains("://")
    {
        let peer = mneme_sync::parse_endpoint_id(prefix.trim()).map_err(|_| {
            format!("--rendezvous-relay #{position} has invalid endpoint id prefix")
        })?;
        let slot = peer_slot(peers, peer).ok_or_else(|| {
            format!(
                "--rendezvous-relay #{position} names endpoint id not listed in --rendezvous-peer"
            )
        })?;
        return Ok((slot, rest.trim()));
    }
    if peers.len() == 1 {
        return Ok((0, raw.trim()));
    }
    Err(format!(
        "--rendezvous-relay #{position} requires <ENDPOINT_ID>=<URL> when multiple --rendezvous-peer values are configured"
    ))
}

fn peer_slot(peers: &[iroh::EndpointId], wanted: iroh::EndpointId) -> Option<usize> {
    peers.iter().position(|candidate| *candidate == wanted)
}

/// After private-only relay probes finish, remove any failed relay URLs from
/// configured private rendezvous servers. Fails closed if stripping failed
/// relays leaves any rendezvous server with zero usable addresses.
pub(crate) fn finalize_private_rendezvous_relays(
    mode: &mut mneme_sync::DiscoveryMode,
    preference: &super::relay::Preference,
    selection: &super::relay::Selection,
) -> Result<Vec<iroh::RelayUrl>, String> {
    if !preference.is_private_only() {
        return Ok(Vec::new());
    }
    let mneme_sync::DiscoveryMode::PrivateRendezvous(config) = mode else {
        return Ok(Vec::new());
    };
    let allowlist = selection.engine.private_allowlist();
    let mut blocked = Vec::new();
    for server in &mut config.servers {
        let mut retained = Vec::with_capacity(server.addrs.len());
        for transport in &server.addrs {
            match transport {
                iroh::TransportAddr::Relay(url) => {
                    match allowlist.and_then(|list| list.configured_relay(url)) {
                        Some(configured) => {
                            retained.push(iroh::TransportAddr::Relay(configured.clone()));
                        }
                        None => blocked.push(url.clone()),
                    }
                }
                other => retained.push(other.clone()),
            }
        }
        server.addrs = retained.into_iter().collect();
    }
    config.validate().map_err(|error| {
        format!(
            "private rendezvous configuration unusable after private-only relay probes: {error}"
        )
    })?;
    Ok(blocked)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> TestResult {
        std::fs::write(path, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }

    fn require_err(result: Result<[u8; SECRET_KEY_BYTES], String>) -> Result<String, &'static str> {
        match result {
            Ok(_) => Err("expected key load refusal"),
            Err(error) => Ok(error),
        }
    }

    #[test]
    fn load_secret_key_accepts_hex_and_raw_32_bytes() -> TestResult {
        let dir = tempfile::tempdir()?;
        let raw_bytes = [0x42_u8; SECRET_KEY_BYTES];
        let raw_path = dir.path().join("raw.key");
        write_private_file(&raw_path, &raw_bytes)?;
        assert_eq!(load_secret_key_32("namespace key", &raw_path)?, raw_bytes);

        let hex_path = dir.path().join("hex.key");
        let hex_text = format!(
            "  {}\n",
            mneme_core::encode_hex_bytes(&raw_bytes).to_uppercase()
        );
        write_private_file(&hex_path, hex_text.as_bytes())?;
        assert_eq!(load_secret_key_32("namespace key", &hex_path)?, raw_bytes);
        Ok(())
    }

    #[test]
    fn load_secret_key_refuses_all_zero_oversized_symlink_and_world_readable() -> TestResult {
        let dir = tempfile::tempdir()?;

        let zero_raw = dir.path().join("zero-raw.key");
        write_private_file(&zero_raw, &[0_u8; SECRET_KEY_BYTES])?;
        let err = require_err(load_secret_key_32("topic key", &zero_raw))?;
        assert!(err.contains("all zeros"));

        let zero_hex = dir.path().join("zero-hex.key");
        write_private_file(&zero_hex, "0".repeat(SECRET_KEY_BYTES * 2).as_bytes())?;
        let err = require_err(load_secret_key_32("topic key", &zero_hex))?;
        assert!(err.contains("all zeros"));

        let oversized = dir.path().join("oversized.key");
        let secret_marker = "ab".repeat(SECRET_KEY_BYTES);
        write_private_file(
            &oversized,
            format!("{secret_marker}{}", " ".repeat(260)).as_bytes(),
        )?;
        let err = require_err(load_secret_key_32("topic key", &oversized))?;
        assert!(err.contains("larger than 256 bytes"));
        assert!(!err.contains(&secret_marker));

        let good = dir.path().join("good.key");
        write_private_file(&good, secret_marker.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;

            let link = dir.path().join("link.key");
            std::os::unix::fs::symlink(&good, &link)?;
            assert!(load_secret_key_32("topic key", &link).is_err());

            let world = dir.path().join("world.key");
            std::fs::write(&world, secret_marker.as_bytes())?;
            std::fs::set_permissions(&world, std::fs::Permissions::from_mode(0o644))?;
            let err = require_err(load_secret_key_32("topic key", &world))?;
            assert!(err.contains("world-accessible"));
            assert!(!err.contains(&secret_marker));
        }
        Ok(())
    }

    #[test]
    fn tag_prefixes_are_deterministic_non_secret_and_never_equal_raw_key() {
        let key = [0xab_u8; SECRET_KEY_BYTES];
        let hex_key = mneme_core::encode_hex_bytes(&key);
        let ns_tag = namespace_tag_prefix(&key);
        let rv_tag = topic_tag_prefix(&key);
        assert_eq!(ns_tag.len(), TAG_PREFIX_BYTES * 2);
        assert_eq!(rv_tag.len(), TAG_PREFIX_BYTES * 2);
        assert_ne!(ns_tag, rv_tag);
        assert!(!hex_key.contains(&ns_tag));
        assert!(!hex_key.contains(&rv_tag));
    }
}
