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
    let removed = remove_forgotten_assets(&device_directory, &export.forgotten)?;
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
        "removedAssets": removed,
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
    let Authenticated {
        mut bundles,
        unsupported,
        skipped_devices,
    } = authenticate_files(files, &policy)?;
    bundles.sort_by(|left, right| {
        (&left.issuer, left.bundle.digest()).cmp(&(&right.issuer, right.bundle.digest()))
    });
    let mut workspace = crate::open_workspace(root)?;
    apply_barriers(&mut workspace, &bundles)?;
    // Chunks from a device no longer trusted, or that none of a device's
    // bundles names any more, can never be published.
    let named = bundles.iter().map(|file| &file.bundle).collect::<Vec<_>>();
    let released = mneme_memory::exchange::release_untrusted(&workspace, &policy)
        .map_err(exchange_error)?
        .saturating_add(
            mneme_memory::exchange::release_unnamed(&workspace, &named).map_err(exchange_error)?,
        );
    let mut is_bound_reached = false;
    let mut outcomes = Vec::with_capacity(bundles.len());
    for file in bundles {
        let received = receive_assets(&workspace, folder, &file)?;
        is_bound_reached |= received.is_bound_reached;
        let outcome = mneme_memory::exchange::import_records(&mut workspace, file.bundle, actor)
            .map_err(exchange_error)?;
        outcomes.push(bundle_report(&file.issuer, &file.path, &outcome, &received));
    }
    let pending = mneme_memory::exchange::pending_assets(&workspace).map_err(exchange_error)?;
    crate::print_json(&serde_json::json!({
        "barriersAppliedBeforeRecords": true,
        "bundles": outcomes,
        "unsupportedBundles": unsupported,
        "skippedDevices": skipped_devices,
        "releasedTransfers": released,
        "transferBoundReached": is_bound_reached,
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

/// Apply every bundle's deletion barriers before any record is imported.
fn apply_barriers(
    workspace: &mut mneme_store::Workspace,
    bundles: &[BundleFile],
) -> Result<(), crate::CliError> {
    for file in bundles {
        for barrier in file.bundle.barriers() {
            mneme_retention::Engine::new(workspace)
                .apply_exchange_barrier(&file.issuer, barrier)
                .map_err(|error| {
                    crate::CliError::Message(format!(
                        "cannot apply exchange deletion barrier from {}: {error}",
                        file.issuer
                    ))
                })?;
        }
    }
    Ok(())
}

/// One bundle's entry in the import report.
fn bundle_report(
    issuer: &str,
    path: &std::path::Path,
    outcome: &mneme_memory::exchange::ImportOutcome,
    received: &Received,
) -> serde_json::Value {
    serde_json::json!({
        "issuer": issuer,
        "bundle": path,
        "imported": outcome.imported.len(),
        "alreadyPresent": outcome.already_present.len(),
        "decisionsRetained": outcome.decisions.len(),
        "waitingForAssets": outcome.deferred.len(),
        "refusedAssets": outcome.refused.iter().map(|digest| digest.to_hex()).collect::<Vec<_>>(),
        "chunks": {
            "received": received.count,
            "rejected": received.rejected,
        },
    })
}

/// Write each asset's chunks into the device directory. A chunk already
/// there with the same bytes is kept; anything else there is replaced, since
/// the workspace's bytes are the asset's.
fn write_assets(
    workspace: &mneme_store::Workspace,
    device_directory: &std::path::Path,
    assets: &[mneme_memory::exchange::Asset],
) -> Result<Vec<serde_json::Value>, crate::CliError> {
    let mut written = Vec::with_capacity(assets.len());
    if assets.is_empty() {
        return Ok(written);
    }
    let asset_directory = device_directory.join(ASSET_DIRECTORY);
    create_real_directory(&asset_directory)?;
    for asset in assets {
        let directory = asset_directory.join(asset.digest().to_hex());
        create_real_directory(&directory)?;
        let mut fresh = 0_u32;
        for index in 0..asset.chunk_count() {
            let path = directory.join(chunk_file_name(index));
            let chunk = mneme_memory::exchange::asset_chunk(workspace, asset, index)
                .map_err(exchange_error)?;
            if !is_current_chunk(&path, &chunk) {
                write_chunk_file(&path, &chunk)?;
                fresh = fresh.saturating_add(1);
            }
        }
        written.push(serde_json::json!({
            "source": asset.source().to_hex(),
            "digest": asset.digest().to_hex(),
            "bytes": asset.byte_length(),
            "chunks": asset.chunk_count(),
            "writtenChunks": fresh,
        }));
    }
    Ok(written)
}

/// Whether a chunk file already holds exactly these bytes.
fn is_current_chunk(path: &std::path::Path, chunk: &[u8]) -> bool {
    let Ok(limit) = u64::try_from(chunk.len()) else {
        return false;
    };
    read_bounded_file(path, limit).is_ok_and(|existing| existing == chunk)
}

/// Replace one chunk file through a temporary file of its own. The file keeps
/// the default permissions, so the peers that synchronize the folder can read
/// it.
fn write_chunk_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    let parent = path
        .parent()
        .ok_or_else(|| crate::CliError::Message("asset chunk has no directory".to_owned()))?;
    let random = mneme_store::payload::random_bytes().map_err(|error| {
        crate::CliError::Message(format!("cannot name a temporary chunk file: {error}"))
    })?;
    let temp = parent.join(format!(".chunk-{}.tmp", hex_bytes(&random)));
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temp, path));
    let Err(error) = written else {
        return Ok(());
    };
    let cleanup = match std::fs::remove_file(&temp) {
        Ok(()) => String::new(),
        Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(cleanup) => format!("; temporary file cleanup failed: {cleanup}"),
    };
    Err(crate::CliError::Message(format!(
        "cannot write asset chunk {}: {error}{cleanup}",
        path.display()
    )))
}

/// Create one directory of this device's exchange tree, refusing a link or
/// anything else in its place: chunks are only written inside the tree.
fn create_real_directory(path: &std::path::Path) -> Result<(), crate::CliError> {
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => {
            return Err(crate::CliError::Message(format!(
                "cannot create asset directory {}: {error}",
                path.display()
            )));
        }
    }
    if is_real_directory(path)? {
        Ok(())
    } else {
        Err(crate::CliError::Message(format!(
            "{} must be a real directory",
            path.display()
        )))
    }
}

/// Whether a path is a directory itself, not a link to one.
fn is_real_directory(path: &std::path::Path) -> Result<bool, crate::CliError> {
    std::fs::symlink_metadata(path)
        .map(|metadata| metadata.file_type().is_dir())
        .map_err(|error| {
            crate::CliError::Message(format!("cannot inspect {}: {error}", path.display()))
        })
}

/// Remove the chunks this device still offers of bytes its barriers forget,
/// and name them.
fn remove_forgotten_assets(
    device_directory: &std::path::Path,
    forgotten: &[mneme_core::ContentDigest],
) -> Result<Vec<String>, crate::CliError> {
    let asset_directory = device_directory.join(ASSET_DIRECTORY);
    let mut removed = Vec::with_capacity(forgotten.len());
    let is_present = match std::fs::symlink_metadata(&asset_directory) {
        Ok(_) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => {
            return Err(crate::CliError::Message(format!(
                "cannot inspect {}: {error}",
                asset_directory.display()
            )));
        }
    };
    if !is_present {
        return Ok(removed);
    }
    if !is_real_directory(&asset_directory)? {
        return Err(crate::CliError::Message(format!(
            "{} must be a real directory",
            asset_directory.display()
        )));
    }
    for digest in forgotten {
        let path = asset_directory.join(digest.to_hex());
        // A link or file in a digest's place goes too; a directory goes with
        // its chunks, never following a link inside it.
        let outcome = match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(error) => Err(error),
        };
        match outcome {
            Ok(()) => removed.push(digest.to_hex()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(crate::CliError::Message(format!(
                    "cannot remove forgotten chunks {}: {error}",
                    path.display()
                )));
            }
        }
    }
    Ok(removed)
}

/// What one import took from a peer's chunk files.
#[derive(Default)]
struct Received {
    count: u32,
    rejected: Vec<serde_json::Value>,
    is_bound_reached: bool,
}

impl Received {
    /// Report one chunk file that could not be offered, up to the report's
    /// bound.
    fn reject(&mut self, digest: mneme_core::ContentDigest, index: u32, reason: String) {
        if self.rejected.len() < MAX_REPORTED_REJECTIONS {
            self.rejected.push(serde_json::json!({
                "asset": digest.to_hex(),
                "chunk": index,
                "reason": reason,
            }));
        }
    }
}

/// Offer the chunks the workspace still wants of the bundle's assets from the
/// peer's directory; it keeps those that match the signed manifest. A chunk
/// file that does not is reported and left for the peer to replace, one not
/// there yet is waited for, and an asset whose transfer cannot start within
/// the pending bound, or before an asset it needs is here whole, waits while
/// every started transfer goes on.
fn receive_assets(
    workspace: &mneme_store::Workspace,
    folder: &std::path::Path,
    file: &BundleFile,
) -> Result<Received, crate::CliError> {
    let wanted =
        mneme_memory::exchange::wanted_chunks(workspace, &file.bundle).map_err(exchange_error)?;
    let mut received = Received::default();
    for (digest, indices) in wanted {
        let Some(asset) = file
            .bundle
            .assets()
            .iter()
            .find(|asset| asset.digest() == digest)
        else {
            continue;
        };
        let directory = folder
            .join(&file.issuer)
            .join(ASSET_DIRECTORY)
            .join(digest.to_hex());
        for index in indices {
            let path = directory.join(chunk_file_name(index));
            let bytes = match read_chunk_file(&path, asset.chunk_bytes()) {
                ChunkFile::Absent => continue,
                ChunkFile::Unusable(reason) => {
                    received.reject(digest, index, reason);
                    continue;
                }
                ChunkFile::Bytes(bytes) => bytes,
            };
            match mneme_memory::exchange::receive_chunk(
                workspace,
                &file.bundle,
                digest,
                index,
                &bytes,
            ) {
                Ok(receipt) => {
                    if receipt.is_new {
                        received.count = received.count.saturating_add(1);
                    }
                }
                Err(mneme_memory::exchange::Error::CorruptChunk) => {
                    received.reject(
                        digest,
                        index,
                        "does not match its signed manifest".to_owned(),
                    );
                }
                // The import that follows reports the asset refused.
                Err(mneme_memory::exchange::Error::AssetForgotten) => break,
                Err(mneme_memory::exchange::Error::TransferQuotaExceeded) => {
                    received.is_bound_reached = true;
                    break;
                }
                // It waits for an asset it needs; a later import takes it.
                Err(mneme_memory::exchange::Error::AssetWaiting) => break,
                Err(error) => return Err(exchange_error(error)),
            }
        }
    }
    Ok(received)
}

/// A peer's chunk file as an import finds it.
enum ChunkFile {
    /// Not there yet.
    Absent,
    /// There, but nothing an import can offer, and why.
    Unusable(String),
    /// Its bytes, at most one chunk long.
    Bytes(Vec<u8>),
}

/// Read a peer's chunk file without following a link or reading past one
/// chunk. Whatever stops it is reported, never fatal to the import.
fn read_chunk_file(path: &std::path::Path, chunk_bytes: u32) -> ChunkFile {
    let limit = u64::from(chunk_bytes);
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.file_type().is_file() => {
            return ChunkFile::Unusable("is not a regular file".to_owned());
        }
        Ok(metadata) if metadata.len() > limit => {
            return ChunkFile::Unusable("is longer than its chunk".to_owned());
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return ChunkFile::Absent,
        Err(error) => return ChunkFile::Unusable(format!("cannot be inspected: {error}")),
    }
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(limit.saturating_add(1)).read_to_end(&mut bytes));
    match read {
        Err(error) => ChunkFile::Unusable(format!("cannot be read: {error}")),
        Ok(_) if u64::try_from(bytes.len()).map_or(true, |length| length > limit) => {
            ChunkFile::Unusable("is longer than its chunk".to_owned())
        }
        Ok(_) => ChunkFile::Bytes(bytes),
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

/// The bundles of the peers' directories this device reads, the files of a
/// later exchange version it cannot read, and the devices it skipped for them.
struct Authenticated {
    bundles: Vec<BundleFile>,
    unsupported: Vec<std::path::PathBuf>,
    skipped_devices: Vec<String>,
}

fn authenticate_files(
    files: Vec<(std::path::PathBuf, String, Vec<u8>)>,
    policy: &mneme_memory::exchange::Policy,
) -> Result<Authenticated, crate::CliError> {
    let mut authenticated = Authenticated {
        bundles: Vec::with_capacity(files.len()),
        unsupported: Vec::new(),
        skipped_devices: Vec::new(),
    };
    for (path, directory_issuer, bytes) in files {
        let bundle = match mneme_memory::exchange::authenticate_json(&bytes, policy) {
            Ok(bundle) => bundle,
            Err(mneme_memory::exchange::Error::UnsupportedProfile) => {
                authenticated.unsupported.push(path);
                if !authenticated.skipped_devices.contains(&directory_issuer) {
                    authenticated.skipped_devices.push(directory_issuer);
                }
                continue;
            }
            Err(error) => return Err(exchange_error(error)),
        };
        if bundle.issuer() != directory_issuer {
            return Err(crate::CliError::Message(format!(
                "exchange bundle issuer does not match directory {}",
                path.display()
            )));
        }
        authenticated.bundles.push(BundleFile {
            path,
            issuer: directory_issuer,
            bundle,
        });
    }
    // A bundle this device cannot read may forget what the same device's
    // older bundles carry, so none of that device's bundles is imported
    // until this one is upgraded.
    let skipped = &authenticated.skipped_devices;
    authenticated
        .bundles
        .retain(|file| !skipped.contains(&file.issuer));
    Ok(authenticated)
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
