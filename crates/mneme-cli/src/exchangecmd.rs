//! Device-key custody, peer trust, and shared-folder record exchange.

use super::*;

const TRUST_SCHEMA: &str = "mneme-record-exchange-trust-v2";
const MAX_TRUST_BYTES: u64 = 64 * 1024;
const MAX_EXCHANGE_FILES: usize = 4_096;
const MAX_EXCHANGE_TOTAL_BYTES: usize = 64 * 1024 * 1024;
/// Where a device's directory keeps the chunks of large sources its bundles
/// name: `assets/<digest>/<index>.chunk`.
const ASSET_DIRECTORY: &str = "assets";
/// The most rejected chunks one import reports for one bundle.
const MAX_REPORTED_REJECTIONS: usize = 4_096;

/// Commands for a device's signed exchange directory.
#[derive(Subcommand)]
pub(crate) enum Command {
    /// Export this workspace's authored records to its device directory.
    Export {
        /// Workspace root, normally the vault's `.mneme` directory.
        root: std::path::PathBuf,
        /// Shared exchange folder synchronized between devices.
        folder: std::path::PathBuf,
        /// Stable device identity used for the exchange directory.
        #[arg(long)]
        device: String,
        /// A scope to share, as class:local; repeat for several. Records in
        /// other scopes stay on this device.
        #[arg(long = "scope", required = true)]
        scopes: Vec<String>,
    },
    /// Import every trusted peer bundle, applying deletion barriers first.
    Import {
        /// Workspace root, normally the vault's `.mneme` directory.
        root: std::path::PathBuf,
        /// Shared exchange folder synchronized between devices.
        folder: std::path::PathBuf,
        /// This device identity; its own directory is not imported.
        #[arg(long)]
        device: String,
        /// Local coordinator attribution for imported records.
        #[arg(long, default_value = "local-operator")]
        actor: String,
    },
    /// Trust one peer's public key; this never accepts a key from a bundle.
    Trust {
        /// Stable issuer identity shown by the peer's export command.
        #[arg(long)]
        issuer: String,
        /// 32-byte Ed25519 public key as 64 hexadecimal digits.
        #[arg(long)]
        public_key: String,
        /// A scope accepted from this peer, as class:local; repeat for
        /// several. A bundle carrying any other scope is refused.
        #[arg(long = "scope", required = true)]
        scopes: Vec<String>,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct TrustDocument {
    schema: String,
    #[serde(default = "empty_peer_map")]
    peers: std::collections::BTreeMap<String, TrustedPeer>,
}

/// One trusted peer: its key and the scopes accepted from it.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct TrustedPeer {
    public_key: String,
    scopes: std::collections::BTreeSet<String>,
}

fn empty_peer_map() -> std::collections::BTreeMap<String, TrustedPeer> {
    std::collections::BTreeMap::new()
}

struct BundleFile {
    path: std::path::PathBuf,
    issuer: String,
    bundle: mneme_memory::exchange::AuthenticatedBundle,
}

/// Execute one exchange command.
pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Export {
            root,
            folder,
            device,
            scopes,
        } => export(&root, &folder, &device, &parse_scopes(&scopes)?),
        Command::Import {
            root,
            folder,
            device,
            actor,
        } => import(&root, &folder, &device, &actor),
        Command::Trust {
            issuer,
            public_key,
            scopes,
        } => trust(&issuer, &public_key, parse_scopes(&scopes)?),
    }
}

/// The scopes named on the command line, each as class:local.
fn parse_scopes(
    texts: &[String],
) -> Result<std::collections::BTreeSet<mneme_core::ScopeId>, crate::CliError> {
    texts
        .iter()
        .map(|text| crate::parse_scope_id(text))
        .collect()
}

fn export(
    root: &std::path::Path,
    folder: &std::path::Path,
    device: &str,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<std::process::ExitCode, crate::CliError> {
    validate_device(device)?;
    let config = exchange_config_directory()?;
    create_private_directory(&config)?;
    let secret = read_or_create_secret(&config.join("devices").join(format!("{device}.key")))?;
    let workspace = crate::open_workspace(root)?;
    let export = mneme_memory::exchange::export_workspace(&workspace, device, &secret, scopes)
        .map_err(exchange_error)?;
    let device_directory = folder.join(device);
    std::fs::create_dir_all(&device_directory).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot create exchange directory {}: {error}",
            device_directory.display()
        ))
    })?;
    let directory_metadata = std::fs::symlink_metadata(&device_directory).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot inspect exchange directory {}: {error}",
            device_directory.display()
        ))
    })?;
    if !directory_metadata.file_type().is_dir() {
        return Err(crate::CliError::Message(
            "device exchange path must be a real directory".to_owned(),
        ));
    }
    let assets = write_assets(&workspace, &device_directory, &export.assets)?;
    let digest = mneme_core::ContentDigest::of_source_bytes(export.bundle.as_bytes()).to_hex();
    let output = device_directory.join(format!("{digest}.json"));
    // The bundle is written after its chunks, so a peer that sees the bundle
    // finds whatever chunks were ready.
    write_immutable(&output, export.bundle.as_bytes())?;
    let public_key = mneme_memory::exchange::public_key(&secret);
    crate::print_json(&serde_json::json!({
        "issuer": device,
        "publicKey": hex_bytes(&public_key),
        "scopes": scopes.iter().map(ToString::to_string).collect::<Vec<_>>(),
        "bundle": output,
        "bytes": export.bundle.len(),
        "assets": assets,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn import(
    root: &std::path::Path,
    folder: &std::path::Path,
    device: &str,
    actor: &str,
) -> Result<std::process::ExitCode, crate::CliError> {
    validate_device(device)?;
    if actor.trim().is_empty() || actor.len() > 128 {
        return Err(crate::CliError::Message(
            "exchange actor must be non-empty and at most 128 bytes".to_owned(),
        ));
    }
    let policy = trusted_policy(&read_trust(
        &exchange_config_directory()?.join("trust.json"),
    )?)?;
    let files = collect_bundle_files(folder, device)?;
    let mut bundles = authenticate_files(files, &policy)?;
    bundles.sort_by(|left, right| {
        (&left.issuer, left.bundle.digest()).cmp(&(&right.issuer, right.bundle.digest()))
    });
    let mut workspace = crate::open_workspace(root)?;
    for file in &bundles {
        for barrier in file.bundle.barriers() {
            mneme_retention::Engine::new(&mut workspace)
                .apply_exchange_barrier(&file.issuer, barrier)
                .map_err(|error| {
                    crate::CliError::Message(format!(
                        "cannot apply exchange deletion barrier from {}: {error}",
                        file.issuer
                    ))
                })?;
        }
    }
    let mut outcomes = Vec::with_capacity(bundles.len());
    for file in bundles {
        let chunks = receive_assets(&workspace, folder, &file)?;
        let outcome = mneme_memory::exchange::import_records(&mut workspace, file.bundle, actor)
            .map_err(exchange_error)?;
        outcomes.push(serde_json::json!({
            "issuer": file.issuer,
            "bundle": file.path,
            "imported": outcome.imported.len(),
            "alreadyPresent": outcome.already_present.len(),
            "decisionsRetained": outcome.decisions.len(),
            "waitingForAssets": outcome.deferred.len(),
            "refusedAssets": outcome.refused.iter().map(|digest| digest.to_hex()).collect::<Vec<_>>(),
            "chunks": chunks,
        }));
    }
    let pending = mneme_memory::exchange::pending_assets(&workspace).map_err(exchange_error)?;
    crate::print_json(&serde_json::json!({
        "barriersAppliedBeforeRecords": true,
        "bundles": outcomes,
        "pendingAssets": pending.iter().map(|asset| serde_json::json!({
            "issuer": asset.issuer,
            "source": asset.source.to_hex(),
            "digest": asset.digest.to_hex(),
            "bytes": asset.byte_length,
            "receivedChunks": asset.received,
            "chunks": asset.total,
        })).collect::<Vec<_>>(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

/// Write each asset's chunks into the device directory. A chunk already
/// there at its length is kept; anything else there is replaced, since the
/// workspace's bytes are the asset's.
fn write_assets(
    workspace: &mneme_store::Workspace,
    device_directory: &std::path::Path,
    assets: &[mneme_memory::exchange::Asset],
) -> Result<Vec<serde_json::Value>, crate::CliError> {
    let mut written = Vec::with_capacity(assets.len());
    for asset in assets {
        let directory = device_directory
            .join(ASSET_DIRECTORY)
            .join(asset.digest.to_hex());
        std::fs::create_dir_all(&directory).map_err(|error| {
            crate::CliError::Message(format!(
                "cannot create asset directory {}: {error}",
                directory.display()
            ))
        })?;
        let mut fresh = 0_u32;
        for index in 0..asset.chunk_count() {
            let path = directory.join(chunk_file_name(index));
            let chunk = mneme_memory::exchange::asset_chunk(workspace, asset, index)
                .map_err(exchange_error)?;
            let is_whole = std::fs::symlink_metadata(&path).is_ok_and(|metadata| {
                metadata.file_type().is_file()
                    && u64::try_from(chunk.len()).ok() == Some(metadata.len())
            });
            if !is_whole {
                write_atomic(&path, &chunk)?;
                fresh = fresh.saturating_add(1);
            }
        }
        written.push(serde_json::json!({
            "source": asset.source.to_hex(),
            "digest": asset.digest.to_hex(),
            "bytes": asset.byte_length,
            "chunks": asset.chunk_count(),
            "writtenChunks": fresh,
        }));
    }
    Ok(written)
}

/// Offer every chunk the peer's directory holds for the bundle's assets; the
/// workspace keeps those that match the signed manifest. A chunk that does
/// not is reported and left for the peer to replace; a chunk not there yet
/// is waited for.
fn receive_assets(
    workspace: &mneme_store::Workspace,
    folder: &std::path::Path,
    file: &BundleFile,
) -> Result<serde_json::Value, crate::CliError> {
    let mut received = 0_u32;
    let mut rejected = Vec::new();
    for asset in file.bundle.assets() {
        let directory = folder
            .join(&file.issuer)
            .join(ASSET_DIRECTORY)
            .join(asset.digest.to_hex());
        for index in 0..asset.chunk_count() {
            let path = directory.join(chunk_file_name(index));
            let Some(bytes) = read_chunk_file(&path, asset.chunk_bytes)? else {
                continue;
            };
            match mneme_memory::exchange::receive_chunk(
                workspace,
                &file.bundle,
                asset.digest,
                index,
                &bytes,
            ) {
                Ok(receipt) => {
                    if receipt.is_new {
                        received = received.saturating_add(1);
                    }
                }
                Err(mneme_memory::exchange::Error::CorruptChunk)
                    if rejected.len() >= MAX_REPORTED_REJECTIONS => {}
                Err(mneme_memory::exchange::Error::CorruptChunk) => {
                    rejected.push(serde_json::json!({
                        "asset": asset.digest.to_hex(),
                        "chunk": index,
                        "reason": "does not match its signed manifest",
                    }));
                }
                // The import that follows reports the asset refused.
                Err(mneme_memory::exchange::Error::AssetForgotten) => break,
                Err(error) => return Err(exchange_error(error)),
            }
        }
    }
    Ok(serde_json::json!({
        "received": received,
        "rejected": rejected,
    }))
}

/// A chunk file's bytes, or nothing when it has not arrived. A file longer
/// than its asset's chunks is read only to its bound, and refused as corrupt.
fn read_chunk_file(
    path: &std::path::Path,
    chunk_bytes: u32,
) -> Result<Option<Vec<u8>>, crate::CliError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {
            read_bounded_file(path, u64::from(chunk_bytes)).map(Some)
        }
        Ok(_) => Err(crate::CliError::Message(format!(
            "asset chunk {} is not a regular file",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(crate::CliError::Message(format!(
            "cannot inspect asset chunk {}: {error}",
            path.display()
        ))),
    }
}

fn chunk_file_name(index: u32) -> String {
    format!("{index}.chunk")
}

/// The exchange policy of the peers this device trusts.
fn trusted_policy(
    trust: &TrustDocument,
) -> Result<mneme_memory::exchange::Policy, crate::CliError> {
    let peers = trust
        .peers
        .iter()
        .map(|(issuer, peer)| {
            let public_key = decode_public_key(&peer.public_key).ok_or_else(|| {
                crate::CliError::Message(format!("trusted key for {issuer:?} is invalid"))
            })?;
            let scopes = peer
                .scopes
                .iter()
                .map(|text| crate::parse_scope_id(text))
                .collect::<Result<_, _>>()?;
            Ok(mneme_memory::exchange::Peer {
                issuer: issuer.clone(),
                public_key,
                scopes,
            })
        })
        .collect::<Result<Vec<_>, crate::CliError>>()?;
    mneme_memory::exchange::Policy::new(peers).map_err(exchange_error)
}

fn trust(
    issuer: &str,
    public_key: &str,
    scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<std::process::ExitCode, crate::CliError> {
    validate_device(issuer)?;
    let key = decode_public_key(public_key).ok_or_else(|| {
        crate::CliError::Message("public key must be 32-byte hexadecimal text".to_owned())
    })?;
    let accepted: std::collections::BTreeSet<String> =
        scopes.iter().map(ToString::to_string).collect();
    let _policy = mneme_memory::exchange::Policy::new([mneme_memory::exchange::Peer {
        issuer: issuer.to_owned(),
        public_key: key,
        scopes,
    }])
    .map_err(exchange_error)?;
    let path = exchange_config_directory()?.join("trust.json");
    create_private_directory(path.parent().ok_or_else(|| {
        crate::CliError::Message("exchange trust file has no parent directory".to_owned())
    })?)?;
    let mut document = read_trust(&path)?;
    document.peers.insert(
        issuer.to_owned(),
        TrustedPeer {
            public_key: hex_bytes(&key),
            scopes: accepted.clone(),
        },
    );
    write_trust(&path, &document)?;
    crate::print_json(&serde_json::json!({
        "trustedIssuer": issuer,
        "publicKey": hex_bytes(&key),
        "scopes": accepted,
        "trustFile": path,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn authenticate_files(
    files: Vec<(std::path::PathBuf, String, Vec<u8>)>,
    policy: &mneme_memory::exchange::Policy,
) -> Result<Vec<BundleFile>, crate::CliError> {
    files
        .into_iter()
        .map(|(path, directory_issuer, bytes)| {
            let bundle = mneme_memory::exchange::authenticate_json(&bytes, policy)
                .map_err(exchange_error)?;
            if bundle.issuer() != directory_issuer {
                return Err(crate::CliError::Message(format!(
                    "exchange bundle issuer does not match directory {}",
                    path.display()
                )));
            }
            Ok(BundleFile {
                path,
                issuer: directory_issuer,
                bundle,
            })
        })
        .collect()
}

fn collect_bundle_files(
    folder: &std::path::Path,
    own_device: &str,
) -> Result<Vec<(std::path::PathBuf, String, Vec<u8>)>, crate::CliError> {
    let entries = std::fs::read_dir(folder).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot read exchange folder {}: {error}",
            folder.display()
        ))
    })?;
    let mut directories = entries
        .map(|entry| {
            entry.map_err(|error| {
                crate::CliError::Message(format!("cannot read exchange directory entry: {error}"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    directories.sort_by_key(std::fs::DirEntry::path);
    let mut files = Vec::new();
    let mut total_bytes = 0_usize;
    for entry in directories {
        let file_type = entry.file_type().map_err(|error| {
            crate::CliError::Message(format!(
                "cannot inspect {}: {error}",
                entry.path().display()
            ))
        })?;
        if !file_type.is_dir() {
            continue;
        }
        let issuer = entry.file_name().into_string().map_err(|_| {
            crate::CliError::Message("exchange directory name is not UTF-8".to_owned())
        })?;
        validate_device(&issuer)?;
        if issuer == own_device {
            continue;
        }
        collect_peer_files(&entry.path(), &issuer, &mut files, &mut total_bytes)?;
    }
    Ok(files)
}

fn collect_peer_files(
    directory: &std::path::Path,
    issuer: &str,
    files: &mut Vec<(std::path::PathBuf, String, Vec<u8>)>,
    total_bytes: &mut usize,
) -> Result<(), crate::CliError> {
    let children = std::fs::read_dir(directory).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot read peer exchange directory {}: {error}",
            directory.display()
        ))
    })?;
    let mut children = children
        .map(|child| {
            child.map_err(|error| {
                crate::CliError::Message(format!("cannot read bundle entry: {error}"))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    children.sort_by_key(std::fs::DirEntry::path);
    for child in children {
        if child.path().extension().and_then(std::ffi::OsStr::to_str) != Some("json")
            || !child
                .file_type()
                .map_err(|error| crate::CliError::Message(error.to_string()))?
                .is_file()
        {
            continue;
        }
        if files.len() >= MAX_EXCHANGE_FILES {
            return Err(crate::CliError::Message(
                "exchange folder contains too many bundle files".to_owned(),
            ));
        }
        let bytes = read_bounded_file(
            &child.path(),
            mneme_memory::exchange::MAX_EXCHANGE_BUNDLE_BYTES as u64,
        )?;
        *total_bytes = total_bytes.checked_add(bytes.len()).ok_or_else(|| {
            crate::CliError::Message("exchange folder exceeds its total byte limit".to_owned())
        })?;
        if *total_bytes > MAX_EXCHANGE_TOTAL_BYTES {
            return Err(crate::CliError::Message(
                "exchange folder exceeds its total byte limit".to_owned(),
            ));
        }
        files.push((child.path(), issuer.to_owned(), bytes));
    }
    Ok(())
}

fn read_trust(path: &std::path::Path) -> Result<TrustDocument, crate::CliError> {
    let bytes = match std::fs::symlink_metadata(path) {
        Ok(_) => read_bounded_file(path, MAX_TRUST_BYTES)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(TrustDocument {
                schema: TRUST_SCHEMA.to_owned(),
                peers: std::collections::BTreeMap::new(),
            });
        }
        Err(error) => {
            return Err(crate::CliError::Message(format!(
                "cannot inspect exchange trust file {}: {error}",
                path.display()
            )));
        }
    };
    let generic = serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|error| {
        crate::CliError::Message(format!("invalid exchange trust file: {error}"))
    })?;
    if generic.get("schema").and_then(serde_json::Value::as_str) != Some(TRUST_SCHEMA) {
        return Err(crate::CliError::Message(format!(
            "unsupported exchange trust file schema; this version reads {TRUST_SCHEMA}, which \
             records the scopes accepted from each peer: trust each peer again with --scope"
        )));
    }
    let document = serde_json::from_value::<TrustDocument>(generic).map_err(|error| {
        crate::CliError::Message(format!("invalid exchange trust file: {error}"))
    })?;
    for (issuer, peer) in &document.peers {
        validate_device(issuer)?;
        if decode_public_key(&peer.public_key).is_none() {
            return Err(crate::CliError::Message(format!(
                "trusted public key for {issuer:?} is malformed"
            )));
        }
        if peer.scopes.is_empty() {
            return Err(crate::CliError::Message(format!(
                "no scope is accepted from {issuer:?}"
            )));
        }
        for scope in &peer.scopes {
            crate::parse_scope_id(scope)?;
        }
    }
    Ok(document)
}

fn write_trust(path: &std::path::Path, document: &TrustDocument) -> Result<(), crate::CliError> {
    let bytes = serde_json::to_vec_pretty(document)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    write_atomic(path, &bytes)
}

fn read_or_create_secret(path: &std::path::Path) -> Result<[u8; 32], crate::CliError> {
    if let Some(secret) = read_secret(path)? {
        return Ok(secret);
    }
    let parent = path.parent().ok_or_else(|| {
        crate::CliError::Message("device secret has no configuration directory".to_owned())
    })?;
    create_private_directory(parent)?;
    let first = mneme_store::payload::random_bytes().map_err(|error| {
        crate::CliError::Message(format!("cannot generate exchange device key: {error}"))
    })?;
    let second = mneme_store::payload::random_bytes().map_err(|error| {
        crate::CliError::Message(format!("cannot generate exchange device key: {error}"))
    })?;
    let mut secret = [0_u8; 32];
    secret[..16].copy_from_slice(&first);
    secret[16..].copy_from_slice(&second);
    match create_private_file(path, &secret) {
        Ok(()) => Ok(secret),
        Err(error) => read_secret(path)?.ok_or(error),
    }
}

fn read_secret(path: &std::path::Path) -> Result<Option<[u8; 32]>, crate::CliError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if !metadata.file_type().is_file() {
                return Err(crate::CliError::Message(
                    "device secret must be a regular file".to_owned(),
                ));
            }
            verify_private_file(&metadata)?;
            let bytes = read_bounded_file(path, 32)?;
            let secret = bytes.try_into().map_err(|_| {
                crate::CliError::Message("device secret must contain exactly 32 bytes".to_owned())
            })?;
            Ok(Some(secret))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(crate::CliError::Message(format!(
            "cannot inspect device secret {}: {error}",
            path.display()
        ))),
    }
}

fn create_private_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot create protected file {}: {error}",
            path.display()
        ))
    })?;
    file.write_all(bytes).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot write protected file {}: {error}",
            path.display()
        ))
    })?;
    file.sync_all().map_err(|error| {
        crate::CliError::Message(format!(
            "cannot sync protected file {}: {error}",
            path.display()
        ))
    })
}

fn create_private_directory(path: &std::path::Path) -> Result<(), crate::CliError> {
    std::fs::create_dir_all(path).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot create configuration directory {}: {error}",
            path.display()
        ))
    })?;
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        crate::CliError::Message(format!(
            "cannot inspect configuration directory {}: {error}",
            path.display()
        ))
    })?;
    if !metadata.file_type().is_dir() {
        return Err(crate::CliError::Message(
            "exchange configuration path must be a directory, not a symlink".to_owned(),
        ));
    }
    #[cfg(unix)]
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(
        |error| {
            crate::CliError::Message(format!("cannot protect configuration directory: {error}"))
        },
    )?;
    Ok(())
}

fn verify_private_file(metadata: &std::fs::Metadata) -> Result<(), crate::CliError> {
    #[cfg(unix)]
    if std::os::unix::fs::MetadataExt::mode(metadata) & 0o077 != 0 {
        return Err(crate::CliError::Message(
            "device secret permissions must be 0600 or stricter".to_owned(),
        ));
    }
    Ok(())
}

fn write_immutable(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(bytes)
                .map_err(|error| crate::CliError::Message(error.to_string()))?;
            file.sync_all()
                .map_err(|error| crate::CliError::Message(error.to_string()))?;
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            let existing = read_bounded_file(path, bytes.len() as u64)?;
            if existing == bytes {
                Ok(())
            } else {
                Err(crate::CliError::Message(
                    "exchange bundle filename already contains different bytes".to_owned(),
                ))
            }
        }
        Err(error) => Err(crate::CliError::Message(format!(
            "cannot write exchange bundle {}: {error}",
            path.display()
        ))),
    }
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    let parent = path.parent().ok_or_else(|| {
        crate::CliError::Message("configuration file has no parent directory".to_owned())
    })?;
    let random = mneme_store::payload::random_bytes().map_err(|error| {
        crate::CliError::Message(format!("cannot create a temporary trust file: {error}"))
    })?;
    let temp = parent.join(format!(".trust-{}.tmp", hex_bytes(&random)));
    create_private_file(&temp, bytes)?;
    if let Err(error) = std::fs::rename(&temp, path) {
        let cleanup = std::fs::remove_file(&temp);
        let cleanup_error = match cleanup {
            Ok(()) => String::new(),
            Err(cleanup) => format!("; temporary file cleanup failed: {cleanup}"),
        };
        return Err(crate::CliError::Message(format!(
            "cannot replace exchange trust file {}: {error}{cleanup_error}",
            path.display(),
        )));
    }
    std::fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|error| {
            crate::CliError::Message(format!("cannot sync exchange configuration: {error}"))
        })
}

fn read_bounded_file(path: &std::path::Path, limit: u64) -> Result<Vec<u8>, crate::CliError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| {
        crate::CliError::Message(format!("cannot inspect {}: {error}", path.display()))
    })?;
    if !metadata.file_type().is_file() || metadata.len() > limit {
        return Err(crate::CliError::Message(format!(
            "{} is not a regular file within its byte limit",
            path.display()
        )));
    }
    let file = std::fs::File::open(path).map_err(|error| {
        crate::CliError::Message(format!("cannot open {}: {error}", path.display()))
    })?;
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| {
            crate::CliError::Message(format!("cannot read {}: {error}", path.display()))
        })?;
    if u64::try_from(bytes.len()).map_or(true, |length| length > limit) {
        return Err(crate::CliError::Message(format!(
            "{} exceeds the {}-byte limit",
            path.display(),
            limit
        )));
    }
    Ok(bytes)
}

#[allow(unknown_lints, ambient_env)] // device configuration uses the standard user config root
fn exchange_config_directory() -> Result<std::path::PathBuf, crate::CliError> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| std::path::PathBuf::from(home).join(".config"))
        })
        .ok_or_else(|| {
            crate::CliError::Message("neither XDG_CONFIG_HOME nor HOME is set".to_owned())
        })?;
    Ok(root.join("mneme").join("exchange"))
}

fn validate_device(device: &str) -> Result<(), crate::CliError> {
    if device.is_empty()
        || matches!(device, "." | "..")
        || device.len() > 64
        || !device
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(crate::CliError::Message(
            "device identity must be 1–64 ASCII letters, digits, dots, dashes, or underscores"
                .to_owned(),
        ));
    }
    Ok(())
}

fn decode_public_key(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let mut bytes = [0_u8; 32];
    for (index, pair) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        bytes[index] = (hex_nibble(pair[0])? << 4) | hex_nibble(pair[1])?;
    }
    Some(bytes)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn hex_bytes(bytes: &[u8]) -> String {
    let mut result = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        result.push_str(&format!("{byte:02x}"));
    }
    result
}

fn exchange_error(error: impl std::fmt::Display) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}
