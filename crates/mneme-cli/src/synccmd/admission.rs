//! The key-admission policy a self-hosted Iroh relay enforces, as
//! `--admission-policy` reads it: which endpoints the relay lets in and the
//! bounds it applies.

/// Greatest per-client rate a key-admitted relay can enforce: `iroh-relay`
/// takes a nonzero `u32` of bytes per second.
const MAX_RATE_LIMIT_KIB_PER_SEC: u32 = u32::MAX / 1024;
/// Greatest number of concurrent peers an enrolled endpoint may declare,
/// matching the sync node's own connection ceiling.
const MAX_PEERS_PER_ENDPOINT: u32 = 64;
/// Largest policy file read; anything longer is refused unread.
const MAX_POLICY_BYTES: u64 = 256 * 1024;

/// Which endpoints a key-admitted relay lets in, and the bounds it applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KeyPolicy {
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
    #[serde(default = "empty_banned_endpoints")]
    banned_endpoints: Vec<String>,
    max_peers_per_endpoint: u32,
    rate_limit_kib_per_sec: u32,
}

/// The endpoints a policy bans when `bannedEndpoints` is absent: none.
fn empty_banned_endpoints() -> Vec<String> {
    Vec::new()
}

/// What a key-admitted relay does with one endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
// A key-admitted relay admits, bans, refuses an unenrolled id or refuses a
// malformed one; the doctor reports exactly these decisions.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Verdict {
    /// Enrolled and not banned.
    Admitted,
    /// On the ban list, enrolled or not.
    Banned,
    /// Not on the enrolled list.
    NotEnrolled,
    /// Not an Ed25519 endpoint id.
    Malformed,
}

impl Verdict {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Admitted => "admitted",
            Self::Banned => "banned",
            Self::NotEnrolled => "not_enrolled",
            Self::Malformed => "malformed",
        }
    }
}

impl KeyPolicy {
    /// Read and validate a policy file: a regular file opened without
    /// following a symbolic link, at most 256 KiB.
    pub(crate) fn load(path: &std::path::Path) -> Result<Self, String> {
        let bytes = read_policy_file(path)?;
        let file: PolicyFile = serde_json::from_slice(&bytes).map_err(|error| {
            format!(
                "parse admission policy {}: {:?} error at line {} column {}",
                path.display(),
                error.classify(),
                error.line(),
                error.column()
            )
        })?;
        Self::new(file)
    }

    fn new(file: PolicyFile) -> Result<Self, String> {
        if file.enrolled_endpoints.is_empty() {
            return Err("admission policy enrolls no endpoint".to_owned());
        }
        validate_bounds(&file)?;
        Ok(Self {
            enrolled_endpoints: canonical_ids("enrolledEndpoints", &file.enrolled_endpoints)?,
            banned_endpoints: canonical_ids("bannedEndpoints", &file.banned_endpoints)?,
            max_peers_per_endpoint: file.max_peers_per_endpoint,
            rate_limit_kib_per_sec: file.rate_limit_kib_per_sec,
        })
    }

    /// Whether the relay lets `endpoint_id` in: a ban wins over enrollment,
    /// and an endpoint not enrolled is refused.
    pub(crate) fn admit_endpoint(&self, endpoint_id: &str) -> Verdict {
        let Ok(id) = mneme_sync::parse_endpoint_id(endpoint_id.trim()) else {
            return Verdict::Malformed;
        };
        let id = id.to_string();
        if self.banned_endpoints.contains(&id) {
            Verdict::Banned
        } else if self.enrolled_endpoints.contains(&id) {
            Verdict::Admitted
        } else {
            Verdict::NotEnrolled
        }
    }
}

/// Refuse bounds `iroh-relay` cannot enforce: a nonzero peer ceiling within
/// the sync node's own, and a nonzero rate a `u32` of bytes per second holds.
fn validate_bounds(file: &PolicyFile) -> Result<(), String> {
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
    Ok(())
}

fn read_policy_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;

    let failure = |detail: &dyn std::fmt::Display| {
        format!("read admission policy {}: {detail}", path.display())
    };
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
    let mut bytes = Vec::new();
    file.take(MAX_POLICY_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| failure(&error))?;
    debug_assert!(
        u64::try_from(bytes.len()).is_ok_and(|read| read <= MAX_POLICY_BYTES.saturating_add(1)),
        "the bounded read stops one byte past the limit"
    );
    let length_bytes = u64::try_from(bytes.len()).map_err(|error| failure(&error))?;
    if length_bytes > MAX_POLICY_BYTES {
        return Err(failure(&format_args!(
            "larger than the {MAX_POLICY_BYTES}-byte limit"
        )));
    }
    debug_assert!(
        length_bytes <= MAX_POLICY_BYTES,
        "a longer policy file is refused above"
    );
    Ok(bytes)
}

/// Canonical endpoint ids; a malformed entry is named by field and index,
/// never by its contents.
fn canonical_ids(
    field: &str,
    texts: &[String],
) -> Result<std::collections::BTreeSet<String>, String> {
    texts
        .iter()
        .enumerate()
        .map(|(index, text)| {
            mneme_sync::parse_endpoint_id(text.trim())
                .map(|id| id.to_string())
                .map_err(|_| {
                    format!("admission policy {field}[{index}] is not an Ed25519 endpoint id")
                })
        })
        .collect()
}
