//! Peer-to-peer Iroh sync commands (`mneme sync`).

use std::io::Write;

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
        /// Discovery mode (`mdns` offline-first by default).
        #[arg(long, value_enum, default_value_t = DiscoveryArg::Mdns)]
        discovery: DiscoveryArg,
        /// Optional allowlisted gossip bootstrap peer NodeId(s).
        #[arg(long = "bootstrap")]
        bootstrap: Vec<String>,
        /// Optional bounded serve duration in seconds (omitted = wait for Ctrl-C).
        #[arg(long)]
        max_seconds: Option<u64>,
        /// Optional path where readiness JSON is written atomically once bound.
        #[arg(long)]
        ready_file: Option<std::path::PathBuf>,
    },
    /// Pull a scope from an allowlisted peer, verify over Iroh/Mneme, and ingest locally.
    Pull {
        /// Destination workspace directory (created if absent, updated/checked if present).
        destination: std::path::PathBuf,
        /// Authorized source peer Ed25519 NodeId.
        #[arg(long)]
        peer: String,
        /// Scope to pull (`class:local`).
        #[arg(long)]
        scope: String,
        /// Explicit peer socket address(es) (`ip:port`), supplementing discovery.
        #[arg(long = "peer-addr")]
        peer_addrs: Vec<std::net::SocketAddr>,
        /// Optional sync state directory (`<destination>/sync` by default).
        #[arg(long)]
        state_dir: Option<std::path::PathBuf>,
        /// Discovery mode (`mdns` offline-first by default).
        #[arg(long, value_enum, default_value_t = DiscoveryArg::Mdns)]
        discovery: DiscoveryArg,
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
        Command::Status { root, state_dir } => run_status(&root, state_dir),
        Command::Serve {
            root,
            scope,
            state_dir,
            discovery,
            bootstrap,
            max_seconds,
            ready_file,
        } => run_serve(ServeArgs {
            root,
            scope,
            state_dir,
            discovery,
            bootstrap,
            max_seconds,
            ready_file,
        }),
        Command::Pull {
            destination,
            peer,
            scope,
            peer_addrs,
            state_dir,
            discovery,
        } => run_pull(PullArgs {
            destination,
            peer,
            scope,
            peer_addrs,
            state_dir,
            discovery,
        }),
    }
}

struct ServeArgs {
    root: std::path::PathBuf,
    scope: String,
    state_dir: Option<std::path::PathBuf>,
    discovery: DiscoveryArg,
    bootstrap: Vec<String>,
    max_seconds: Option<u64>,
    ready_file: Option<std::path::PathBuf>,
}

struct PullArgs {
    destination: std::path::PathBuf,
    peer: String,
    scope: String,
    peer_addrs: Vec<std::net::SocketAddr>,
    state_dir: Option<std::path::PathBuf>,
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
            let removed = list.revoke(node_id);
            list.save(&paths.allowlist_path()).map_err(sync_error)?;
            crate::print_json(&serde_json::json!({
                "action": if removed { "revoked" } else { "absent" },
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

fn run_status(
    root: &std::path::Path,
    state_dir: Option<std::path::PathBuf>,
) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(root, state_dir);
    let key = mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    let allowlist = mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?;
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    let workspace = crate::open_workspace(root)?;
    let ws_status = workspace
        .status()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let head_digest = workspace
        .head_revision_digest()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)?;
    crate::print_json(&serde_json::json!({
        "nodeId": key.public().to_string(),
        "vaultId": vault_id,
        "revision": ws_status.revision.to_hex(),
        "headRevisionDigest": head_digest.to_hex(),
        "sequence": ws_status.sequence,
        "allowlistCount": allowlist.len_u64(),
        "receipts": state.receipts,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_serve(args: ServeArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let paths = sync_paths(&args.root, args.state_dir);
    let scope = crate::parse_scope_id(&args.scope)?;
    let secret_key =
        mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    let allowlist = mneme_sync::SharedAllowlist::new(
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?,
    );
    let state = mneme_sync::SyncState::load(&paths.state_path()).map_err(sync_error)?;
    let workspace = crate::open_workspace(&args.root)?;
    let vault_id = mneme_sync::resolve_vault_id(&workspace, &state).map_err(sync_error)?;
    let bootstrap = args
        .bootstrap
        .iter()
        .map(|text| mneme_sync::parse_endpoint_id(text))
        .collect::<Result<Vec<_>, _>>()
        .map_err(sync_error)?;
    let (discovery, relay) = args.discovery.into_modes();
    let rt = runtime()?;
    rt.block_on(async move {
        let node = mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
            secret_key,
            allowlist,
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
        println!("{ready}");
        let _ = std::io::stdout().flush();

        match args.max_seconds {
            Some(secs) => {
                tokio::time::sleep(std::time::Duration::from_secs(secs)).await;
            }
            None => {
                tokio::signal::ctrl_c().await.map_err(|error| {
                    crate::CliError::Message(format!("wait for ctrl-c: {error}"))
                })?;
            }
        }
        node.shutdown().await.map_err(sync_error)?;
        Ok(std::process::ExitCode::SUCCESS)
    })
}

fn run_pull(args: PullArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let custom_state_dir = args.state_dir.is_some();
    let paths = sync_paths(&args.destination, args.state_dir);
    let peer = mneme_sync::parse_endpoint_id(&args.peer).map_err(sync_error)?;
    let scope = crate::parse_scope_id(&args.scope)?;
    let secret_key =
        mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(sync_error)?;
    let allowlist = mneme_sync::SharedAllowlist::new(
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(sync_error)?,
    );
    let (discovery, relay) = args.discovery.into_modes();

    // If `destination` was pre-initialized only with `<destination>/sync` before
    // the initial restore, move `sync/` aside so `portability::restore` can
    // atomically create a fresh workspace at `destination`, then restore `sync/`.
    let staged_sync = if !custom_state_dir {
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
            discovery,
            relay,
            bind_addrs: Vec::new(),
        })
        .await
        .map_err(sync_error)?;
        if !args.peer_addrs.is_empty() {
            let mut addr = iroh::EndpointAddr::new(peer);
            for sock in args.peer_addrs {
                addr = addr.with_ip_addr(sock);
            }
            node.add_peer_addr(addr);
        }
        let result = node
            .pull_scope(mneme_sync::PullRequest {
                peer,
                scope,
                destination: args.destination.clone(),
                state_dir: Some(effective_state_dir),
                workspace_config: std::sync::Arc::new(workspace_config),
            })
            .await;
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
