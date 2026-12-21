//! Peer-to-peer Iroh sync commands (`mneme sync`).

use clap::{Subcommand, ValueEnum};

mod admission;
mod discovery;
mod doctor;
mod ping;
mod relay;
mod remote;
mod rendezvous;
mod route;
mod staging;
mod ticket;
mod websocket;

/// Bound on each private-relay probe `sync serve` and `sync pull` make when
/// choosing among `--relay-url`s.
const RELAY_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);
/// Smallest interval between private rendezvous announcement refreshes while serving.
const MIN_RENDEZVOUS_REFRESH_SECS: u64 = 10;
/// Divisor applied to announcement TTL when scheduling rendezvous refreshes.
const RENDEZVOUS_REFRESH_DIVISOR: u64 = 2;
/// Largest identity key file read: 64 hex characters plus surrounding space.
const MAX_IDENTITY_FILE_BYTES: u64 = 256;
/// Longest a sync command waits on exit for runtime work it abandoned, such
/// as a blocking system DNS lookup a relay or peer probe started before its
/// deadline passed.
const RUNTIME_SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);
/// Reads of the head before giving up on a workspace that keeps committing.
const HEAD_PIN_ATTEMPTS: u32 = 8;

/// Address lookup / discovery mode for `mneme sync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
// Every discovery choice maps to a concrete discovery mode.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum DiscoveryArg {
    /// Local-first LAN discovery via mDNS with relays disabled.
    #[value(alias = "mdns-only")]
    Mdns,
    /// LAN mDNS plus Mainline DHT and default relays.
    #[value(alias = "mdns-and-dht")]
    MdnsDht,
    /// Loopback / explicit `--peer-addr` only (no mDNS or DHT).
    #[value(alias = "offline-loopback")]
    Offline,
    /// Epoch-rotating blinded DHT discovery (no ambient mDNS or unblinded public DHT).
    BlindedDht,
    /// Self-hosted private topic rendezvous discovery (fail-closed; no ambient mDNS or public DHT).
    PrivateRendezvous,
}

impl DiscoveryArg {
    fn implied_relay(self) -> mneme_sync::RelayPreference {
        match self {
            DiscoveryArg::Mdns
            | DiscoveryArg::Offline
            | DiscoveryArg::BlindedDht
            | DiscoveryArg::PrivateRendezvous => mneme_sync::RelayPreference::Disabled,
            DiscoveryArg::MdnsDht => mneme_sync::RelayPreference::Default,
        }
    }
}

/// Capability authority level for `mneme sync cap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
// Each accepted authority selects an engine authority policy.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum AuthorityArg {
    /// Read-only head metadata and query inspection.
    ReadOnly,
    /// Read-only inspection plus pulling verified bundles and blobs.
    SyncPull,
    /// Full pull authority plus pushing/announcing head revisions.
    SyncPush,
}

impl AuthorityArg {
    fn into_authority(self) -> mneme_sync::CapabilityAuthority {
        match self {
            AuthorityArg::ReadOnly => mneme_sync::CapabilityAuthority::ReadOnly,
            AuthorityArg::SyncPull => mneme_sync::CapabilityAuthority::SyncPull,
            AuthorityArg::SyncPush => mneme_sync::CapabilityAuthority::SyncPush,
        }
    }
}

#[derive(Subcommand)]
// Every parsed sync subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Print or initialize this node's Ed25519 Iroh NodeId.
    Identity {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Optional override for the sync state directory (`<root>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
    /// Manage the deny-by-default Ed25519 peer allowlist.
    Peer {
        #[command(subcommand)]
        command: PeerCommand,
    },
    /// Issue, delegate, revoke, merge, and list offline-verifiable sync capabilities.
    Cap {
        #[command(subcommand)]
        command: CapCommand,
    },
    /// Print local node identity, workspace revision/digest, allowlist, and sync receipts.
    Status {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Optional override for the sync state directory (`<root>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
    /// Export a scope and serve verified blobs, control, and head gossip over Iroh.
    Serve(ServeArgs),
    /// Pull a scope from an authorized peer, verify over Iroh/Mneme, and ingest locally.
    Pull(PullArgs),
    /// Diagnose identity, relay policy, peer path, and sync state without reading note text.
    Doctor(doctor::Args),
    /// Mint or inspect canonical, secret-free `mnemepair...` vault pairing tickets.
    Ticket {
        #[command(subcommand)]
        command: ticket::Command,
    },
    /// Send a bounded read-only `iroh-ping` probe to an allowlisted peer or pairing ticket.
    Ping(ping::Args),
    /// Run a self-hosted authenticated private topic rendezvous server.
    Rendezvous(rendezvous::Args),
    /// Push, list, verify, restore, pull, and hydrate encrypted S3 or `iroh-blobs` CA remotes.
    Remote {
        #[command(subcommand)]
        command: remote::Command,
    },
}

#[derive(Subcommand)]
// Every parsed capability subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum CapCommand {
    /// Grant a new root Ed25519 capability token to a peer NodeId.
    Grant(GrantArgs),
    /// Delegate an attenuated capability link from an existing capability token.
    Delegate(DelegateArgs),
    /// Issue a signed CRDT revocation tombstone targeting a capability link TokenId.
    Revoke(RevokeArgs),
    /// List stored capabilities and CRDT revocation tombstones.
    List(CapListArgs),
    /// Merge an exported CRDT revocation set file deterministically into local revocations.
    MergeRevocations(MergeRevocationsArgs),
}

#[derive(clap::Args)]
pub(crate) struct GrantArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Subject peer Ed25519 NodeId.
    #[arg(long)]
    peer: String,
    /// Authorized scope(s) (`scope:*` or `class:local`).
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
    /// Authority level (`read-only`, `sync-pull`, `sync-push`).
    #[arg(long, value_enum, default_value_t = AuthorityArg::SyncPull)]
    authority: AuthorityArg,
    /// Validity lifetime in seconds from now.
    #[arg(long, default_value_t = 3600)]
    ttl_secs: u64,
    /// Maximum remaining delegation hops (`0..=8`).
    #[arg(long, default_value_t = 4)]
    max_depth: u8,
    /// Optional human-readable label.
    #[arg(long)]
    label: Option<String>,
    /// Optional output path to write the standalone capability token JSON.
    #[arg(long)]
    out: Option<std::path::PathBuf>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct DelegateArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Parent capability token file path OR 32-char hex TokenId in local store.
    #[arg(long)]
    token: String,
    /// Delegate peer Ed25519 NodeId.
    #[arg(long)]
    peer: String,
    /// Attenuated scope(s) (`scope:*` or `class:local`).
    #[arg(long = "scope", required = true)]
    scopes: Vec<String>,
    /// Attenuated authority level (`read-only`, `sync-pull`, `sync-push`).
    #[arg(long, value_enum)]
    authority: AuthorityArg,
    /// Validity lifetime in seconds from now (clamped/checked against parent expiry).
    #[arg(long, default_value_t = 3600)]
    ttl_secs: u64,
    /// Optional explicit remaining delegation depth (< parent depth).
    #[arg(long)]
    max_depth: Option<u8>,
    /// Optional human-readable label.
    #[arg(long)]
    label: Option<String>,
    /// Optional output path to write the delegated capability token JSON.
    #[arg(long)]
    out: Option<std::path::PathBuf>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct RevokeArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// 32-char hex TokenId to revoke (root or delegation link).
    #[arg(long)]
    token_id: String,
    /// Optional explicit vault_id (resolved from capability store or workspace if omitted).
    #[arg(long)]
    vault_id: Option<String>,
    /// Optional revocation reason.
    #[arg(long)]
    reason: Option<String>,
    /// Optional output path to write the updated CRDT revocation set JSON.
    #[arg(long)]
    out: Option<std::path::PathBuf>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct CapListArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct MergeRevocationsArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Path to an exported `revocations.json` file.
    #[arg(long)]
    from: std::path::PathBuf,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(Subcommand)]
// Every parsed peer subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum PeerCommand {
    /// Add an Ed25519 NodeId to the explicit peer allowlist.
    Allow(PeerAllowArgs),
    /// Remove an Ed25519 NodeId from the peer allowlist.
    Revoke(PeerRevokeArgs),
    /// List allowlisted peers.
    List(PeerListArgs),
}

#[derive(clap::Args)]
pub(crate) struct PeerAllowArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Peer Ed25519 NodeId.
    #[arg(long)]
    peer: String,
    /// Optional human-readable peer label.
    #[arg(long)]
    label: Option<String>,
    /// Restrict peer to specific scope(s) (`class:local`); omit to allow all scopes.
    #[arg(long = "scope")]
    scopes: Vec<String>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct PeerRevokeArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Peer Ed25519 NodeId.
    #[arg(long)]
    peer: String,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct PeerListArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Identity { root, state_dir } => run_identity(&root, state_dir),
        Command::Peer { command } => run_peer(command),
        Command::Cap { command } => run_cap(command),
        Command::Status { root, state_dir } => run_status(&root, state_dir),
        Command::Serve(args) => run_serve(args),
        Command::Pull(args) => run_pull(args),
        Command::Doctor(args) => doctor::run(args),
        Command::Ticket { command } => ticket::run(command),
        Command::Ping(args) => ping::run(args),
        Command::Rendezvous(args) => rendezvous::run(args),
        Command::Remote { command } => remote::run(command),
    }
}

#[derive(clap::Args)]
pub(crate) struct ServeArgs {
    /// Workspace root directory.
    root: std::path::PathBuf,
    /// Scope to export and serve (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Optional 64-hex Ed25519 secret key file overriding `<state-dir>/identity.key`.
    #[arg(
        long = "identity",
        visible_alias = "iroh-identity",
        value_name = "KEY_PATH"
    )]
    identity: Option<std::path::PathBuf>,
    /// Disable Iroh relays even when using `--discovery mdns-dht`.
    #[arg(
        long = "no-relay",
        visible_alias = "iroh-no-relay",
        conflicts_with = "relay_mode"
    )]
    no_relay: bool,
    #[command(flatten)]
    relay: relay::Options,
    /// Discovery mode (`mdns` by default; `offline` by default under
    /// `--relay-mode private-only`, which also permits `blinded-dht` and `private-rendezvous`).
    #[arg(long, value_enum)]
    discovery: Option<DiscoveryArg>,
    #[command(flatten)]
    discovery_options: discovery::DiscoveryOptions,
    /// Optional allowlisted gossip bootstrap peer NodeId(s); refused under
    /// `--relay-mode private-only`, which does not join the gossip topic.
    #[arg(long = "bootstrap")]
    bootstrap: Vec<String>,
    /// Optional additional trusted root capability issuer NodeId(s).
    #[arg(long = "trusted-root")]
    trusted_roots: Vec<String>,
    /// Optional bounded serve duration in seconds (omitted = wait for Ctrl-C / SIGTERM).
    #[arg(long)]
    max_seconds: Option<u64>,
    /// Optional path where readiness JSON is written atomically once bound.
    #[arg(long)]
    ready_file: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct PullArgs {
    /// Destination workspace directory (created if absent, updated/checked if present).
    destination: std::path::PathBuf,
    /// Authorized source peer Ed25519 NodeId.
    #[arg(long)]
    peer: String,
    /// Scope to pull (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional path to a signed capability token JSON file (`concap`).
    #[arg(long)]
    cap: Option<std::path::PathBuf>,
    /// Explicit peer socket address(es) as `<IP:PORT>` or `<NODE_ID>=<IP:PORT>`, supplementing discovery.
    #[arg(long = "peer-addr", value_name = "[NODE_ID=]ADDR")]
    peer_addrs: Vec<String>,
    /// Relay URL the peer is reachable through (at most 8); under `--relay-mode private-only`
    /// it must be one of the `--relay-url` private relays.
    #[arg(long = "peer-relay", value_name = "URL")]
    peer_relays: Vec<String>,
    /// Optional sync state directory (`<destination>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Optional 64-hex Ed25519 secret key file overriding `<state-dir>/identity.key`.
    #[arg(
        long = "identity",
        visible_alias = "iroh-identity",
        value_name = "KEY_PATH"
    )]
    identity: Option<std::path::PathBuf>,
    /// Disable Iroh relays even when using `--discovery mdns-dht`.
    #[arg(
        long = "no-relay",
        visible_alias = "iroh-no-relay",
        conflicts_with = "relay_mode"
    )]
    no_relay: bool,
    #[command(flatten)]
    relay: relay::Options,
    /// Discovery mode (`mdns` by default; `offline` by default under
    /// `--relay-mode private-only`, which also permits `blinded-dht` and `private-rendezvous`).
    #[arg(long, value_enum)]
    discovery: Option<DiscoveryArg>,
    #[command(flatten)]
    discovery_options: discovery::DiscoveryOptions,
}

fn sync_paths(
    root: &std::path::Path,
    state_dir: Option<std::path::PathBuf>,
) -> mneme_sync::SyncPaths {
    match state_dir {
        Some(dir) => mneme_sync::SyncPaths::new(dir),
        None => mneme_sync::SyncPaths::for_workspace(root),
    }
}

fn sync_error(error: mneme_sync::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

/// A Tokio runtime whose shutdown waits at most [`RUNTIME_SHUTDOWN_TIMEOUT`]
/// for blocking work. Dropping a plain runtime waits for every blocking
/// thread, so a stalled resolver behind `lookup_host` could hold the command
/// open long after the probe deadline reported it timed out.
struct SyncRuntime {
    /// Always `Some` until the runtime is dropped.
    runtime: Option<tokio::runtime::Runtime>,
}

impl SyncRuntime {
    fn block_on<F: Future>(&self, future: F) -> Result<F::Output, crate::CliError> {
        match &self.runtime {
            Some(runtime) => Ok(runtime.block_on(future)),
            None => Err(crate::CliError::Message(
                "tokio runtime already shut down".to_owned(),
            )),
        }
    }
}

impl Drop for SyncRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
        }
    }
}

fn runtime() -> Result<SyncRuntime, crate::CliError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| crate::CliError::Message(format!("tokio runtime: {error}")))?;
    Ok(SyncRuntime {
        runtime: Some(runtime),
    })
}

fn run_identity(
    root: &std::path::Path,
    state_dir: Option<std::path::PathBuf>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(root, state_dir);
    let key = mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    crate::print_json(&serde_json::json!({
        "nodeId": key.public().to_string(),
        "stateDir": paths.state_dir.display().to_string(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_peer(command: PeerCommand) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        PeerCommand::Allow(args) => run_peer_allow(args),
        PeerCommand::Revoke(args) => run_peer_revoke(args),
        PeerCommand::List(args) => run_peer_list(args),
    }
}

fn run_peer_allow(args: PeerAllowArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let node_id = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let allowance = scope_allowance(&args.scopes)?;
    let _policy_lock = paths.lock_policy().map_err(sync_error)?;
    let count = store_allowance(&paths, node_id, args.label.clone(), allowance.clone())?;
    crate::print_json(&peer_allow_json(
        node_id,
        args.label.as_deref(),
        &allowance,
        count,
    ))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn store_allowance(
    paths: &mneme_sync::SyncPaths,
    node_id: iroh::EndpointId,
    label: Option<String>,
    allowance: mneme_sync::ScopeAllowance,
) -> Result<u64, crate::CliError> {
    let mut list = mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
    list.allow(mneme_sync::AllowedPeer {
        node_id,
        label,
        allowance,
    });
    list.save(&paths.allowlist_path()).map_err(sync_error)?;
    Ok(list.len_u64())
}

fn peer_allow_json(
    node_id: iroh::EndpointId,
    label: Option<&str>,
    allowance: &mneme_sync::ScopeAllowance,
    allowlist_count: u64,
) -> serde_json::Value {
    serde_json::json!({
        "action": "allowed",
        "nodeId": node_id.to_string(),
        "label": label,
        "allowance": allowance,
        "allowlistCount": allowlist_count,
    })
}

fn scope_allowance(scopes: &[String]) -> Result<mneme_sync::ScopeAllowance, crate::CliError> {
    let parsed = scopes
        .iter()
        .map(|text| crate::parse_scope_id(text))
        .collect::<Result<Vec<_>, _>>()?;
    if parsed.is_empty() {
        return Ok(mneme_sync::ScopeAllowance::Any);
    }
    Ok(mneme_sync::ScopeAllowance::from_scopes(parsed))
}

fn run_peer_revoke(args: PeerRevokeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let node_id = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let _policy_lock = paths.lock_policy().map_err(sync_error)?;
    let mut list = mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
    let was_removed = list.revoke(node_id);
    list.save(&paths.allowlist_path()).map_err(sync_error)?;
    crate::print_json(&serde_json::json!({
        "action": if was_removed { "revoked" } else { "absent" },
        "nodeId": node_id.to_string(),
        "allowlistCount": list.len_u64(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_peer_list(args: PeerListArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let list = mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
    let peers: Vec<_> = list.peers().map(allowed_peer_json).collect();
    crate::print_json(&serde_json::json!({
        "stateDir": paths.state_dir.display().to_string(),
        "peers": peers,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn allowed_peer_json(peer: &mneme_sync::AllowedPeer) -> serde_json::Value {
    serde_json::json!({
        "nodeId": peer.node_id.to_string(),
        "label": peer.label,
        "allowance": peer.allowance,
    })
}

fn sync_clock() -> std::sync::Arc<dyn mneme_store::Clock> {
    std::sync::Arc::new(mneme_store::SystemClock)
}

fn current_epoch_secs() -> Result<u64, crate::CliError> {
    let now = mneme_store::Clock::now(&mneme_store::SystemClock);
    mneme_sync::timestamp_to_epoch_secs(now).map_err(sync_error)
}

fn open_read_only(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))
}

/// Load an existing Ed25519 identity secret key read-only, or `None` when
/// there is no key file. One read-only `O_NOFOLLOW` open answers both
/// questions, so no identity is ever created here, symlinks and
/// world-accessible files are refused fail-closed, the file is capped at
/// [`MAX_IDENTITY_FILE_BYTES`], transient secret buffers are zeroized before
/// drop, and key contents are never echoed.
fn load_existing_secret_key(
    path: &std::path::Path,
) -> Result<Option<iroh::SecretKey>, crate::CliError> {
    use std::io::Read as _;

    let failure = |detail: &dyn std::fmt::Display| {
        crate::CliError::Message(format!("read identity {}: {detail}", path.display()))
    };
    let opened = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    );
    let fd = match opened {
        Ok(fd) => fd,
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(error) => return Err(failure(&error)),
    };
    let file = std::fs::File::from(fd);
    let metadata = file.metadata().map_err(|error| failure(&error))?;
    if !metadata.file_type().is_file() {
        return Err(failure(&"not a regular file"));
    }
    discovery::check_key_permissions("identity", path, &metadata)
        .map_err(crate::CliError::Message)?;
    let mut bytes = Vec::new();
    let read_result = file
        .take(MAX_IDENTITY_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes);
    if let Err(error) = read_result {
        discovery::wipe_vec(&mut bytes);
        return Err(failure(&error));
    }
    let decoded = decode_identity_secret_bytes(&bytes).map_err(|reason| failure(&reason));
    discovery::wipe_vec(&mut bytes);
    let mut secret = decoded?;
    let key = iroh::SecretKey::from_bytes(&secret);
    discovery::wipe_key(&mut secret);
    Ok(Some(key))
}

fn decode_identity_secret_bytes(bytes: &[u8]) -> Result<[u8; discovery::SECRET_KEY_BYTES], String> {
    let length_bytes = u64::try_from(bytes.len()).map_err(|error| error.to_string())?;
    if length_bytes > MAX_IDENTITY_FILE_BYTES {
        return Err(format!("larger than {MAX_IDENTITY_FILE_BYTES} bytes"));
    }
    debug_assert!(
        length_bytes <= MAX_IDENTITY_FILE_BYTES,
        "a larger identity file is refused above"
    );
    let text = std::str::from_utf8(bytes).map_err(|_| "not 64 hex characters".to_owned())?;
    let trimmed = text.trim();
    let mut lower = trimmed.to_ascii_lowercase();
    let decoded = mneme_core::decode_hex_32(&lower).map_err(|_| "not 64 hex characters".to_owned());
    discovery::wipe_string(&mut lower);
    let secret = decoded?;
    debug_assert_eq!(trimmed.len(), 64, "a decoded identity is 64 hex characters");
    Ok(secret)
}

/// The endpoint id of an existing identity key, or `None` when there is no
/// key. Never creates an identity key file.
fn load_existing_endpoint_id(
    path: &std::path::Path,
) -> Result<Option<iroh::EndpointId>, crate::CliError> {
    Ok(load_existing_secret_key(path)?.map(|key| key.public()))
}

fn resolve_cli_vault_id(
    root: &std::path::Path,
    paths: &mneme_sync::SyncPaths,
) -> Result<String, crate::CliError> {
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    if let Some(vault_id) = state.vault_id.as_deref() {
        return Ok(vault_id.to_owned());
    }
    let workspace = open_read_only(root)?;
    mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)
}

fn load_parent_token(
    store: &mneme_sync::CapabilityStore,
    token_arg: &str,
) -> Result<mneme_sync::CapabilityToken, crate::CliError> {
    if let Ok(token_id) = mneme_sync::TokenId::from_hex(token_arg)
        && let Some(entry) = store.get_leaf(token_id)
    {
        return Ok(entry.token.clone());
    }
    mneme_sync::CapabilityToken::load(std::path::Path::new(token_arg)).map_err(sync_error)
}

fn is_token_revoked_locally(
    token: &mneme_sync::CapabilityToken,
    revocations: &mneme_sync::RevocationSet,
    local_node_id: Option<iroh::EndpointId>,
) -> bool {
    let mut authorized_revokers = std::collections::BTreeSet::new();
    if let Some(node_id) = local_node_id {
        authorized_revokers.insert(node_id);
    }
    for link in &token.links {
        authorized_revokers.insert(link.issuer);
        if revocations
            .find_valid_revocation(&link.vault_id, link.token_id, &authorized_revokers)
            .is_some()
        {
            return true;
        }
    }
    false
}

fn run_cap(command: CapCommand) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        CapCommand::Grant(args) => run_cap_grant(args),
        CapCommand::Delegate(args) => run_cap_delegate(args),
        CapCommand::Revoke(args) => run_cap_revoke(args),
        CapCommand::List(args) => run_cap_list(args),
        CapCommand::MergeRevocations(args) => run_cap_merge_revocations(args),
    }
}

fn run_cap_grant(mut args: GrantArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir.take());
    let key = mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    let (vault_id, request) = grant_request(&args, &paths)?;
    let token = grant_token(&key, request)?;
    save_token_copy(&token, args.out.as_deref())?;
    save_capability(&paths, args.label.clone(), &token)?;
    let leaf = require_leaf(&token, "granted")?;
    crate::print_json(&granted_json(
        leaf,
        &token,
        &vault_id,
        args.label.as_deref(),
    ))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn grant_request(
    args: &GrantArgs,
    paths: &mneme_sync::SyncPaths,
) -> Result<(String, mneme_sync::GrantRequest), crate::CliError> {
    let subject = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let scope = mneme_sync::CapabilityScope::parse_list(&args.scopes).map_err(sync_error)?;
    let vault_id = resolve_cli_vault_id(&args.root, paths)?;
    let (issued_at_secs, expires_at_secs) = capability_window(args.ttl_secs)?;
    let request = mneme_sync::GrantRequest {
        vault_id: vault_id.clone(),
        subject,
        scope,
        authority: args.authority.into_authority(),
        issued_at_secs,
        expires_at_secs,
        max_delegation_depth: args.max_depth,
    };
    Ok((vault_id, request))
}

fn capability_window(ttl_secs: u64) -> Result<(u64, u64), crate::CliError> {
    let issued_at_secs = current_epoch_secs()?;
    let expires_at_secs = issued_at_secs
        .checked_add(ttl_secs)
        .ok_or_else(|| crate::CliError::Message("ttl_secs overflowed u64 timestamp".to_owned()))?;
    Ok((issued_at_secs, expires_at_secs))
}

fn grant_token(
    key: &iroh::SecretKey,
    request: mneme_sync::GrantRequest,
) -> Result<mneme_sync::CapabilityToken, crate::CliError> {
    mneme_sync::CapabilityToken::grant(key, request).map_err(sync_error)
}

fn save_token_copy(
    token: &mneme_sync::CapabilityToken,
    out: Option<&std::path::Path>,
) -> Result<(), crate::CliError> {
    if let Some(path) = out {
        token.save(path).map_err(sync_error)?;
    }
    Ok(())
}

fn save_capability(
    paths: &mneme_sync::SyncPaths,
    label: Option<String>,
    token: &mneme_sync::CapabilityToken,
) -> Result<(), crate::CliError> {
    let mut store = load_capability_store(paths)?;
    store.upsert(label, token.clone()).map_err(sync_error)?;
    store.save(&paths.capabilities_path()).map_err(sync_error)
}

fn require_leaf<'a>(
    token: &'a mneme_sync::CapabilityToken,
    action: &str,
) -> Result<&'a mneme_sync::CapabilityLink, crate::CliError> {
    token
        .leaf()
        .ok_or_else(|| crate::CliError::Message(format!("{action} token missing leaf link")))
}

fn granted_json(
    leaf: &mneme_sync::CapabilityLink,
    token: &mneme_sync::CapabilityToken,
    vault_id: &str,
    label: Option<&str>,
) -> serde_json::Value {
    serde_json::json!({
        "action": "granted",
        "tokenId": leaf.token_id.to_hex(),
        "rootId": token.root_id().map(|id| id.to_hex()),
        "vaultId": vault_id,
        "issuer": leaf.issuer.to_string(),
        "subject": leaf.subject.to_string(),
        "authority": leaf.authority,
        "scope": leaf.scope,
        "issuedAtSecs": leaf.issued_at_secs,
        "expiresAtSecs": leaf.expires_at_secs,
        "remainingDepth": leaf.remaining_depth,
        "label": label,
        "token": token,
    })
}

fn run_cap_delegate(mut args: DelegateArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir.take());
    let key = mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    let mut store = load_capability_store(&paths)?;
    let parent_token = load_parent_token(&store, &args.token)?;
    let request = delegate_request(&args)?;
    let delegated = parent_token.delegate(&key, request).map_err(sync_error)?;
    save_token_copy(&delegated, args.out.as_deref())?;
    store
        .upsert(args.label.clone(), delegated.clone())
        .map_err(sync_error)?;
    store.save(&paths.capabilities_path()).map_err(sync_error)?;
    let leaf = require_leaf(&delegated, "delegated")?;
    crate::print_json(&delegated_json(leaf, &delegated, args.label.as_deref()))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn delegate_request(args: &DelegateArgs) -> Result<mneme_sync::DelegateRequest, crate::CliError> {
    let subject = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let scope = mneme_sync::CapabilityScope::parse_list(&args.scopes).map_err(sync_error)?;
    let (issued_at_secs, expires_at_secs) = capability_window(args.ttl_secs)?;
    Ok(mneme_sync::DelegateRequest {
        subject,
        scope,
        authority: args.authority.into_authority(),
        issued_at_secs,
        expires_at_secs,
        remaining_depth: args.max_depth,
    })
}

fn delegated_json(
    leaf: &mneme_sync::CapabilityLink,
    token: &mneme_sync::CapabilityToken,
    label: Option<&str>,
) -> serde_json::Value {
    serde_json::json!({
        "action": "delegated",
        "tokenId": leaf.token_id.to_hex(),
        "parentId": leaf.parent_id.map(|id| id.to_hex()),
        "rootId": token.root_id().map(|id| id.to_hex()),
        "vaultId": leaf.vault_id,
        "issuer": leaf.issuer.to_string(),
        "subject": leaf.subject.to_string(),
        "authority": leaf.authority,
        "scope": leaf.scope,
        "issuedAtSecs": leaf.issued_at_secs,
        "expiresAtSecs": leaf.expires_at_secs,
        "remainingDepth": leaf.remaining_depth,
        "depth": token.links.len(),
        "label": label,
        "token": token,
    })
}

fn run_cap_revoke(mut args: RevokeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir.take());
    let _policy_lock = paths.lock_policy().map_err(sync_error)?;
    let key = mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    let target_id = mneme_sync::TokenId::from_hex(&args.token_id).map_err(sync_error)?;
    let (tombstone, count) = revoke_capability(args, &paths, &key, target_id)?;
    crate::print_json(&revoked_json(&tombstone, count))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn revoke_capability(
    args: RevokeArgs,
    paths: &mneme_sync::SyncPaths,
    key: &iroh::SecretKey,
    target_id: mneme_sync::TokenId,
) -> Result<(mneme_sync::RevocationTombstone, u64), crate::CliError> {
    let vault_id = resolve_revocation_vault(args.vault_id, &args.root, paths, target_id)?;
    let tombstone = issue_revocation(
        key,
        &vault_id,
        target_id,
        current_epoch_secs()?,
        args.reason.as_deref(),
    )?;
    persist_revocation(tombstone, paths, args.out.as_deref())
}

fn resolve_revocation_vault(
    explicit: Option<String>,
    root: &std::path::Path,
    paths: &mneme_sync::SyncPaths,
    target_id: mneme_sync::TokenId,
) -> Result<String, crate::CliError> {
    let store = load_capability_store(paths)?;
    revocation_vault(&store, explicit, target_id, root, paths)
}

fn persist_revocation(
    tombstone: mneme_sync::RevocationTombstone,
    paths: &mneme_sync::SyncPaths,
    out: Option<&std::path::Path>,
) -> Result<(mneme_sync::RevocationTombstone, u64), crate::CliError> {
    let mut revocations = load_revocations(paths)?;
    revocations.insert(tombstone.clone()).map_err(sync_error)?;
    save_revocations(&revocations, paths, out)?;
    Ok((tombstone, revocations.len_u64()))
}

fn issue_revocation(
    key: &iroh::SecretKey,
    vault_id: &str,
    target_id: mneme_sync::TokenId,
    revoked_at_secs: u64,
    reason: Option<&str>,
) -> Result<mneme_sync::RevocationTombstone, crate::CliError> {
    mneme_sync::RevocationTombstone::issue(key, vault_id, target_id, revoked_at_secs, reason)
        .map_err(sync_error)
}

fn save_revocations(
    revocations: &mneme_sync::RevocationSet,
    paths: &mneme_sync::SyncPaths,
    out: Option<&std::path::Path>,
) -> Result<(), crate::CliError> {
    revocations
        .save(&paths.revocations_path())
        .map_err(sync_error)?;
    if let Some(path) = out {
        revocations.save(path).map_err(sync_error)?;
    }
    Ok(())
}

fn revocation_vault(
    store: &mneme_sync::CapabilityStore,
    explicit: Option<String>,
    target_id: mneme_sync::TokenId,
    root: &std::path::Path,
    paths: &mneme_sync::SyncPaths,
) -> Result<String, crate::CliError> {
    if let Some(vault_id) = explicit {
        return Ok(vault_id);
    }
    if let Some(link) = store
        .find_by_token_id(target_id)
        .and_then(|entry| entry.token.links.first())
    {
        return Ok(link.vault_id.clone());
    }
    resolve_cli_vault_id(root, paths)
}

fn revoked_json(
    tombstone: &mneme_sync::RevocationTombstone,
    revocation_count: u64,
) -> serde_json::Value {
    serde_json::json!({
        "action": "revoked",
        "tombstoneId": tombstone.tombstone_id.to_hex(),
        "targetTokenId": tombstone.target_token_id.to_hex(),
        "vaultId": tombstone.vault_id,
        "revoker": tombstone.revoker.to_string(),
        "revokedAtSecs": tombstone.revoked_at_secs,
        "reason": tombstone.reason,
        "revocationCount": revocation_count,
    })
}

fn run_cap_list(args: CapListArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let local_id = load_existing_endpoint_id(&paths.identity_path())?;
    let (store, revocations) = load_capability_listing(&paths)?;
    let now_secs = current_epoch_secs()?;
    let capabilities = capability_entries(&store, &revocations, local_id, now_secs);
    let tombstones: Vec<_> = revocations.tombstones().map(tombstone_json).collect();
    let node_id = local_id.map(|id| id.to_string());
    crate::print_json(&capabilities_json(
        &paths,
        node_id,
        capabilities,
        tombstones,
        revocations.len_u64(),
    ))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn load_capability_listing(
    paths: &mneme_sync::SyncPaths,
) -> Result<(mneme_sync::CapabilityStore, mneme_sync::RevocationSet), crate::CliError> {
    Ok((load_capability_store(paths)?, load_revocations(paths)?))
}

fn load_capability_store(
    paths: &mneme_sync::SyncPaths,
) -> Result<mneme_sync::CapabilityStore, crate::CliError> {
    mneme_sync::CapabilityStore::load(&paths.capabilities_path()).map_err(sync_error)
}

fn load_revocations(
    paths: &mneme_sync::SyncPaths,
) -> Result<mneme_sync::RevocationSet, crate::CliError> {
    mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)
}

fn capability_entries(
    store: &mneme_sync::CapabilityStore,
    revocations: &mneme_sync::RevocationSet,
    local_id: Option<iroh::EndpointId>,
    now_secs: u64,
) -> Vec<serde_json::Value> {
    store
        .entries
        .iter()
        .filter_map(|entry| {
            let leaf = entry.token.leaf()?;
            Some(stored_capability_json(
                entry,
                leaf,
                revocations,
                local_id,
                now_secs,
            ))
        })
        .collect()
}

fn stored_capability_json(
    entry: &mneme_sync::StoredCapability,
    leaf: &mneme_sync::CapabilityLink,
    revocations: &mneme_sync::RevocationSet,
    local_id: Option<iroh::EndpointId>,
    now_secs: u64,
) -> serde_json::Value {
    serde_json::json!({
        "tokenId": leaf.token_id.to_hex(),
        "rootId": entry.token.root_id().map(|id| id.to_hex()),
        "parentId": leaf.parent_id.map(|id| id.to_hex()),
        "label": entry.label,
        "vaultId": leaf.vault_id,
        "issuer": leaf.issuer.to_string(),
        "subject": leaf.subject.to_string(),
        "authority": leaf.authority,
        "scope": leaf.scope,
        "issuedAtSecs": leaf.issued_at_secs,
        "expiresAtSecs": leaf.expires_at_secs,
        "expired": now_secs >= leaf.expires_at_secs,
        "revoked": is_token_revoked_locally(&entry.token, revocations, local_id),
        "remainingDepth": leaf.remaining_depth,
        "depth": entry.token.links.len(),
    })
}

fn tombstone_json(item: &mneme_sync::RevocationTombstone) -> serde_json::Value {
    serde_json::json!({
        "tombstoneId": item.tombstone_id.to_hex(),
        "targetTokenId": item.target_token_id.to_hex(),
        "vaultId": item.vault_id,
        "revoker": item.revoker.to_string(),
        "revokedAtSecs": item.revoked_at_secs,
        "reason": item.reason,
    })
}

fn capabilities_json(
    paths: &mneme_sync::SyncPaths,
    node_id: Option<String>,
    capabilities: Vec<serde_json::Value>,
    tombstones: Vec<serde_json::Value>,
    revocation_count: u64,
) -> serde_json::Value {
    serde_json::json!({
        "stateDir": paths.state_dir.display().to_string(),
        "identity": node_id,
        "nodeId": node_id,
        "capabilities": capabilities,
        "revocationCount": revocation_count,
        "revocations": tombstones,
    })
}

fn run_cap_merge_revocations(
    args: MergeRevocationsArgs,
) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let _policy_lock = paths.lock_policy().map_err(sync_error)?;
    let incoming = mneme_sync::RevocationSet::load(&args.from).map_err(sync_error)?;
    let mut local = load_revocations(&paths)?;
    let inserted = local.merge(&incoming).map_err(sync_error)?;
    local.save(&paths.revocations_path()).map_err(sync_error)?;
    crate::print_json(&serde_json::json!({
        "action": "merged",
        "inserted": inserted,
        "revocationCount": local.len_u64(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_status(
    root: &std::path::Path,
    state_dir: Option<std::path::PathBuf>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(root, state_dir);
    let node_id = load_existing_endpoint_id(&paths.identity_path())?.map(|id| id.to_string());
    let counts = sync_counts(&paths)?;
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    let workspace = open_read_only(root)?;
    let head = workspace_head(&workspace)?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)?;
    crate::print_json(&status_summary_json(
        node_id.as_deref(),
        &vault_id,
        &head,
        &counts,
        &state,
    ))?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct SyncCounts {
    allowlist: u64,
    capabilities: usize,
    revocations: u64,
}

fn sync_counts(paths: &mneme_sync::SyncPaths) -> Result<SyncCounts, crate::CliError> {
    let allowlist = mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
    let store = load_capability_store(paths)?;
    let revocations = load_revocations(paths)?;
    Ok(SyncCounts {
        allowlist: allowlist.len_u64(),
        capabilities: store.entries.len(),
        revocations: revocations.len_u64(),
    })
}

struct WorkspaceHead {
    status: mneme_store::WorkspaceStatus,
    digest: mneme_core::ContentDigest,
}

/// The head revision, sequence, generation and manifest digest of one
/// commit. The status and the digest are separate reads, so the digest is
/// kept only when the status read before and after it names the same
/// revision, sequence and generation; a commit in between restarts the read.
fn workspace_head(workspace: &mneme_store::Workspace) -> Result<WorkspaceHead, crate::CliError> {
    for _ in 0..HEAD_PIN_ATTEMPTS {
        let before = workspace.status().map_err(store_message)?;
        let digest = workspace.head_revision_digest().map_err(store_message)?;
        let after = workspace.status().map_err(store_message)?;
        let is_same_revision = before.revision == after.revision;
        let is_same_sequence = before.sequence == after.sequence;
        let is_same_generation = before.eligibility_generation == after.eligibility_generation;
        if is_same_revision && is_same_sequence && is_same_generation {
            return Ok(WorkspaceHead {
                status: after,
                digest,
            });
        }
    }
    Err(crate::CliError::Message(format!(
        "workspace head moved during each of {HEAD_PIN_ATTEMPTS} reads; retry when commits pause"
    )))
}

fn store_message(error: mneme_store::Failure) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn status_summary_json(
    node_id: Option<&str>,
    vault_id: &str,
    head: &WorkspaceHead,
    counts: &SyncCounts,
    state: &mneme_sync::SyncState,
) -> serde_json::Value {
    serde_json::json!({
        "identity": node_id,
        "nodeId": node_id,
        "vaultId": vault_id,
        "revision": head.status.revision.to_hex(),
        "headRevisionDigest": head.digest.to_hex(),
        "sequence": head.status.sequence,
        "allowlistCount": counts.allowlist,
        "capabilityCount": counts.capabilities,
        "revocationCount": counts.revocations,
        "receipts": state.receipts,
    })
}

struct SyncSecurity {
    secret_key: iroh::SecretKey,
    allowlist: mneme_sync::SharedAllowlist,
    revocations: mneme_sync::SharedRevocationSet,
}

fn open_sync_security(
    paths: &mneme_sync::SyncPaths,
    identity: Option<std::path::PathBuf>,
) -> Result<SyncSecurity, crate::CliError> {
    let secret_key = load_sync_identity(paths, identity)?;
    let allowlist = mneme_sync::SharedAllowlist::new(
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?,
    );
    let revocations = mneme_sync::SharedRevocationSet::new(
        mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?,
    );
    Ok(SyncSecurity {
        secret_key,
        allowlist,
        revocations,
    })
}

fn load_sync_identity(
    paths: &mneme_sync::SyncPaths,
    identity: Option<std::path::PathBuf>,
) -> Result<iroh::SecretKey, crate::CliError> {
    let identity_path = identity.unwrap_or_else(|| paths.identity_path());
    mneme_sync::load_or_create_secret_key(&identity_path).map_err(sync_error)
}

struct ServeSecurity {
    secret_key: iroh::SecretKey,
    paths: mneme_sync::SyncPaths,
}

fn open_serve_security(
    paths: &mneme_sync::SyncPaths,
    identity: Option<std::path::PathBuf>,
) -> Result<ServeSecurity, crate::CliError> {
    Ok(ServeSecurity {
        secret_key: load_sync_identity(paths, identity)?,
        paths: paths.clone(),
    })
}

/// Resolve and validate the transport, then warn when private-only found no
/// usable private relay or left a failed `--peer-relay` out of the route.
/// Validation, including every private-only refusal, happens before any
/// relay or peer is contacted.
fn sync_transport(
    rt: &SyncRuntime,
    request: route::TransportRequest<'_>,
) -> Result<route::TransportPlan, crate::CliError> {
    let plan = rt
        .block_on(route::TransportPlan::resolve(request))?
        .map_err(crate::CliError::Message)?;
    if plan.selection.status == relay::SelectionStatus::FailClosedBlocked {
        report_sync_warning(
            Err::<(), _>(
                "no private relay passed the relay probes; relays are disabled, so neither a failed private relay nor the public n0 relays are used",
            ),
            "relay",
        )?;
    }
    warn_blocked_peer_relays(&plan)?;
    Ok(plan)
}

fn warn_blocked_peer_relays(plan: &route::TransportPlan) -> Result<(), crate::CliError> {
    if !plan.blocked_peer_relays.is_empty() {
        report_sync_warning(
            Err::<(), _>(format!(
                "{} --peer-relay URL(s) failed the relay probes and are left out of the route",
                plan.blocked_peer_relays.len()
            )),
            "relay",
        )?;
    }
    if !plan.blocked_rendezvous_relays.is_empty() {
        report_sync_warning(
            Err::<(), _>(format!(
                "{} --rendezvous-relay URL(s) failed the relay probes and are left out of rendezvous routes",
                plan.blocked_rendezvous_relays.len()
            )),
            "relay",
        )?;
    }
    Ok(())
}

fn trusted_root_set(
    texts: &[String],
) -> Result<std::collections::BTreeSet<iroh::EndpointId>, crate::CliError> {
    texts
        .iter()
        .map(|text| mneme_sync::parse_endpoint_id(text))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()
        .map_err(sync_error)
}

fn bootstrap_peers(texts: &[String]) -> Result<Vec<iroh::EndpointId>, crate::CliError> {
    texts
        .iter()
        .map(|text| mneme_sync::parse_endpoint_id(text))
        .collect::<Result<Vec<_>, _>>()
        .map_err(sync_error)
}

struct ServeWorkspace {
    workspace: mneme_store::Workspace,
    vault_id: String,
    scope: mneme_core::ScopeId,
}

fn open_serve_workspace(
    root: &std::path::Path,
    paths: &mneme_sync::SyncPaths,
    scope: mneme_core::ScopeId,
) -> Result<ServeWorkspace, crate::CliError> {
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    let workspace = crate::open_workspace(root)?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)?;
    Ok(ServeWorkspace {
        workspace,
        vault_id,
        scope,
    })
}

struct ServeNode {
    security: ServeSecurity,
    trusted_roots: std::collections::BTreeSet<iroh::EndpointId>,
    discovery: mneme_sync::DiscoveryMode,
    relay: mneme_sync::RelayPreference,
}

impl ServeNode {
    async fn bind(self) -> Result<mneme_sync::SyncNode, crate::CliError> {
        mneme_sync::SyncNode::bind_with_live_policy(
            mneme_sync::SyncNodeConfig {
                secret_key: self.security.secret_key,
                allowlist: mneme_sync::SharedAllowlist::new(mneme_sync::PeerAllowlist::new()),
                revocations: mneme_sync::SharedRevocationSet::new(mneme_sync::RevocationSet::new()),
                trusted_roots: self.trusted_roots,
                clock: sync_clock(),
                discovery: self.discovery,
                relay: self.relay,
                bind_addrs: Vec::new(),
            },
            &self.security.paths,
        )
        .await
        .map_err(sync_error)
    }
}

struct ServeInputs {
    node: ServeNode,
    served: ServeWorkspace,
    /// Gossip bootstrap peers, or `None` when the gossip topic is not joined.
    gossip: Option<Vec<iroh::EndpointId>>,
    max_seconds: Option<u64>,
    ready_file: Option<std::path::PathBuf>,
}

fn run_serve(args: ServeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let rt = runtime()?;
    let inputs = prepare_serve(args, &rt)?;
    rt.block_on(serve_until_stopped(inputs))??;
    Ok(std::process::ExitCode::SUCCESS)
}

fn prepare_serve(args: ServeArgs, rt: &SyncRuntime) -> Result<ServeInputs, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let bootstrap = bootstrap_peers(&args.bootstrap)?;
    let plan = sync_transport(
        rt,
        route::TransportRequest {
            discovery: args.discovery,
            discovery_options: &args.discovery_options,
            no_relay: args.no_relay,
            relay: &args.relay,
            peer_relays: &[],
            bootstrap: &bootstrap,
            probe_timeout: RELAY_PROBE_TIMEOUT,
            fill_nonce: getrandom::fill,
        },
    )?;
    debug_assert!(
        plan.peer_relays.is_empty(),
        "serve names no --peer-relay and carries no peer route"
    );
    let paths = sync_paths(&args.root, args.state_dir);
    let security = open_serve_security(&paths, args.identity)?;
    let trusted_roots = trusted_root_set(&args.trusted_roots)?;
    // `publish_workspace` exports a portable bundle pinned by the workspace's shared commit lock.
    let served = open_serve_workspace(&args.root, &paths, scope)?;
    let (discovery, relay) = plan.engine_modes();
    let gossip = (!plan.is_private_only()).then_some(bootstrap);
    debug_assert_eq!(
        gossip.is_some(),
        !plan.is_private_only(),
        "the gossip topic is joined only outside private-only"
    );
    Ok(ServeInputs {
        node: serve_node(security, trusted_roots, discovery, relay),
        served,
        gossip,
        max_seconds: args.max_seconds,
        ready_file: args.ready_file,
    })
}

fn serve_node(
    security: ServeSecurity,
    trusted_roots: std::collections::BTreeSet<iroh::EndpointId>,
    discovery: mneme_sync::DiscoveryMode,
    relay: mneme_sync::RelayPreference,
) -> ServeNode {
    ServeNode {
        security,
        trusted_roots,
        discovery,
        relay,
    }
}

async fn serve_until_stopped(inputs: ServeInputs) -> Result<(), crate::CliError> {
    let ServeInputs {
        node,
        served,
        gossip,
        max_seconds,
        ready_file,
    } = inputs;
    let node = node.bind().await?;
    let rendezvous_refresh = match announce_rendezvous_if_configured(&node).await {
        Ok(refresh) => refresh,
        Err(error) => {
            report_sync_warning(node.shutdown().await, "sync node shutdown failed")?;
            return Err(error);
        }
    };
    let (snapshot, warning, _topic) = publish_and_gossip(&node, &served, gossip).await?;
    announce_ready(&node, &snapshot, ready_file.as_deref())?;
    wait_for_serve_stop(&node, rendezvous_refresh, max_seconds).await?;
    node.shutdown().await.map_err(sync_error)?;
    warning
}

/// If `node` uses [`mneme_sync::DiscoveryMode::PrivateRendezvous`], register
/// its signed announcement fail-closed before declaring readiness and return
/// the periodic refresh interval.
async fn announce_rendezvous_if_configured(
    node: &mneme_sync::SyncNode,
) -> Result<Option<std::time::Duration>, crate::CliError> {
    let mneme_sync::DiscoveryMode::PrivateRendezvous(config) = node.discovery_mode() else {
        return Ok(None);
    };
    let refresh_secs = (config.announcement_ttl_secs / RENDEZVOUS_REFRESH_DIVISOR)
        .max(MIN_RENDEZVOUS_REFRESH_SECS);
    let _discovered = node.discover_rendezvous_peers().await.map_err(sync_error)?;
    Ok(Some(std::time::Duration::from_secs(refresh_secs)))
}

async fn wait_for_serve_stop(
    node: &mneme_sync::SyncNode,
    rendezvous_refresh: Option<std::time::Duration>,
    max_seconds: Option<u64>,
) -> Result<(), crate::CliError> {
    let Some(interval_duration) = rendezvous_refresh else {
        return wait_for_stop(max_seconds).await;
    };
    let mut ticker = tokio::time::interval(interval_duration);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The initial registration already succeeded in `announce_rendezvous_if_configured`.
    ticker.tick().await;
    let stop = wait_for_stop(max_seconds);
    tokio::pin!(stop);
    loop {
        tokio::select! {
            result = &mut stop => return result,
            _ = ticker.tick() => {
                report_sync_warning(
                    node.discover_rendezvous_peers().await,
                    "private rendezvous refresh failed",
                )?;
            }
        }
    }
}

/// Publish the served scope and, unless `gossip` is `None`, join the vault's
/// gossip topic and announce the head on it.
async fn publish_and_gossip(
    node: &mneme_sync::SyncNode,
    served: &ServeWorkspace,
    gossip: Option<Vec<iroh::EndpointId>>,
) -> Result<
    (
        mneme_sync::VaultSnapshotInfo,
        Result<(), crate::CliError>,
        Option<mneme_sync::VaultGossipTopic>,
    ),
    crate::CliError,
> {
    let snapshot = node
        .publish_workspace(&served.workspace, &served.vault_id, &served.scope)
        .await
        .map_err(sync_error)?;
    let Some(bootstrap) = gossip else {
        return Ok((snapshot, Ok(()), None));
    };
    let mut topic = node
        .subscribe_gossip(&served.vault_id, bootstrap)
        .await
        .map_err(sync_error)?;
    let warning = report_sync_warning(
        topic.broadcast_head(&snapshot).await,
        "sync head announcement failed",
    );
    Ok((snapshot, warning, Some(topic)))
}

fn report_sync_warning<T>(
    operation: Result<T, impl std::fmt::Display>,
    context: &str,
) -> Result<(), crate::CliError> {
    use std::io::Write as _;

    if let Err(error) = operation {
        writeln!(std::io::stderr().lock(), "{context}: {error}").map_err(|error| {
            crate::CliError::Message(format!("cannot report {context}: {error}"))
        })?;
    }
    Ok(())
}

fn announce_ready(
    node: &mneme_sync::SyncNode,
    snapshot: &mneme_sync::VaultSnapshotInfo,
    ready_file: Option<&std::path::Path>,
) -> Result<(), crate::CliError> {
    let addrs: Vec<String> = node.addr().ip_addrs().map(ToString::to_string).collect();
    let ready = ready_json(node, snapshot, addrs);
    if let Some(path) = ready_file {
        write_ready_file(path, &ready, getrandom::fill)?;
    }
    crate::write_stdout(&format!("{ready}\n"))
}

fn ready_json(
    node: &mneme_sync::SyncNode,
    snapshot: &mneme_sync::VaultSnapshotInfo,
    addrs: Vec<String>,
) -> serde_json::Value {
    serde_json::json!({
        "nodeId": node.node_id().to_string(),
        "vaultId": snapshot.vault_id,
        "scope": snapshot.scope,
        "sequence": snapshot.sequence,
        "headRevision": snapshot.head_revision,
        "headRevisionDigest": snapshot.head_revision_digest.hex,
        "bundleHash": snapshot.bundle_hash,
        "addrs": addrs,
    })
}

async fn wait_for_stop(max_seconds: Option<u64>) -> Result<(), crate::CliError> {
    match max_seconds {
        Some(secs) => {
            tokio::select! {
                () = tokio::time::sleep(std::time::Duration::from_secs(secs)) => Ok(()),
                res = wait_for_shutdown_signal() => res,
            }
        }
        None => wait_for_shutdown_signal().await,
    }
}

async fn wait_for_shutdown_signal() -> Result<(), crate::CliError> {
    #[cfg(unix)]
    {
        if let Ok(mut sigterm) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                res = tokio::signal::ctrl_c() => {
                    res.map_err(|error| crate::CliError::Message(format!("wait for ctrl-c: {error}")))?;
                }
                _ = sigterm.recv() => {}
            }
            return Ok(());
        }
    }
    tokio::signal::ctrl_c()
        .await
        .map_err(|error| crate::CliError::Message(format!("wait for ctrl-c: {error}")))
}

fn parse_sync_peer_addrs(
    expected_peer: iroh::EndpointId,
    raw_addrs: &[String],
) -> Result<Vec<std::net::SocketAddr>, crate::CliError> {
    let mut parsed = Vec::with_capacity(raw_addrs.len());
    for raw in raw_addrs {
        parsed.push(parse_sync_peer_addr(expected_peer, raw)?);
    }
    Ok(parsed)
}

fn parse_sync_peer_addr(
    expected_peer: iroh::EndpointId,
    raw: &str,
) -> Result<std::net::SocketAddr, crate::CliError> {
    let addr_part = match raw.split_once('=') {
        Some((peer_text, addr_text)) => {
            let parsed_peer = mneme_sync::parse_endpoint_id(peer_text).map_err(sync_error)?;
            if parsed_peer != expected_peer {
                return Err(crate::CliError::Message(format!(
                    "--peer-addr peer {parsed_peer} does not match --peer {expected_peer}"
                )));
            }
            addr_text
        }
        None => raw,
    };
    addr_part
        .parse::<std::net::SocketAddr>()
        .map_err(|error| crate::CliError::Message(format!("invalid --peer-addr {raw:?}: {error}")))
}

fn run_pull(mut args: PullArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let (plan, custody) = prepare_pull(&mut args)?;
    let outcome = plan.execute(custody.as_ref())?;
    crate::print_json(&pull_outcome_json(&outcome))?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct PullPlan {
    destination: std::path::PathBuf,
    state_dir: std::path::PathBuf,
    security: SyncSecurity,
    target: PullTarget,
    cap_token: Option<mneme_sync::CapabilityToken>,
    transport: PullTransport,
}

struct PullTransport {
    runtime: SyncRuntime,
    discovery: mneme_sync::DiscoveryMode,
    relay: mneme_sync::RelayPreference,
}

impl PullTransport {
    /// Resolve the transport and the explicit route to `target`'s peer.
    fn open(args: &PullArgs, target: &mut PullTarget) -> Result<Self, crate::CliError> {
        let runtime = runtime()?;
        let plan = sync_transport(
            &runtime,
            route::TransportRequest {
                discovery: args.discovery,
                discovery_options: &args.discovery_options,
                no_relay: args.no_relay,
                relay: &args.relay,
                peer_relays: &args.peer_relays,
                bootstrap: &[],
                probe_timeout: RELAY_PROBE_TIMEOUT,
                fill_nonce: getrandom::fill,
            },
        )?;
        debug_assert!(
            plan.peer_relays.len() <= args.peer_relays.len(),
            "a blocked --peer-relay leaves the route"
        );
        debug_assert!(
            target.peer_addrs.len() <= args.peer_addrs.len(),
            "each --peer-addr yields at most one address"
        );
        target.route = plan.peer_route(target.peer, &target.peer_addrs);
        let (discovery, relay) = plan.engine_modes();
        Ok(Self {
            runtime,
            discovery,
            relay,
        })
    }
}

impl PullPlan {
    fn execute(
        self,
        custody: Option<&staging::PullCustody>,
    ) -> Result<mneme_sync::PullOutcome, crate::CliError> {
        let Self {
            destination,
            state_dir,
            security,
            target,
            cap_token,
            transport,
        } = self;
        staging::with_custody(custody, state_dir, |state_dir| {
            let request = pull_request(&destination, target.peer, target.scope, state_dir);
            pull_once(request, target.route, security, cap_token, transport)
        })
    }
}

fn prepare_pull(
    args: &mut PullArgs,
) -> Result<(PullPlan, Option<staging::PullCustody>), crate::CliError> {
    let state_dir = args.state_dir.take();
    let paths = sync_paths(&args.destination, state_dir);
    let mut target = open_pull_target(args)?;
    let transport = PullTransport::open(args, &mut target)?;
    let custody = pull_custody(&paths, &args.destination)?;
    let security = open_sync_security(&paths, args.identity.take())?;
    let cap_token = load_pull_capability(args.cap.as_deref())?;
    let plan = PullPlan {
        destination: std::mem::take(&mut args.destination),
        state_dir: paths.state_dir,
        security,
        target,
        cap_token,
        transport,
    };
    Ok((plan, custody))
}

fn pull_custody(
    paths: &mneme_sync::SyncPaths,
    destination: &std::path::Path,
) -> Result<Option<staging::PullCustody>, crate::CliError> {
    if paths.state_dir != destination.join("sync") {
        return Ok(None);
    }
    staging::PullCustody::open(destination)
}

struct PullTarget {
    peer: iroh::EndpointId,
    peer_addrs: Vec<std::net::SocketAddr>,
    /// The explicit route the transport plan built, if any.
    route: Option<iroh::EndpointAddr>,
    scope: mneme_core::ScopeId,
}

fn open_pull_target(args: &PullArgs) -> Result<PullTarget, crate::CliError> {
    let peer = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let peer_addrs = parse_sync_peer_addrs(peer, &args.peer_addrs)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    Ok(PullTarget {
        peer,
        peer_addrs,
        route: None,
        scope,
    })
}

fn load_pull_capability(
    cap: Option<&std::path::Path>,
) -> Result<Option<mneme_sync::CapabilityToken>, crate::CliError> {
    cap.map(mneme_sync::CapabilityToken::load)
        .transpose()
        .map_err(sync_error)
}

fn pull_request(
    destination: &std::path::Path,
    peer: iroh::EndpointId,
    scope: mneme_core::ScopeId,
    state_dir: std::path::PathBuf,
) -> mneme_sync::PullRequest {
    mneme_sync::PullRequest {
        peer,
        scope,
        destination: destination.to_path_buf(),
        state_dir: Some(state_dir),
        workspace_config: std::sync::Arc::new(crate::workspace_config),
    }
}

struct PullNode {
    secret_key: iroh::SecretKey,
    allowlist: mneme_sync::SharedAllowlist,
    revocations: mneme_sync::SharedRevocationSet,
    discovery: mneme_sync::DiscoveryMode,
    relay: mneme_sync::RelayPreference,
}

impl PullNode {
    async fn bind(self) -> Result<mneme_sync::SyncNode, crate::CliError> {
        mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
            secret_key: self.secret_key,
            allowlist: self.allowlist,
            revocations: self.revocations,
            trusted_roots: std::collections::BTreeSet::new(),
            clock: sync_clock(),
            discovery: self.discovery,
            relay: self.relay,
            bind_addrs: Vec::new(),
        })
        .await
        .map_err(sync_error)
    }
}

fn pull_node(
    security: SyncSecurity,
    discovery: mneme_sync::DiscoveryMode,
    relay: mneme_sync::RelayPreference,
) -> PullNode {
    PullNode {
        secret_key: security.secret_key,
        allowlist: security.allowlist,
        revocations: security.revocations,
        discovery,
        relay,
    }
}

fn pull_once(
    request: mneme_sync::PullRequest,
    route: Option<iroh::EndpointAddr>,
    security: SyncSecurity,
    cap_token: Option<mneme_sync::CapabilityToken>,
    transport: PullTransport,
) -> Result<mneme_sync::PullOutcome, crate::CliError> {
    let node = pull_node(security, transport.discovery, transport.relay);
    transport
        .runtime
        .block_on(pull_from_peer(node, route, cap_token, request))?
}

async fn pull_from_peer(
    node_config: PullNode,
    route: Option<iroh::EndpointAddr>,
    cap_token: Option<mneme_sync::CapabilityToken>,
    request: mneme_sync::PullRequest,
) -> Result<mneme_sync::PullOutcome, crate::CliError> {
    let node = node_config.bind().await?;
    if let Some(route) = route {
        node.add_peer_addr(route);
    }
    if matches!(
        node.discovery_mode(),
        mneme_sync::DiscoveryMode::PrivateRendezvous(_)
    ) && let Err(error) = node.discover_rendezvous_peers().await.map_err(sync_error)
    {
        report_sync_warning(node.shutdown().await, "sync node shutdown failed")?;
        return Err(error);
    }
    let outcome = pull_scope(&node, request, cap_token).await;
    let warning = report_sync_warning(node.shutdown().await, "sync node shutdown failed");
    outcome.and_then(|outcome| warning.map(|()| outcome))
}

async fn pull_scope(
    node: &mneme_sync::SyncNode,
    request: mneme_sync::PullRequest,
    cap_token: Option<mneme_sync::CapabilityToken>,
) -> Result<mneme_sync::PullOutcome, crate::CliError> {
    let result = match cap_token {
        Some(token) => {
            let vault_id = token
                .links
                .first()
                .map(|link| link.vault_id.clone())
                .ok_or_else(|| {
                    crate::CliError::Message("capability token has no links".to_owned())
                })?;
            node.pull_scope_with_capability(request, &vault_id, &token)
                .await
        }
        None => node.pull_scope(request).await,
    };
    result.map_err(sync_error)
}

fn pull_outcome_json(outcome: &mneme_sync::PullOutcome) -> serde_json::Value {
    serde_json::json!({
        "disposition": outcome.disposition.symbol(),
        "vaultId": outcome.snapshot.vault_id,
        "scope": outcome.snapshot.scope,
        "remoteRevision": outcome.snapshot.head_revision,
        "remoteSequence": outcome.snapshot.sequence,
        "localRevision": outcome.local_revision.to_hex(),
        "localSequence": outcome.local_sequence,
        "verifyHealthy": outcome.verify_report.is_healthy(),
        "blobsChecked": outcome.verify_report.blobs_checked,
        "bytesVerified": outcome.verify_report.bytes_verified,
        "rbsrRounds": outcome.stats.rbsr_rounds,
        "rbsrBytesSent": outcome.stats.control_bytes_sent,
        "rbsrBytesReceived": outcome.stats.control_bytes_received,
        "blobsFetched": outcome.stats.blobs_fetched,
        "blobBytesFetched": outcome.stats.blob_bytes_fetched,
    })
}

/// Random nonce byte length for unique atomic ready-file temp names.
const READY_FILE_NONCE_BYTES: usize = 16;

fn write_ready_file(
    path: &std::path::Path,
    value: &serde_json::Value,
    fill_nonce: fn(&mut [u8]) -> Result<(), getrandom::Error>,
) -> Result<(), crate::CliError> {
    use std::io::Write as _;

    let msg =
        |ctx: &str, err: &dyn std::fmt::Display| crate::CliError::Message(format!("{ctx}: {err}"));
    let encoded = serde_json::to_vec_pretty(value).map_err(|e| msg("encode ready file", &e))?;
    let parent = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent).map_err(|e| msg("create ready dir", &e))?;
    let mut nonce = [0_u8; READY_FILE_NONCE_BYTES];
    fill_nonce(&mut nonce).map_err(|e| msg("ready file nonce", &e))?;
    let tmp = parent.join(format!(
        ".mneme-ready-{}.tmp",
        mneme_core::encode_hex_bytes(&nonce)
    ));
    let fd = rustix::fs::open(
        &tmp,
        rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .map_err(|error| crate::CliError::Message(format!("create ready temp file: {error}")))?;
    let mut file = std::fs::File::from(fd);
    if let Err(error) = file.write_all(&encoded).and_then(|()| file.sync_all()) {
        drop(file);
        if std::fs::remove_file(&tmp).is_err() {
            // Cleanup of the temporary file is best-effort after a write failure.
        }
        return Err(crate::CliError::Message(format!(
            "write ready file: {error}"
        )));
    }
    drop(file);
    if let Err(error) = std::fs::rename(&tmp, path) {
        if std::fs::remove_file(&tmp).is_err() {
            // Cleanup of the temporary file is best-effort after a rename failure.
        }
        return Err(crate::CliError::Message(format!(
            "publish ready file: {error}"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn write_ready_file_handles_tmp_extension_and_does_not_follow_dot_tmp_symlink() -> TestResult {
        let dir = tempfile::tempdir()?;
        let sentinel = dir.path().join("sentinel.txt");
        std::fs::write(&sentinel, b"untouched")?;
        #[cfg(unix)]
        {
            let trap = dir.path().join("ready.tmp");
            std::os::unix::fs::symlink(&sentinel, &trap)?;
        }
        let target = dir.path().join("ready.json");
        let payload = serde_json::json!({ "ready": true });
        write_ready_file(&target, &payload, getrandom::fill).map_err(|e| e.to_string())?;
        assert_eq!(std::fs::read(&sentinel)?, b"untouched");
        let parsed: serde_json::Value = serde_json::from_slice(&std::fs::read(&target)?)?;
        assert_eq!(parsed["ready"], true);
        let tmp_named = dir.path().join("output.tmp");
        let tmp_payload = serde_json::json!({ "tmpTarget": true });
        write_ready_file(&tmp_named, &tmp_payload, getrandom::fill).map_err(|e| e.to_string())?;
        let parsed_tmp: serde_json::Value = serde_json::from_slice(&std::fs::read(&tmp_named)?)?;
        assert_eq!(parsed_tmp["tmpTarget"], true);
        Ok(())
    }
}
