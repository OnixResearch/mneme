//! Peer-to-peer Iroh sync commands (`mneme sync`).

use clap::{Subcommand, ValueEnum};

/// Address lookup / discovery mode for `mneme sync`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum DiscoveryArg {
    /// Local-first LAN discovery via mDNS with relays disabled.
    Mdns,
    /// LAN mDNS plus Mainline DHT and default relays.
    MdnsDht,
    /// Loopback / explicit `--peer-addr` only (no mDNS or DHT).
    Offline,
}

impl DiscoveryArg {
    fn into_modes(self) -> (mneme_sync::DiscoveryMode, mneme_sync::RelayPreference) {
        match self {
            DiscoveryArg::Mdns => (
                mneme_sync::DiscoveryMode::MdnsOnly,
                mneme_sync::RelayPreference::Disabled,
            ),
            DiscoveryArg::MdnsDht => (
                mneme_sync::DiscoveryMode::MdnsAndDht,
                mneme_sync::RelayPreference::Default,
            ),
            DiscoveryArg::Offline => (
                mneme_sync::DiscoveryMode::OfflineLoopback,
                mneme_sync::RelayPreference::Disabled,
            ),
        }
    }
}

/// Capability authority level for `mneme sync cap`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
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
    Serve {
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
        #[arg(long = "no-relay", visible_alias = "iroh-no-relay")]
        no_relay: bool,
        /// Discovery mode (`mdns` offline-first by default).
        #[arg(long, value_enum, default_value_t = DiscoveryArg::Mdns)]
        discovery: DiscoveryArg,
        /// Optional allowlisted gossip bootstrap peer NodeId(s).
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
    },
    /// Pull a scope from an authorized peer, verify over Iroh/Mneme, and ingest locally.
    Pull {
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
        #[arg(long = "no-relay", visible_alias = "iroh-no-relay")]
        no_relay: bool,
        /// Discovery mode (`mdns` offline-first by default).
        #[arg(long, value_enum, default_value_t = DiscoveryArg::Mdns)]
        discovery: DiscoveryArg,
    },
}

#[derive(Subcommand)]
pub(crate) enum CapCommand {
    /// Grant a new root Ed25519 capability token to a peer NodeId.
    Grant {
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
    },
    /// Delegate an attenuated capability link from an existing capability token.
    Delegate {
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
    },
    /// Issue a signed CRDT revocation tombstone targeting a capability link TokenId.
    Revoke {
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
    },
    /// List stored capabilities and CRDT revocation tombstones.
    List {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Optional override for the sync state directory (`<root>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
    /// Merge an exported CRDT revocation set file deterministically into local revocations.
    MergeRevocations {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Path to an exported `revocations.json` file.
        #[arg(long)]
        from: std::path::PathBuf,
        /// Optional override for the sync state directory (`<root>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
}

#[derive(Subcommand)]
pub(crate) enum PeerCommand {
    /// Add an Ed25519 NodeId to the explicit peer allowlist.
    Allow {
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
    },
    /// Remove an Ed25519 NodeId from the peer allowlist.
    Revoke {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Peer Ed25519 NodeId.
        #[arg(long)]
        peer: String,
        /// Optional override for the sync state directory (`<root>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
    /// List allowlisted peers.
    List {
        /// Workspace root directory.
        root: std::path::PathBuf,
        /// Optional override for the sync state directory (`<root>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
    },
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Identity { root, state_dir } => run_identity(&root, state_dir),
        Command::Peer { command } => run_peer(command),
        Command::Cap { command } => run_cap(command),
        Command::Status { root, state_dir } => run_status(&root, state_dir),
        Command::Serve {
            root,
            scope,
            state_dir,
            identity,
            no_relay,
            discovery,
            bootstrap,
            trusted_roots,
            max_seconds,
            ready_file,
        } => run_serve(ServeArgs {
            root,
            scope,
            state_dir,
            identity,
            no_relay,
            discovery,
            bootstrap,
            trusted_roots,
            max_seconds,
            ready_file,
        }),
        Command::Pull {
            destination,
            peer,
            scope,
            cap,
            peer_addrs,
            state_dir,
            identity,
            no_relay,
            discovery,
        } => run_pull(PullArgs {
            destination,
            peer,
            scope,
            cap,
            peer_addrs,
            state_dir,
            identity,
            no_relay,
            discovery,
        }),
    }
}

struct ServeArgs {
    root: std::path::PathBuf,
    scope: String,
    state_dir: Option<std::path::PathBuf>,
    identity: Option<std::path::PathBuf>,
    no_relay: bool,
    discovery: DiscoveryArg,
    bootstrap: Vec<String>,
    trusted_roots: Vec<String>,
    max_seconds: Option<u64>,
    ready_file: Option<std::path::PathBuf>,
}

struct PullArgs {
    destination: std::path::PathBuf,
    peer: String,
    scope: String,
    cap: Option<std::path::PathBuf>,
    peer_addrs: Vec<String>,
    state_dir: Option<std::path::PathBuf>,
    identity: Option<std::path::PathBuf>,
    no_relay: bool,
    discovery: DiscoveryArg,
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

fn runtime() -> Result<tokio::runtime::Runtime, crate::CliError> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|error| crate::CliError::Message(format!("tokio runtime: {error}")))
}

fn workspace_config() -> mneme_store::WorkspaceConfig {
    mneme_store::WorkspaceConfig::default()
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
        PeerCommand::Allow {
            root,
            peer,
            label,
            scopes,
            state_dir,
        } => {
            let paths = sync_paths(&root, state_dir);
            let node_id = mneme_sync::parse_endpoint_id(&peer).map_err(sync_error)?;
            let parsed_scopes = scopes
                .iter()
                .map(|text| crate::parse_scope_id(text))
                .collect::<Result<Vec<_>, _>>()?;
            let allowance = if parsed_scopes.is_empty() {
                mneme_sync::ScopeAllowance::Any
            } else {
                mneme_sync::ScopeAllowance::from_scopes(parsed_scopes)
            };
            let mut list =
                mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
            list.allow(mneme_sync::AllowedPeer {
                node_id,
                label: label.clone(),
                allowance: allowance.clone(),
            });
            list.save(&paths.allowlist_path()).map_err(sync_error)?;
            crate::print_json(&serde_json::json!({
                "action": "allowed",
                "nodeId": node_id.to_string(),
                "label": label,
                "allowance": allowance,
                "allowlistCount": list.len_u64(),
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        PeerCommand::Revoke {
            root,
            peer,
            state_dir,
        } => {
            let paths = sync_paths(&root, state_dir);
            let node_id = mneme_sync::parse_endpoint_id(&peer).map_err(sync_error)?;
            let mut list =
                mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
            let was_removed = list.revoke(node_id);
            list.save(&paths.allowlist_path()).map_err(sync_error)?;
            crate::print_json(&serde_json::json!({
                "action": if was_removed { "revoked" } else { "absent" },
                "nodeId": node_id.to_string(),
                "allowlistCount": list.len_u64(),
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        PeerCommand::List { root, state_dir } => {
            let paths = sync_paths(&root, state_dir);
            let list =
                mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
            let peers: Vec<_> = list
                .peers()
                .map(|peer| {
                    serde_json::json!({
                        "nodeId": peer.node_id.to_string(),
                        "label": peer.label,
                        "allowance": peer.allowance,
                    })
                })
                .collect();
            crate::print_json(&serde_json::json!({
                "stateDir": paths.state_dir.display().to_string(),
                "peers": peers,
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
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

fn load_existing_secret_key(
    path: &std::path::Path,
) -> Result<Option<iroh::SecretKey>, crate::CliError> {
    let has_identity = path.try_exists().map_err(|error| {
        crate::CliError::Message(format!("inspect identity {}: {error}", path.display()))
    })?;
    if !has_identity {
        return Ok(None);
    }
    mneme_sync::load_or_create_secret_key(path)
        .map(Some)
        .map_err(sync_error)
}

fn resolve_cli_vault_id(
    root: &std::path::Path,
    paths: &mneme_sync::SyncPaths,
) -> Result<String, crate::CliError> {
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    if let Some(vault_id) = state.vault_id {
        return Ok(vault_id);
    }
    let workspace = open_read_only(root)?;
    mneme_sync::resolve_vault_id(&workspace, &mneme_sync::SyncState::default()).map_err(sync_error)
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
        CapCommand::Grant {
            root,
            peer,
            scopes,
            authority,
            ttl_secs,
            max_depth,
            label,
            out,
            state_dir,
        } => {
            let paths = sync_paths(&root, state_dir);
            let key = mneme_sync::load_or_create_secret_key(&paths.identity_path())
                .map_err(sync_error)?;
            let subject = mneme_sync::parse_endpoint_id(&peer).map_err(sync_error)?;
            let scope = mneme_sync::CapabilityScope::parse_list(&scopes).map_err(sync_error)?;
            let vault_id = resolve_cli_vault_id(&root, &paths)?;
            let issued_at_secs = current_epoch_secs()?;
            let expires_at_secs = issued_at_secs.checked_add(ttl_secs).ok_or_else(|| {
                crate::CliError::Message("ttl_secs overflowed u64 timestamp".to_owned())
            })?;
            let token = mneme_sync::CapabilityToken::grant(
                &key,
                mneme_sync::GrantRequest {
                    vault_id: vault_id.clone(),
                    subject,
                    scope: scope.clone(),
                    authority: authority.into_authority(),
                    issued_at_secs,
                    expires_at_secs,
                    max_delegation_depth: max_depth,
                },
            )
            .map_err(sync_error)?;
            if let Some(out_path) = &out {
                token.save(out_path).map_err(sync_error)?;
            }
            let mut store = mneme_sync::CapabilityStore::load(&paths.capabilities_path())
                .map_err(sync_error)?;
            store
                .upsert(label.clone(), token.clone())
                .map_err(sync_error)?;
            store.save(&paths.capabilities_path()).map_err(sync_error)?;
            let leaf = token.leaf().ok_or_else(|| {
                crate::CliError::Message("granted token missing leaf link".to_owned())
            })?;
            crate::print_json(&serde_json::json!({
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
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        CapCommand::Delegate {
            root,
            token,
            peer,
            scopes,
            authority,
            ttl_secs,
            max_depth,
            label,
            out,
            state_dir,
        } => {
            let paths = sync_paths(&root, state_dir);
            let key = mneme_sync::load_or_create_secret_key(&paths.identity_path())
                .map_err(sync_error)?;
            let mut store = mneme_sync::CapabilityStore::load(&paths.capabilities_path())
                .map_err(sync_error)?;
            let parent_token = load_parent_token(&store, &token)?;
            let subject = mneme_sync::parse_endpoint_id(&peer).map_err(sync_error)?;
            let scope = mneme_sync::CapabilityScope::parse_list(&scopes).map_err(sync_error)?;
            let issued_at_secs = current_epoch_secs()?;
            let expires_at_secs = issued_at_secs.checked_add(ttl_secs).ok_or_else(|| {
                crate::CliError::Message("ttl_secs overflowed u64 timestamp".to_owned())
            })?;
            let delegated = parent_token
                .delegate(
                    &key,
                    mneme_sync::DelegateRequest {
                        subject,
                        scope,
                        authority: authority.into_authority(),
                        issued_at_secs,
                        expires_at_secs,
                        remaining_depth: max_depth,
                    },
                )
                .map_err(sync_error)?;
            if let Some(out_path) = &out {
                delegated.save(out_path).map_err(sync_error)?;
            }
            store
                .upsert(label.clone(), delegated.clone())
                .map_err(sync_error)?;
            store.save(&paths.capabilities_path()).map_err(sync_error)?;
            let leaf = delegated.leaf().ok_or_else(|| {
                crate::CliError::Message("delegated token missing leaf link".to_owned())
            })?;
            crate::print_json(&serde_json::json!({
                "action": "delegated",
                "tokenId": leaf.token_id.to_hex(),
                "parentId": leaf.parent_id.map(|id| id.to_hex()),
                "rootId": delegated.root_id().map(|id| id.to_hex()),
                "vaultId": leaf.vault_id,
                "issuer": leaf.issuer.to_string(),
                "subject": leaf.subject.to_string(),
                "authority": leaf.authority,
                "scope": leaf.scope,
                "issuedAtSecs": leaf.issued_at_secs,
                "expiresAtSecs": leaf.expires_at_secs,
                "remainingDepth": leaf.remaining_depth,
                "depth": delegated.links.len(),
                "label": label,
                "token": delegated,
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        CapCommand::Revoke {
            root,
            token_id,
            vault_id,
            reason,
            out,
            state_dir,
        } => {
            let paths = sync_paths(&root, state_dir);
            let key = mneme_sync::load_or_create_secret_key(&paths.identity_path())
                .map_err(sync_error)?;
            let target_id = mneme_sync::TokenId::from_hex(&token_id).map_err(sync_error)?;
            let store = mneme_sync::CapabilityStore::load(&paths.capabilities_path())
                .map_err(sync_error)?;
            let resolved_vault = match vault_id {
                Some(explicit) => explicit,
                None => match store
                    .find_by_token_id(target_id)
                    .and_then(|entry| entry.token.links.first())
                {
                    Some(link) => link.vault_id.clone(),
                    None => resolve_cli_vault_id(&root, &paths)?,
                },
            };
            let revoked_at_secs = current_epoch_secs()?;
            let tombstone = mneme_sync::RevocationTombstone::issue(
                &key,
                &resolved_vault,
                target_id,
                revoked_at_secs,
                reason.as_deref(),
            )
            .map_err(sync_error)?;
            let mut revocations =
                mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?;
            let _ = revocations.insert(tombstone.clone()).map_err(sync_error)?;
            revocations
                .save(&paths.revocations_path())
                .map_err(sync_error)?;
            if let Some(out_path) = &out {
                revocations.save(out_path).map_err(sync_error)?;
            }
            crate::print_json(&serde_json::json!({
                "action": "revoked",
                "tombstoneId": tombstone.tombstone_id.to_hex(),
                "targetTokenId": tombstone.target_token_id.to_hex(),
                "vaultId": tombstone.vault_id,
                "revoker": tombstone.revoker.to_string(),
                "revokedAtSecs": tombstone.revoked_at_secs,
                "reason": tombstone.reason,
                "revocationCount": revocations.len_u64(),
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        CapCommand::List { root, state_dir } => {
            let paths = sync_paths(&root, state_dir);
            let key = load_existing_secret_key(&paths.identity_path())?;
            let store = mneme_sync::CapabilityStore::load(&paths.capabilities_path())
                .map_err(sync_error)?;
            let revocations =
                mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?;
            let now_secs = current_epoch_secs()?;
            let local_id = key.as_ref().map(iroh::SecretKey::public);
            let capabilities: Vec<_> = store
                .entries
                .iter()
                .filter_map(|entry| {
                    let leaf = entry.token.leaf()?;
                    Some(serde_json::json!({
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
                        "revoked": is_token_revoked_locally(&entry.token, &revocations, local_id),
                        "remainingDepth": leaf.remaining_depth,
                        "depth": entry.token.links.len(),
                    }))
                })
                .collect();
            let tombstones: Vec<_> = revocations
                .tombstones()
                .map(|item| {
                    serde_json::json!({
                        "tombstoneId": item.tombstone_id.to_hex(),
                        "targetTokenId": item.target_token_id.to_hex(),
                        "vaultId": item.vault_id,
                        "revoker": item.revoker.to_string(),
                        "revokedAtSecs": item.revoked_at_secs,
                        "reason": item.reason,
                    })
                })
                .collect();
            let node_id = local_id.map(|id| id.to_string());
            crate::print_json(&serde_json::json!({
                "stateDir": paths.state_dir.display().to_string(),
                "identity": node_id,
                "nodeId": node_id,
                "capabilities": capabilities,
                "revocationCount": revocations.len_u64(),
                "revocations": tombstones,
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
        CapCommand::MergeRevocations {
            root,
            from,
            state_dir,
        } => {
            let paths = sync_paths(&root, state_dir);
            let incoming = mneme_sync::RevocationSet::load(&from).map_err(sync_error)?;
            let mut local =
                mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?;
            let inserted = local.merge(&incoming).map_err(sync_error)?;
            local.save(&paths.revocations_path()).map_err(sync_error)?;
            crate::print_json(&serde_json::json!({
                "action": "merged",
                "inserted": inserted,
                "revocationCount": local.len_u64(),
            }))?;
            Ok(std::process::ExitCode::SUCCESS)
        }
    }
}

fn run_status(
    root: &std::path::Path,
    state_dir: Option<std::path::PathBuf>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(root, state_dir);
    let node_id =
        load_existing_secret_key(&paths.identity_path())?.map(|key| key.public().to_string());
    let allowlist = mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
    let cap_store =
        mneme_sync::CapabilityStore::load(&paths.capabilities_path()).map_err(sync_error)?;
    let revocations =
        mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?;
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    let workspace = open_read_only(root)?;
    let ws_status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let head_digest = workspace
        .head_revision_digest()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)?;
    crate::print_json(&serde_json::json!({
        "identity": node_id,
        "nodeId": node_id,
        "vaultId": vault_id,
        "revision": ws_status.revision.to_hex(),
        "headRevisionDigest": head_digest.to_hex(),
        "sequence": ws_status.sequence,
        "allowlistCount": allowlist.len_u64(),
        "capabilityCount": cap_store.entries.len(),
        "revocationCount": revocations.len_u64(),
        "receipts": state.receipts,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_serve(args: ServeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let scope = crate::parse_scope_id(&args.scope)?;
    let identity_path = args.identity.unwrap_or_else(|| paths.identity_path());
    let secret_key = mneme_sync::load_or_create_secret_key(&identity_path).map_err(sync_error)?;
    let allowlist = mneme_sync::SharedAllowlist::new(
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?,
    );
    let revocations = mneme_sync::SharedRevocationSet::new(
        mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?,
    );
    let trusted_roots = args
        .trusted_roots
        .iter()
        .map(|text| mneme_sync::parse_endpoint_id(text))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()
        .map_err(sync_error)?;
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    // `publish_workspace` exports a portable bundle pinned by the workspace's shared commit lock.
    let workspace = crate::open_workspace(&args.root)?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)?;
    let bootstrap = args
        .bootstrap
        .iter()
        .map(|text| mneme_sync::parse_endpoint_id(text))
        .collect::<Result<Vec<_>, _>>()
        .map_err(sync_error)?;
    let (discovery, mut relay) = args.discovery.into_modes();
    if args.no_relay {
        relay = mneme_sync::RelayPreference::Disabled;
    }
    let rt = runtime()?;
    rt.block_on(async move {
        let node = mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
            secret_key,
            allowlist,
            revocations,
            trusted_roots,
            clock: sync_clock(),
            discovery,
            relay,
            bind_addrs: Vec::new(),
        })
        .await
        .map_err(sync_error)?;
        let snapshot = node
            .publish_workspace(&workspace, &vault_id, &scope)
            .await
            .map_err(sync_error)?;
        let mut topic = node
            .subscribe_gossip(&vault_id, bootstrap)
            .await
            .map_err(sync_error)?;
        let _ = topic.broadcast_head(&snapshot).await;

        let addr = node.addr();
        let addrs: Vec<String> = addr.ip_addrs().map(ToString::to_string).collect();
        let ready = serde_json::json!({
            "nodeId": node.node_id().to_string(),
            "vaultId": snapshot.vault_id,
            "scope": snapshot.scope,
            "sequence": snapshot.sequence,
            "headRevision": snapshot.head_revision,
            "headRevisionDigest": snapshot.head_revision_digest.hex,
            "bundleHash": snapshot.bundle_hash,
            "addrs": addrs,
        });
        if let Some(ready_path) = &args.ready_file {
            write_ready_file(ready_path, &ready)?;
        }
        crate::write_stdout(&format!("{ready}\n"))?;

        match args.max_seconds {
            Some(secs) => {
                tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
            }
            None => {
                wait_for_shutdown_signal().await?;
            }
        }
        node.shutdown().await.map_err(sync_error)?;
        Ok(std::process::ExitCode::SUCCESS)
    })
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
            None => raw.as_str(),
        };
        let sock = addr_part.parse::<std::net::SocketAddr>().map_err(|error| {
            crate::CliError::Message(format!("invalid --peer-addr {raw:?}: {error}"))
        })?;
        parsed.push(sock);
    }
    Ok(parsed)
}

fn run_pull(args: PullArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let has_custom_state_dir = args.state_dir.is_some();
    let paths = sync_paths(&args.destination, args.state_dir);
    let peer = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let peer_addrs = parse_sync_peer_addrs(peer, &args.peer_addrs)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    let identity_path = args.identity.unwrap_or_else(|| paths.identity_path());
    let secret_key = mneme_sync::load_or_create_secret_key(&identity_path).map_err(sync_error)?;
    let allowlist = mneme_sync::SharedAllowlist::new(
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?,
    );
    let revocations = mneme_sync::SharedRevocationSet::new(
        mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(sync_error)?,
    );
    let cap_token = args
        .cap
        .as_deref()
        .map(mneme_sync::CapabilityToken::load)
        .transpose()
        .map_err(sync_error)?;
    let (discovery, mut relay) = args.discovery.into_modes();
    if args.no_relay {
        relay = mneme_sync::RelayPreference::Disabled;
    }

    // If `destination` was pre-initialized only with `<destination>/sync` before
    // the initial restore, move `sync/` aside so `portability::restore` can
    // atomically create a fresh workspace at `destination`, then restore `sync/`.
    let staged_sync = if !has_custom_state_dir {
        stage_preexisting_sync_dir(&args.destination)?
    } else {
        None
    };

    let effective_state_dir = staged_sync
        .as_ref()
        .map(|staged| staged.temp_sync_dir.clone())
        .unwrap_or_else(|| paths.state_dir.clone());

    let rt = runtime()?;
    let result = rt.block_on(async move {
        let node = mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
            secret_key,
            allowlist,
            revocations,
            trusted_roots: std::collections::BTreeSet::new(),
            clock: sync_clock(),
            discovery,
            relay,
            bind_addrs: Vec::new(),
        })
        .await
        .map_err(sync_error)?;
        if !peer_addrs.is_empty() {
            let mut addr = iroh::EndpointAddr::new(peer);
            for sock in peer_addrs {
                addr = addr.with_ip_addr(sock);
            }
            node.add_peer_addr(addr);
        }
        let pull_req = mneme_sync::PullRequest {
            peer,
            scope,
            destination: args.destination.clone(),
            state_dir: Some(effective_state_dir),
            workspace_config: std::sync::Arc::new(workspace_config),
        };
        let result = match cap_token {
            Some(token) => {
                let vault_id = token
                    .links
                    .first()
                    .map(|link| link.vault_id.clone())
                    .ok_or_else(|| {
                        crate::CliError::Message("capability token has no links".to_owned())
                    })?;
                node.pull_scope_with_capability(pull_req, &vault_id, &token)
                    .await
            }
            None => node.pull_scope(pull_req).await,
        };
        let _ = node.shutdown().await;
        result.map_err(sync_error)
    });

    let outcome = match result {
        Ok(outcome) => {
            if let Some(staged) = staged_sync {
                restore_staged_sync_dir(staged)?;
            }
            outcome
        }
        Err(error) => {
            if let Some(staged) = staged_sync {
                let _ = restore_staged_sync_dir(staged);
            }
            return Err(error);
        }
    };

    crate::print_json(&serde_json::json!({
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
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct StagedSyncDir {
    _temp: tempfile::TempDir,
    temp_sync_dir: std::path::PathBuf,
    destination: std::path::PathBuf,
}

fn stage_preexisting_sync_dir(
    destination: &std::path::Path,
) -> Result<Option<StagedSyncDir>, crate::CliError> {
    if !destination.is_dir() || destination.join(mneme_store::LEDGER_FILE).exists() {
        return Ok(None);
    }
    let sync_dir = destination.join("sync");
    if !sync_dir.is_dir() {
        return Ok(None);
    }
    let entries: Vec<_> = std::fs::read_dir(destination)
        .map_err(|error| crate::CliError::Message(format!("read destination: {error}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| crate::CliError::Message(format!("scan destination: {error}")))?;
    if entries.len() != 1 || entries[0].file_name() != "sync" {
        return Ok(None);
    }
    let parent = destination
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let temp = tempfile::Builder::new()
        .prefix(".mneme-sync-stage-")
        .tempdir_in(parent)
        .map_err(|error| crate::CliError::Message(format!("stage sync tempdir: {error}")))?;
    let temp_sync_dir = temp.path().join("sync");
    std::fs::rename(&sync_dir, &temp_sync_dir)
        .map_err(|error| crate::CliError::Message(format!("move sync dir: {error}")))?;
    std::fs::remove_dir(destination)
        .map_err(|error| crate::CliError::Message(format!("clean pre-restore dir: {error}")))?;
    Ok(Some(StagedSyncDir {
        _temp: temp,
        temp_sync_dir,
        destination: destination.to_path_buf(),
    }))
}

fn restore_staged_sync_dir(staged: StagedSyncDir) -> Result<(), crate::CliError> {
    std::fs::create_dir_all(&staged.destination)
        .map_err(|error| crate::CliError::Message(format!("ensure destination dir: {error}")))?;
    let target_sync = staged.destination.join("sync");
    if !target_sync.exists() {
        std::fs::rename(&staged.temp_sync_dir, &target_sync)
            .map_err(|error| crate::CliError::Message(format!("restore sync dir: {error}")))?;
    }
    Ok(())
}

fn write_ready_file(
    path: &std::path::Path,
    value: &serde_json::Value,
) -> Result<(), crate::CliError> {
    let encoded = serde_json::to_vec_pretty(value)
        .map_err(|error| crate::CliError::Message(format!("encode ready file: {error}")))?;
    if let Some(parent) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|error| crate::CliError::Message(format!("create ready dir: {error}")))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, encoded)
        .map_err(|error| crate::CliError::Message(format!("write ready file: {error}")))?;
    std::fs::rename(&tmp, path)
        .map_err(|error| crate::CliError::Message(format!("publish ready file: {error}")))
}
