//! Pluggable content-addressed remote sync & archival commands (`mneme sync remote`).
//!
//! Wires `mneme_sync::remote` (`CaRemote`, `S3CaRemote`, `IrohBlobsRemote`,
//! client-side `XChaCha20Poly1305` AEAD + bounded Zstd text transforms,
//! archival push, erasure-barrier-safe restore/pull, and thin-client lazy
//! hydration) into `mneme sync remote`.
//!
//! Remotes store ONLY immutable content-addressed blobs (`blobs/<alg>/<ab>/<hex>`)
//! and Ed25519-signed manifests (`manifests/<vault_id>/<seq>-<rev>.json`). Raw
//! SQLite ledgers (`ledger.sqlite3`, `-wal`, `-shm`) are never synced.

use std::io::Read as _;
use std::io::Write as _;

const KEYGEN_SCHEMA: &str = "mneme.sync.remote.keygen.v1";
const PUSH_SCHEMA: &str = "mneme.sync.remote.push.v1";
const LIST_SCHEMA: &str = "mneme.sync.remote.list.v1";
const VERIFY_SCHEMA: &str = "mneme.sync.remote.verify.v1";
const RESTORE_SCHEMA: &str = "mneme.sync.remote.restore.v1";
const PULL_SCHEMA: &str = "mneme.sync.remote.pull.v1";
const HYDRATE_SCHEMA: &str = "mneme.sync.remote.hydrate.v1";

const DEFAULT_S3_REGION: &str = "us-east-1";
const ENCRYPTION_KEY_BYTES: usize = 32;
const ENCRYPTION_KEY_HEX_LEN: usize = 64;
const MAX_ENCRYPTION_KEY_FILE_BYTES: u64 = 256;
const MAX_CREDENTIALS_FILE_BYTES: u64 = 16 * 1024;
const TEMP_NONCE_BYTES: usize = 16;
const SHARD_PREFIX_LEN: usize = 2;

const ENV_S3_ENDPOINT: &str = "MNEME_S3_ENDPOINT";
const ENV_S3_BUCKET: &str = "MNEME_S3_BUCKET";
const ENV_S3_REGION: &str = "MNEME_S3_REGION";
const ENV_S3_PREFIX: &str = "MNEME_S3_PREFIX";
const ENV_S3_PATH_STYLE: &str = "MNEME_S3_PATH_STYLE";
const ENV_S3_ACCESS_KEY_ID: &str = "MNEME_S3_ACCESS_KEY_ID";
const ENV_S3_SECRET_ACCESS_KEY: &str = "MNEME_S3_SECRET_ACCESS_KEY";
const ENV_S3_SESSION_TOKEN: &str = "MNEME_S3_SESSION_TOKEN";
const ENV_AWS_ACCESS_KEY_ID: &str = "AWS_ACCESS_KEY_ID";
const ENV_AWS_SECRET_ACCESS_KEY: &str = "AWS_SECRET_ACCESS_KEY";
const ENV_AWS_SESSION_TOKEN: &str = "AWS_SESSION_TOKEN";
const ENV_ENCRYPTION_KEY_FILE: &str = "MNEME_REMOTE_ENCRYPTION_KEY_FILE";

/// Pluggable content-addressed remote backend kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
// Every remote backend kind selects a concrete CaRemote adapter.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum BackendArg {
    /// S3 / S3-compatible object store with pure-Rust SigV4 and write-once blobs.
    S3,
    /// Content-addressed `iroh-blobs` store with optional allowlisted QUIC peer fetch.
    IrohBlobs,
}

impl BackendArg {
    const fn symbol(self) -> &'static str {
        match self {
            BackendArg::S3 => "s3",
            BackendArg::IrohBlobs => "iroh-blobs",
        }
    }
}

#[derive(clap::Subcommand)]
// Every parsed `mneme sync remote` subcommand requires its own handler.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
pub(crate) enum Command {
    /// Generate a fresh 32-byte XChaCha20Poly1305 client-side remote encryption key file (`0600`).
    Keygen(KeygenArgs),
    /// Export a scope, upload content-addressed blobs write-once, and publish a signed manifest.
    Push(Box<PushArgs>),
    /// List versioned signed manifests stored for a vault on a CA remote.
    List(Box<ListArgs>),
    /// Fail-closed verify a remote manifest, its suppression ledgers, exchange archive, and all blobs.
    Verify(Box<VerifyArgs>),
    /// Restore a verified workspace into a fresh directory while enforcing all erasure barriers.
    Restore(Box<RestoreArgs>),
    /// Pull from a CA remote: restore into a fresh directory or barrier-first ingest into an existing workspace.
    Pull(Box<PullArgs>),
    /// Lazily hydrate one verified plaintext blob from a primary CA remote with optional encrypted S3 fallback.
    Hydrate(Box<HydrateArgs>),
}

#[derive(clap::Args)]
pub(crate) struct KeygenArgs {
    /// Destination path for the new 64-hex key file (must not already exist; written mode `0600`).
    #[arg(long)]
    out: std::path::PathBuf,
}

#[derive(clap::Args)]
pub(crate) struct RemoteTargetArgs {
    /// Content-addressed remote backend (`s3` or `iroh-blobs`).
    #[arg(long, value_enum)]
    backend: BackendArg,
    /// S3 endpoint URL (`https://...`, or `http://127.0.0.1:...` for loopback; falls back to `MNEME_S3_ENDPOINT`).
    #[arg(long)]
    s3_endpoint: Option<String>,
    /// S3 bucket name (falls back to `MNEME_S3_BUCKET`).
    #[arg(long)]
    s3_bucket: Option<String>,
    /// S3 signing region (falls back to `MNEME_S3_REGION`, default `us-east-1`).
    #[arg(long)]
    s3_region: Option<String>,
    /// Optional key prefix inside the S3 bucket (falls back to `MNEME_S3_PREFIX`).
    #[arg(long)]
    s3_prefix: Option<String>,
    /// Use path-style S3 URLs (`<endpoint>/<bucket>/<key>`) instead of virtual-hosted style.
    #[arg(long)]
    s3_path_style: bool,
    /// HTTP timeout in seconds for S3 requests.
    #[arg(long, default_value_t = mneme_sync::DEFAULT_S3_TIMEOUT_SECS)]
    s3_timeout_secs: u64,
    /// Path to a restricted (`0600`) JSON file containing S3 credentials (`accessKeyId`, `secretAccessKey`, optional `sessionToken`).
    #[arg(long)]
    s3_credentials_file: Option<std::path::PathBuf>,
    /// Local directory backing an `iroh-blobs` remote's persisted manifests and content-addressed blobs.
    #[arg(long)]
    iroh_dir: Option<std::path::PathBuf>,
    /// Optional allowlisted peer Ed25519 NodeId for live `iroh-blobs` QUIC fetches.
    #[arg(long)]
    peer: Option<String>,
    /// Explicit direct `<IP:PORT>` route(s) for `--peer` (repeatable).
    #[arg(long = "peer-addr", value_name = "IP:PORT")]
    peer_addrs: Vec<std::net::SocketAddr>,
    /// Sync state directory holding local `identity.key`, `peers.json`, and `revocations.json` for `--peer`.
    #[arg(long)]
    peer_state_dir: Option<std::path::PathBuf>,
    /// Optional 64-hex Ed25519 secret key file overriding `<peer-state-dir>/identity.key`.
    #[arg(long)]
    peer_identity: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct TransformArgs {
    /// Path to a restricted (`0600`) 64-hex XChaCha20Poly1305 encryption key file (falls back to `MNEME_REMOTE_ENCRYPTION_KEY_FILE`).
    #[arg(long)]
    encryption_key_file: Option<std::path::PathBuf>,
    /// Disable Zstd compression of `text/*` blobs before upload.
    #[arg(long)]
    no_zstd: bool,
    /// Maximum decoded/decompressed blob byte budget enforced fail-closed.
    #[arg(long, default_value_t = mneme_sync::DEFAULT_MAX_DECOMPRESSED_BYTES)]
    max_blob_bytes: u64,
}

#[derive(clap::Args)]
pub(crate) struct FallbackS3Args {
    /// Fallback S3 endpoint URL when primary remote misses or fails verification.
    #[arg(long)]
    fallback_s3_endpoint: Option<String>,
    /// Fallback S3 bucket name.
    #[arg(long)]
    fallback_s3_bucket: Option<String>,
    /// Fallback S3 signing region (default `us-east-1`).
    #[arg(long)]
    fallback_s3_region: Option<String>,
    /// Optional key prefix inside the fallback S3 bucket.
    #[arg(long)]
    fallback_s3_prefix: Option<String>,
    /// Use path-style URLs for the fallback S3 remote.
    #[arg(long)]
    fallback_s3_path_style: bool,
    /// HTTP timeout in seconds for fallback S3 requests.
    #[arg(long, default_value_t = mneme_sync::DEFAULT_S3_TIMEOUT_SECS)]
    fallback_s3_timeout_secs: u64,
    /// Optional restricted JSON credentials file for the fallback S3 remote.
    #[arg(long)]
    fallback_s3_credentials_file: Option<std::path::PathBuf>,
}

#[derive(clap::Args)]
pub(crate) struct PushArgs {
    /// Workspace root directory (exports portable exchange archive; never syncs `ledger.sqlite3`).
    root: std::path::PathBuf,
    /// Scope to archive (`class:local`).
    #[arg(long)]
    scope: String,
    /// Optional explicit `vault_id` (defaults to the workspace's canonical vault ID).
    #[arg(long)]
    vault_id: Option<String>,
    /// Optional override for the sync state directory (`<root>/sync` by default).
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Optional 64-hex Ed25519 secret key file overriding `<state-dir>/identity.key`.
    #[arg(long)]
    identity: Option<std::path::PathBuf>,
    #[command(flatten)]
    target: RemoteTargetArgs,
    #[command(flatten)]
    transform: TransformArgs,
}

#[derive(clap::Args)]
pub(crate) struct ListArgs {
    /// Vault ID whose remote manifests should be listed.
    #[arg(long)]
    vault_id: Option<String>,
    /// Optional workspace root to infer `--vault-id` read-only.
    #[arg(long)]
    root: Option<std::path::PathBuf>,
    /// Optional sync state directory when inferring `--vault-id` from `--root`.
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Trusted Ed25519 signer NodeId(s); when given, fetches and verifies each matching manifest.
    #[arg(long = "trusted-signer")]
    trusted_signers: Vec<String>,
    /// Optional sync state directory from which to load trusted signers (local identity + allowlisted peers).
    #[arg(long)]
    trust_state_dir: Option<std::path::PathBuf>,
    #[command(flatten)]
    target: RemoteTargetArgs,
}

#[derive(clap::Args)]
pub(crate) struct VerifyArgs {
    /// Vault ID to verify.
    #[arg(long)]
    vault_id: Option<String>,
    /// Optional workspace root to infer `--vault-id` read-only.
    #[arg(long)]
    root: Option<std::path::PathBuf>,
    /// Optional sync state directory when inferring `--vault-id` from `--root`.
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Specific manifest key to verify (`manifests/<vault_id>/<seq>-<rev>.json`); defaults to latest trusted manifest.
    #[arg(long)]
    manifest_key: Option<String>,
    /// Trusted Ed25519 signer NodeId(s) (repeatable).
    #[arg(long = "trusted-signer")]
    trusted_signers: Vec<String>,
    /// Optional sync state directory from which to load trusted signers (local identity + allowlisted peers).
    #[arg(long)]
    trust_state_dir: Option<std::path::PathBuf>,
    #[command(flatten)]
    target: RemoteTargetArgs,
    #[command(flatten)]
    transform: TransformArgs,
}

#[derive(clap::Args)]
pub(crate) struct RestoreArgs {
    /// Fresh destination directory where the restored workspace will be published atomically.
    destination: std::path::PathBuf,
    /// Vault ID to restore.
    #[arg(long)]
    vault_id: String,
    /// Optional historical manifest key (`manifests/<vault_id>/<seq>-<rev>.json`); newer erasure barriers still apply.
    #[arg(long)]
    manifest_key: Option<String>,
    /// Trusted Ed25519 signer NodeId(s) (repeatable).
    #[arg(long = "trusted-signer")]
    trusted_signers: Vec<String>,
    /// Optional sync state directory from which to load trusted signers (local identity + allowlisted peers).
    #[arg(long)]
    trust_state_dir: Option<std::path::PathBuf>,
    #[command(flatten)]
    target: RemoteTargetArgs,
    #[command(flatten)]
    transform: TransformArgs,
}

#[derive(clap::Args)]
pub(crate) struct PullArgs {
    /// Destination workspace directory (fresh for restore, or existing for barrier-first ingest).
    destination: std::path::PathBuf,
    /// Vault ID to pull (optional when `<destination>` is an existing workspace).
    #[arg(long)]
    vault_id: Option<String>,
    /// Optional sync state directory when inferring `--vault-id` from an existing `<destination>`.
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Optional historical manifest key (`manifests/<vault_id>/<seq>-<rev>.json`); newer erasure barriers still apply.
    #[arg(long)]
    manifest_key: Option<String>,
    /// Trusted Ed25519 signer NodeId(s) (repeatable).
    #[arg(long = "trusted-signer")]
    trusted_signers: Vec<String>,
    /// Optional sync state directory from which to load trusted signers (local identity + allowlisted peers).
    #[arg(long)]
    trust_state_dir: Option<std::path::PathBuf>,
    #[command(flatten)]
    target: RemoteTargetArgs,
    #[command(flatten)]
    transform: TransformArgs,
}

#[derive(clap::Args)]
pub(crate) struct HydrateArgs {
    /// Vault ID owning the blob (used as AEAD AAD).
    #[arg(long)]
    vault_id: Option<String>,
    /// Optional workspace root to infer `--vault-id` read-only.
    #[arg(long)]
    root: Option<std::path::PathBuf>,
    /// Optional sync state directory when inferring `--vault-id` from `--root`.
    #[arg(long)]
    state_dir: Option<std::path::PathBuf>,
    /// Canonical content digest (`blake3:<64-hex>` or `sha256:<64-hex>`).
    #[arg(long)]
    digest: String,
    /// Output path for verified plaintext blob bytes (must not already exist).
    #[arg(long)]
    out: std::path::PathBuf,
    #[command(flatten)]
    target: RemoteTargetArgs,
    #[command(flatten)]
    fallback: FallbackS3Args,
    #[command(flatten)]
    transform: TransformArgs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum IrohDirRequirement {
    Required,
    OptionalWithPeer,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct S3CredentialsFile {
    access_key_id: String,
    secret_access_key: String,
    #[serde(default)]
    session_token: Option<String>,
}

struct OpenedRemote {
    backend: BackendArg,
    remote: Box<dyn mneme_sync::CaRemote>,
    peer_node: Option<mneme_sync::SyncNode>,
}

impl OpenedRemote {
    async fn shutdown(self) -> Result<(), crate::CliError> {
        if let Some(node) = self.peer_node {
            super::report_sync_warning(node.shutdown().await, "iroh-blobs peer node shutdown")?;
        }
        Ok(())
    }
}

/// Local disk-persisted wrapper around [`mneme_sync::IrohBlobsRemote`] so
/// separate CLI invocations share both `manifests/` and write-once `blobs/`.
struct PersistentIrohRemote {
    root: Option<std::path::PathBuf>,
    inner: mneme_sync::IrohBlobsRemote,
}

impl PersistentIrohRemote {
    async fn open(
        root: Option<std::path::PathBuf>,
        peer_source: Option<(mneme_sync::SyncNode, iroh::EndpointId)>,
        max_blob_bytes: u64,
    ) -> Result<Self, crate::CliError> {
        let store = mneme_sync::DiskBlobStore::new().map_err(super::sync_error)?;
        let mut inner = match &root {
            Some(dir) => mneme_sync::IrohBlobsRemote::with_manifest_dir(store, dir.clone())
                .map_err(super::sync_error)?,
            None => mneme_sync::IrohBlobsRemote::new(store).map_err(super::sync_error)?,
        };
        if let Some((node, peer)) = peer_source {
            inner = inner.with_peer(node, peer);
        }
        if let Some(dir) = &root {
            preload_persisted_iroh_blobs(&inner, dir, max_blob_bytes).await?;
            register_manifest_sha256_mappings(&inner, dir)?;
        }
        Ok(Self { root, inner })
    }
}

impl mneme_sync::CaRemote for PersistentIrohRemote {
    fn has_blob<'a>(
        &'a self,
        digest: &'a mneme_core::ContentDigest,
    ) -> mneme_sync::BoxRemoteFuture<'a, bool> {
        self.inner.has_blob(digest)
    }

    fn put_blob<'a>(
        &'a self,
        digest: &'a mneme_core::ContentDigest,
        bytes: &'a [u8],
    ) -> mneme_sync::BoxRemoteFuture<'a, mneme_sync::PutBlobDisposition> {
        Box::pin(async move {
            let disposition = self.inner.put_blob(digest, bytes).await?;
            if let Some(root) = &self.root {
                persist_iroh_blob_write_once(root, digest, bytes)?;
            }
            Ok(disposition)
        })
    }

    fn get_blob<'a>(
        &'a self,
        digest: &'a mneme_core::ContentDigest,
        max_bytes: u64,
    ) -> mneme_sync::BoxRemoteFuture<'a, Vec<u8>> {
        self.inner.get_blob(digest, max_bytes)
    }

    fn list_manifests<'a>(
        &'a self,
        vault_id: &'a str,
    ) -> mneme_sync::BoxRemoteFuture<'a, Vec<mneme_sync::RemoteManifestSummary>> {
        self.inner.list_manifests(vault_id)
    }

    fn put_manifest<'a>(
        &'a self,
        manifest: &'a mneme_sync::SignedRemoteManifest,
    ) -> mneme_sync::BoxRemoteFuture<'a, ()> {
        self.inner.put_manifest(manifest)
    }

    fn get_manifest<'a>(
        &'a self,
        vault_id: &'a str,
        key: &'a str,
    ) -> mneme_sync::BoxRemoteFuture<'a, mneme_sync::SignedRemoteManifest> {
        self.inner.get_manifest(vault_id, key)
    }
}

pub(crate) fn run(command: Command) -> Result<std::process::ExitCode, crate::CliError> {
    match command {
        Command::Keygen(args) => run_keygen(args),
        Command::Push(args) => run_push(*args),
        Command::List(args) => run_list(*args),
        Command::Verify(args) => run_verify(*args),
        Command::Restore(args) => run_restore(*args),
        Command::Pull(args) => run_pull(*args),
        Command::Hydrate(args) => run_hydrate(*args),
    }
}

fn run_keygen(args: KeygenArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let mut raw = [0_u8; ENCRYPTION_KEY_BYTES];
    getrandom::fill(&mut raw)
        .map_err(|error| crate::CliError::Message(format!("generate encryption key: {error}")))?;
    let validated = mneme_sync::RemoteEncryptionKey::from_bytes(raw).map_err(super::sync_error);
    if let Err(error) = validated {
        super::discovery::wipe_key(&mut raw);
        return Err(error);
    }
    let mut hex = mneme_core::encode_hex_bytes(&raw);
    super::discovery::wipe_key(&mut raw);
    hex.push('\n');
    let write_result = write_secret_file_exclusive(&args.out, hex.as_bytes());
    super::discovery::wipe_string(&mut hex);
    write_result?;
    crate::print_json(&serde_json::json!({
        "schema": KEYGEN_SCHEMA,
        "path": args.out.display().to_string(),
        "algorithm": "xchacha20poly1305",
        "keyBytes": ENCRYPTION_KEY_BYTES,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_push(args: PushArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let scope = crate::parse_scope_id(&args.scope)?;
    let paths = super::sync_paths(&args.root, args.state_dir.clone());
    let vault_id = match args.vault_id {
        Some(explicit) => {
            mneme_sync::validate_vault_id(&explicit).map_err(super::sync_error)?;
            explicit
        }
        None => super::resolve_cli_vault_id(&args.root, &paths)?,
    };
    let signing_key = load_push_signing_key(&paths, args.identity.as_deref())?;
    let transform = build_transform(&args.transform)?;
    let issued_at = super::current_epoch_secs()?;
    let workspace = mneme_store::Workspace::open(&args.root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let runtime = super::runtime()?;

    let (backend, report, already_present) = runtime.block_on(async {
        let opened = open_remote(
            &args.target,
            IrohDirRequirement::Required,
            args.transform.max_blob_bytes,
            Some(&paths),
        )
        .await?;
        let backend = opened.backend;
        let head_revision = workspace
            .current_revision()
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let head_sequence = workspace
            .current_sequence()
            .map_err(|error| crate::CliError::Message(error.to_string()))?;
        let expected_key =
            mneme_sync::manifest_object_key(&vault_id, head_sequence, &head_revision)
                .map_err(super::sync_error)?;
        let existing_report = check_existing_manifest_push(
            opened.remote.as_ref(),
            &vault_id,
            &scope,
            &expected_key,
            signing_key.public(),
        )
        .await?;
        let push_result = match existing_report {
            Some(existing) => Ok((existing, true)),
            None => {
                let request = mneme_sync::ArchivePushRequest {
                    workspace: &workspace,
                    vault_id: &vault_id,
                    scope: &scope,
                    signing_key: &signing_key,
                    issued_at_unix_secs: issued_at,
                    transform: &transform,
                };
                mneme_sync::push_workspace_archive(opened.remote.as_ref(), &request)
                    .await
                    .map(|report| (report, false))
                    .map_err(super::sync_error)
            }
        };
        let shutdown_result = opened.shutdown().await;
        let (report, already_present) = push_result?;
        shutdown_result?;
        Ok::<_, crate::CliError>((backend, report, already_present))
    })??;

    crate::print_json(&serde_json::json!({
        "schema": PUSH_SCHEMA,
        "backend": backend.symbol(),
        "alreadyPresent": already_present,
        "vaultId": report.manifest.vault_id,
        "scope": report.manifest.scope,
        "manifestKey": report.manifest_key,
        "manifestDigest": report.manifest.manifest_digest,
        "sequence": report.manifest.sequence,
        "revision": report.manifest.revision.to_hex(),
        "eligibilityGeneration": report.manifest.eligibility_generation,
        "signer": report.manifest.signer.to_string(),
        "exchangeBundleDigest": format_content_digest(&report.manifest.exchange_bundle_digest),
        "suppressionLedgerDigest": format_content_digest(&report.manifest.suppression_ledger_digest),
        "blobCount": report.manifest.blob_entries.len(),
        "blobsUploaded": report.blobs_uploaded,
        "blobsDeduplicated": report.blobs_deduplicated,
        "totalEncodedBytes": report.total_encoded_bytes,
        "encrypted": transform.encryption_key.is_some(),
        "zstdForText": transform.zstd_for_text,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

async fn check_existing_manifest_push(
    remote: &dyn mneme_sync::CaRemote,
    vault_id: &str,
    scope: &mneme_core::ScopeId,
    manifest_key: &str,
    signer: iroh::EndpointId,
) -> Result<Option<mneme_sync::ArchivePushReport>, crate::CliError> {
    let summaries = remote
        .list_manifests(vault_id)
        .await
        .map_err(super::sync_error)?;
    let has_key = summaries.iter().any(|summary| summary.key == manifest_key);
    if !has_key {
        return Ok(None);
    }
    let existing = remote
        .get_manifest(vault_id, manifest_key)
        .await
        .map_err(super::sync_error)?;
    let mut trusted = std::collections::BTreeSet::new();
    trusted.insert(signer);
    existing.verify(&trusted).map_err(super::sync_error)?;
    if existing.scope != scope.to_string() {
        return Err(crate::CliError::Message(format!(
            "existing remote manifest {manifest_key} belongs to scope {}, not {scope}",
            existing.scope
        )));
    }
    let bundle_present = remote
        .has_blob(&existing.exchange_bundle_digest)
        .await
        .map_err(super::sync_error)?;
    let ledger_present = remote
        .has_blob(&existing.suppression_ledger_digest)
        .await
        .map_err(super::sync_error)?;
    if !bundle_present || !ledger_present {
        return Ok(None);
    }
    for entry in &existing.blob_entries {
        if !remote
            .has_blob(&entry.digest)
            .await
            .map_err(super::sync_error)?
        {
            return Ok(None);
        }
    }
    let blob_count = u64::try_from(existing.blob_entries.len())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    Ok(Some(mneme_sync::ArchivePushReport {
        manifest_key: manifest_key.to_owned(),
        manifest: existing,
        blobs_uploaded: 0,
        blobs_deduplicated: blob_count.saturating_add(2),
        total_encoded_bytes: 0,
        already_present: true,
    }))
}

fn run_list(args: ListArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let vault_id = resolve_target_vault_id(
        args.vault_id.as_deref(),
        args.root.as_deref(),
        args.state_dir.clone(),
    )?;
    let trusted_signers =
        collect_optional_trusted_signers(&args.trusted_signers, args.trust_state_dir.as_deref())?;
    let fallback_paths = args
        .root
        .as_deref()
        .map(|root| super::sync_paths(root, args.state_dir.clone()));
    let runtime = super::runtime()?;

    let (backend, entries) = runtime.block_on(async {
        let opened = open_remote(
            &args.target,
            IrohDirRequirement::Required,
            mneme_sync::DEFAULT_MAX_DECOMPRESSED_BYTES,
            fallback_paths.as_ref(),
        )
        .await?;
        let backend = opened.backend;
        let list_result =
            list_and_optionally_verify(opened.remote.as_ref(), &vault_id, trusted_signers.as_ref())
                .await;
        let shutdown_result = opened.shutdown().await;
        let entries = list_result?;
        shutdown_result?;
        Ok::<_, crate::CliError>((backend, entries))
    })??;

    crate::print_json(&serde_json::json!({
        "schema": LIST_SCHEMA,
        "backend": backend.symbol(),
        "vaultId": vault_id,
        "count": entries.len(),
        "manifests": entries,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

async fn list_and_optionally_verify(
    remote: &dyn mneme_sync::CaRemote,
    vault_id: &str,
    trusted_signers: Option<&std::collections::BTreeSet<iroh::EndpointId>>,
) -> Result<Vec<serde_json::Value>, crate::CliError> {
    let summaries = remote
        .list_manifests(vault_id)
        .await
        .map_err(super::sync_error)?;
    let mut entries = Vec::with_capacity(summaries.len());
    for summary in summaries {
        if let Some(trusted) = trusted_signers {
            let manifest = remote
                .get_manifest(vault_id, &summary.key)
                .await
                .map_err(super::sync_error)?;
            let is_trusted_signer = trusted.contains(&manifest.signer);
            if is_trusted_signer {
                manifest.verify(trusted).map_err(super::sync_error)?;
            }
            entries.push(serde_json::json!({
                "manifestKey": summary.key,
                "sequence": summary.sequence,
                "revision": summary.revision_hex,
                "vaultId": summary.vault_id,
                "signer": manifest.signer.to_string(),
                "trusted": is_trusted_signer,
                "manifestDigest": manifest.manifest_digest,
                "scope": manifest.scope,
                "eligibilityGeneration": manifest.eligibility_generation,
                "blobCount": manifest.blob_entries.len(),
            }));
        } else {
            entries.push(serde_json::json!({
                "manifestKey": summary.key,
                "sequence": summary.sequence,
                "revision": summary.revision_hex,
                "vaultId": summary.vault_id,
            }));
        }
    }
    Ok(entries)
}

fn run_verify(args: VerifyArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let vault_id = resolve_target_vault_id(
        args.vault_id.as_deref(),
        args.root.as_deref(),
        args.state_dir.clone(),
    )?;
    let trusted_signers =
        collect_required_trusted_signers(&args.trusted_signers, args.trust_state_dir.as_deref())?;
    let transform = build_transform(&args.transform)?;
    let fallback_paths = args
        .root
        .as_deref()
        .map(|root| super::sync_paths(root, args.state_dir.clone()));
    let runtime = super::runtime()?;

    let (backend, report) = runtime.block_on(async {
        let opened = open_remote(
            &args.target,
            IrohDirRequirement::Required,
            args.transform.max_blob_bytes,
            fallback_paths.as_ref(),
        )
        .await?;
        let backend = opened.backend;
        let staging = tempfile::tempdir()
            .map_err(|error| crate::CliError::Message(format!("create verify staging: {error}")))?;
        let staged_dest = staging.path().join("verified-workspace");
        let request = mneme_sync::ArchiveRestoreRequest {
            vault_id: &vault_id,
            manifest_key: args.manifest_key.as_deref(),
            destination: &staged_dest,
            trusted_signers: &trusted_signers,
            transform: &transform,
            workspace_config: std::sync::Arc::new(crate::workspace_config),
            max_blob_bytes: args.transform.max_blob_bytes,
        };
        let restore_result =
            mneme_sync::restore_workspace_archive(opened.remote.as_ref(), &request)
                .await
                .map_err(super::sync_error);
        let shutdown_result = opened.shutdown().await;
        let report = restore_result?;
        shutdown_result?;
        Ok::<_, crate::CliError>((backend, report))
    })??;

    let blob_digests: Vec<String> = report
        .manifest
        .blob_entries
        .iter()
        .map(|entry| format_content_digest(&entry.digest))
        .collect();
    crate::print_json(&serde_json::json!({
        "schema": VERIFY_SCHEMA,
        "healthy": report.verify_report.is_healthy(),
        "backend": backend.symbol(),
        "vaultId": report.manifest.vault_id,
        "scope": report.manifest.scope,
        "manifestKey": report.manifest_key,
        "manifestDigest": report.manifest.manifest_digest,
        "sequence": report.manifest.sequence,
        "revision": report.manifest.revision.to_hex(),
        "eligibilityGeneration": report.manifest.eligibility_generation,
        "effectiveEligibilityGeneration": report.effective_eligibility_generation,
        "suppressionLedgersScanned": report.suppression_ledgers_scanned,
        "signer": report.manifest.signer.to_string(),
        "exchangeBundleDigest": format_content_digest(&report.manifest.exchange_bundle_digest),
        "suppressionLedgerDigest": format_content_digest(&report.manifest.suppression_ledger_digest),
        "blobsVerified": report.blobs_verified,
        "blobDigests": blob_digests,
        "blobsChecked": report.verify_report.blobs_checked,
        "bytesVerified": report.verify_report.bytes_verified,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_restore(args: RestoreArgs) -> Result<std::process::ExitCode, crate::CliError> {
    mneme_sync::validate_vault_id(&args.vault_id).map_err(super::sync_error)?;
    let trusted_signers =
        collect_required_trusted_signers(&args.trusted_signers, args.trust_state_dir.as_deref())?;
    let transform = build_transform(&args.transform)?;
    let runtime = super::runtime()?;

    let (backend, report) = runtime.block_on(async {
        let opened = open_remote(
            &args.target,
            IrohDirRequirement::Required,
            args.transform.max_blob_bytes,
            None,
        )
        .await?;
        let backend = opened.backend;
        let request = mneme_sync::ArchiveRestoreRequest {
            vault_id: &args.vault_id,
            manifest_key: args.manifest_key.as_deref(),
            destination: &args.destination,
            trusted_signers: &trusted_signers,
            transform: &transform,
            workspace_config: std::sync::Arc::new(crate::workspace_config),
            max_blob_bytes: args.transform.max_blob_bytes,
        };
        let restore_result =
            mneme_sync::restore_workspace_archive(opened.remote.as_ref(), &request)
                .await
                .map_err(super::sync_error);
        let shutdown_result = opened.shutdown().await;
        let report = restore_result?;
        shutdown_result?;
        Ok::<_, crate::CliError>((backend, report))
    })??;

    crate::print_json(&serde_json::json!({
        "schema": RESTORE_SCHEMA,
        "backend": backend.symbol(),
        "vaultId": report.manifest.vault_id,
        "scope": report.manifest.scope,
        "manifestKey": report.manifest_key,
        "manifestDigest": report.manifest.manifest_digest,
        "remoteRevision": report.manifest.revision.to_hex(),
        "remoteSequence": report.manifest.sequence,
        "localRevision": report.local_revision.to_hex(),
        "localSequence": report.local_sequence,
        "suppressionLedgersScanned": report.suppression_ledgers_scanned,
        "effectiveEligibilityGeneration": report.effective_eligibility_generation,
        "blobsVerified": report.blobs_verified,
        "verifyHealthy": report.verify_report.is_healthy(),
        "blobsChecked": report.verify_report.blobs_checked,
        "bytesVerified": report.verify_report.bytes_verified,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

fn run_pull(args: PullArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let dest_exists = std::fs::symlink_metadata(&args.destination).is_ok();
    let vault_id = match args.vault_id.as_deref() {
        Some(explicit) => {
            mneme_sync::validate_vault_id(explicit).map_err(super::sync_error)?;
            explicit.to_owned()
        }
        None if dest_exists => {
            let paths = super::sync_paths(&args.destination, args.state_dir.clone());
            super::resolve_cli_vault_id(&args.destination, &paths)?
        }
        None => {
            return Err(crate::CliError::Message(
                "--vault-id is required when pulling into a fresh destination".to_owned(),
            ));
        }
    };
    let trusted_signers =
        collect_required_trusted_signers(&args.trusted_signers, args.trust_state_dir.as_deref())?;
    let transform = build_transform(&args.transform)?;
    let fallback_paths = if dest_exists {
        Some(super::sync_paths(&args.destination, args.state_dir.clone()))
    } else {
        None
    };
    let runtime = super::runtime()?;

    let outcome = runtime.block_on(async {
        let opened = open_remote(
            &args.target,
            IrohDirRequirement::Required,
            args.transform.max_blob_bytes,
            fallback_paths.as_ref(),
        )
        .await?;
        let backend = opened.backend;
        let pull_result = if dest_exists {
            pull_into_existing_workspace(
                opened.remote.as_ref(),
                &args.destination,
                &vault_id,
                args.manifest_key.as_deref(),
                &trusted_signers,
                &transform,
                args.transform.max_blob_bytes,
            )
            .await
        } else {
            let request = mneme_sync::ArchiveRestoreRequest {
                vault_id: &vault_id,
                manifest_key: args.manifest_key.as_deref(),
                destination: &args.destination,
                trusted_signers: &trusted_signers,
                transform: &transform,
                workspace_config: std::sync::Arc::new(crate::workspace_config),
                max_blob_bytes: args.transform.max_blob_bytes,
            };
            let report = mneme_sync::restore_workspace_archive(opened.remote.as_ref(), &request)
                .await
                .map_err(super::sync_error)?;
            Ok(PullSummary {
                disposition: mneme_sync::PullDisposition::Restored,
                manifest_key: report.manifest_key,
                manifest: report.manifest,
                local_revision: report.local_revision,
                local_sequence: report.local_sequence,
                suppression_ledgers_scanned: report.suppression_ledgers_scanned,
                effective_eligibility_generation: report.effective_eligibility_generation,
                blobs_verified: report.blobs_verified,
                verify_report: report.verify_report,
            })
        };
        let shutdown_result = opened.shutdown().await;
        let summary = pull_result?;
        shutdown_result?;
        Ok::<_, crate::CliError>((backend, summary))
    })??;

    let (backend, summary) = outcome;
    crate::print_json(&serde_json::json!({
        "schema": PULL_SCHEMA,
        "backend": backend.symbol(),
        "disposition": summary.disposition.symbol(),
        "vaultId": summary.manifest.vault_id,
        "scope": summary.manifest.scope,
        "manifestKey": summary.manifest_key,
        "manifestDigest": summary.manifest.manifest_digest,
        "remoteRevision": summary.manifest.revision.to_hex(),
        "remoteSequence": summary.manifest.sequence,
        "localRevision": summary.local_revision.to_hex(),
        "localSequence": summary.local_sequence,
        "suppressionLedgersScanned": summary.suppression_ledgers_scanned,
        "effectiveEligibilityGeneration": summary.effective_eligibility_generation,
        "blobsVerified": summary.blobs_verified,
        "verifyHealthy": summary.verify_report.is_healthy(),
        "blobsChecked": summary.verify_report.blobs_checked,
        "bytesVerified": summary.verify_report.bytes_verified,
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

struct PullSummary {
    disposition: mneme_sync::PullDisposition,
    manifest_key: String,
    manifest: mneme_sync::SignedRemoteManifest,
    local_revision: mneme_core::WorkspaceRevisionId,
    local_sequence: u64,
    suppression_ledgers_scanned: u64,
    effective_eligibility_generation: u64,
    blobs_verified: u64,
    verify_report: mneme_store::VerifyReport,
}

async fn pull_into_existing_workspace(
    remote: &dyn mneme_sync::CaRemote,
    destination: &std::path::Path,
    vault_id: &str,
    manifest_key: Option<&str>,
    trusted_signers: &std::collections::BTreeSet<iroh::EndpointId>,
    transform: &mneme_sync::BlobTransformConfig,
    max_blob_bytes: u64,
) -> Result<PullSummary, crate::CliError> {
    // Stage through `restore_workspace_archive` so ALL trusted manifests and
    // suppression ledgers are verified and merged monotonically before ingest.
    let staging = tempfile::tempdir()
        .map_err(|error| crate::CliError::Message(format!("create pull staging dir: {error}")))?;
    let staged_workspace_dir = staging.path().join("staged-workspace");
    let request = mneme_sync::ArchiveRestoreRequest {
        vault_id,
        manifest_key,
        destination: &staged_workspace_dir,
        trusted_signers,
        transform,
        workspace_config: std::sync::Arc::new(crate::workspace_config),
        max_blob_bytes,
    };
    let report = mneme_sync::restore_workspace_archive(remote, &request)
        .await
        .map_err(super::sync_error)?;

    let scope = crate::parse_scope_id(&report.manifest.scope)?;
    let staged_ws = mneme_store::Workspace::open(&staged_workspace_dir, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let sanitized_archive = staging.path().join("sanitized-exchange.mneme");
    let _exported = staged_ws
        .export_portable(&sanitized_archive, &scope)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    drop(staged_ws);

    let mut dest_ws = mneme_store::Workspace::open(destination, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let ingested = mneme_store::portability::ingest_into(&sanitized_archive, &mut dest_ws)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    let effective_eligibility_generation = dest_ws
        .eligibility_generation()
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    drop(dest_ws);

    let verify_report = mneme_store::verify_workspace(destination, mneme_store::VerifyMode::Full)
        .map_err(|error| crate::CliError::Message(error.to_string()))?;
    if !verify_report.is_healthy() {
        return Err(crate::CliError::Message(format!(
            "{} integrity issues reported by verify_workspace after remote pull",
            verify_report.issues.len()
        )));
    }
    let disposition = match ingested.status {
        mneme_store::portability::IngestOutcomeStatus::Updated => {
            mneme_sync::PullDisposition::Updated
        }
        mneme_store::portability::IngestOutcomeStatus::AlreadyUpToDate => {
            mneme_sync::PullDisposition::AlreadyUpToDate
        }
    };
    Ok(PullSummary {
        disposition,
        manifest_key: report.manifest_key,
        manifest: report.manifest,
        local_revision: ingested.local_revision,
        local_sequence: ingested.local_sequence,
        suppression_ledgers_scanned: report.suppression_ledgers_scanned,
        effective_eligibility_generation: effective_eligibility_generation
            .max(report.effective_eligibility_generation),
        blobs_verified: report.blobs_verified,
        verify_report,
    })
}

fn run_hydrate(args: HydrateArgs) -> Result<std::process::ExitCode, crate::CliError> {
    let vault_id = resolve_target_vault_id(
        args.vault_id.as_deref(),
        args.root.as_deref(),
        args.state_dir.clone(),
    )?;
    let digest = parse_content_digest(&args.digest)?;
    let transform = build_transform(&args.transform)?;
    let fallback_s3 = build_optional_fallback_s3(&args.fallback)?;
    let fallback_paths = args
        .root
        .as_deref()
        .map(|root| super::sync_paths(root, args.state_dir.clone()));
    let runtime = super::runtime()?;

    let hydrated = runtime.block_on(async {
        let opened = open_remote(
            &args.target,
            IrohDirRequirement::OptionalWithPeer,
            args.transform.max_blob_bytes,
            fallback_paths.as_ref(),
        )
        .await?;
        let fallback_ref = fallback_s3
            .as_ref()
            .map(|remote| remote as &dyn mneme_sync::CaRemote);
        let hydrate_result = mneme_sync::hydrate_blob_with_fallback(
            opened.remote.as_ref(),
            fallback_ref,
            &vault_id,
            &digest,
            args.transform.max_blob_bytes,
            &transform,
        )
        .await
        .map_err(super::sync_error);
        let shutdown_result = opened.shutdown().await;
        let hydrated = hydrate_result?;
        shutdown_result?;
        Ok::<_, crate::CliError>(hydrated)
    })??;

    write_file_exclusive(&args.out, &hydrated.bytes)?;
    let source = match hydrated.source {
        mneme_sync::HydratedBlobSource::Primary => "primary",
        mneme_sync::HydratedBlobSource::Fallback => "fallback",
    };
    crate::print_json(&serde_json::json!({
        "schema": HYDRATE_SCHEMA,
        "vaultId": vault_id,
        "digest": format_content_digest(&digest),
        "source": source,
        "bytes": hydrated.bytes.len(),
        "out": args.out.display().to_string(),
    }))?;
    Ok(std::process::ExitCode::SUCCESS)
}

async fn open_remote(
    args: &RemoteTargetArgs,
    dir_requirement: IrohDirRequirement,
    max_blob_bytes: u64,
    fallback_paths: Option<&mneme_sync::SyncPaths>,
) -> Result<OpenedRemote, crate::CliError> {
    match args.backend {
        BackendArg::S3 => {
            let remote = build_s3_remote(args)?;
            Ok(OpenedRemote {
                backend: BackendArg::S3,
                remote: Box::new(remote),
                peer_node: None,
            })
        }
        BackendArg::IrohBlobs => {
            if args.iroh_dir.is_none()
                && (matches!(dir_requirement, IrohDirRequirement::Required) || args.peer.is_none())
            {
                return Err(crate::CliError::Message(
                    "--iroh-dir is required for --backend iroh-blobs".to_owned(),
                ));
            }
            let peer_source = bind_optional_peer_node(args, fallback_paths).await?;
            let peer_node = peer_source.as_ref().map(|(node, _)| node.clone());
            let remote =
                PersistentIrohRemote::open(args.iroh_dir.clone(), peer_source, max_blob_bytes)
                    .await?;
            Ok(OpenedRemote {
                backend: BackendArg::IrohBlobs,
                remote: Box::new(remote),
                peer_node,
            })
        }
    }
}

async fn bind_optional_peer_node(
    args: &RemoteTargetArgs,
    fallback_paths: Option<&mneme_sync::SyncPaths>,
) -> Result<Option<(mneme_sync::SyncNode, iroh::EndpointId)>, crate::CliError> {
    let Some(peer_raw) = args.peer.as_deref() else {
        return Ok(None);
    };
    let peer = mneme_sync::parse_endpoint_id(peer_raw).map_err(super::sync_error)?;
    let paths = match &args.peer_state_dir {
        Some(dir) => mneme_sync::SyncPaths::new(dir.clone()),
        None => fallback_paths.cloned().ok_or_else(|| {
            crate::CliError::Message(
                "--peer requires --peer-state-dir (or --root) to load identity and allowlist"
                    .to_owned(),
            )
        })?,
    };
    let secret_key = match args.peer_identity.as_deref() {
        Some(path) => super::load_existing_secret_key(path)?.ok_or_else(|| {
            crate::CliError::Message(format!("peer identity {} not found", path.display()))
        })?,
        None => super::load_existing_secret_key(&paths.identity_path())?.ok_or_else(|| {
            crate::CliError::Message(format!(
                "sync identity {} not found; initialize with `mneme sync identity`",
                paths.identity_path().display()
            ))
        })?,
    };
    let allowlist = mneme_sync::SharedAllowlist::new(
        mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(super::sync_error)?,
    );
    let revocations = mneme_sync::SharedRevocationSet::new(
        mneme_sync::RevocationSet::load(&paths.revocations_path()).map_err(super::sync_error)?,
    );
    let node = mneme_sync::SyncNode::bind(mneme_sync::SyncNodeConfig {
        secret_key,
        allowlist,
        revocations,
        trusted_roots: std::collections::BTreeSet::new(),
        clock: super::sync_clock(),
        discovery: mneme_sync::DiscoveryMode::OfflineLoopback,
        relay: mneme_sync::RelayPreference::Disabled,
        bind_addrs: Vec::new(),
    })
    .await
    .map_err(super::sync_error)?;
    if !args.peer_addrs.is_empty() {
        let mut endpoint_addr = iroh::EndpointAddr::new(peer);
        for &addr in &args.peer_addrs {
            endpoint_addr = endpoint_addr.with_ip_addr(addr);
        }
        node.add_peer_addr(endpoint_addr);
    }
    Ok(Some((node, peer)))
}

fn build_s3_remote(args: &RemoteTargetArgs) -> Result<mneme_sync::S3CaRemote, crate::CliError> {
    let endpoint_url = resolve_string_or_env(args.s3_endpoint.as_deref(), ENV_S3_ENDPOINT)?
        .ok_or_else(|| {
            crate::CliError::Message(format!(
                "S3 endpoint required: pass --s3-endpoint or set {ENV_S3_ENDPOINT}"
            ))
        })?;
    let bucket =
        resolve_string_or_env(args.s3_bucket.as_deref(), ENV_S3_BUCKET)?.ok_or_else(|| {
            crate::CliError::Message(format!(
                "S3 bucket required: pass --s3-bucket or set {ENV_S3_BUCKET}"
            ))
        })?;
    let region = resolve_string_or_env(args.s3_region.as_deref(), ENV_S3_REGION)?
        .unwrap_or_else(|| DEFAULT_S3_REGION.to_owned());
    let prefix = resolve_string_or_env(args.s3_prefix.as_deref(), ENV_S3_PREFIX)?;
    let path_style = args.s3_path_style || env_flag_enabled(ENV_S3_PATH_STYLE);
    let credentials = load_s3_credentials(args.s3_credentials_file.as_deref())?;
    mneme_sync::S3CaRemote::new(mneme_sync::S3RemoteConfig {
        endpoint_url,
        bucket,
        region,
        prefix,
        credentials,
        path_style,
        timeout: std::time::Duration::from_secs(args.s3_timeout_secs),
        clock: super::sync_clock(),
    })
    .map_err(super::sync_error)
}

fn build_optional_fallback_s3(
    args: &FallbackS3Args,
) -> Result<Option<mneme_sync::S3CaRemote>, crate::CliError> {
    let has_any = args.fallback_s3_endpoint.is_some()
        || args.fallback_s3_bucket.is_some()
        || args.fallback_s3_region.is_some()
        || args.fallback_s3_prefix.is_some()
        || args.fallback_s3_path_style
        || args.fallback_s3_credentials_file.is_some();
    if !has_any {
        return Ok(None);
    }
    let endpoint_url = args.fallback_s3_endpoint.clone().ok_or_else(|| {
        crate::CliError::Message(
            "--fallback-s3-endpoint is required when configuring S3 fallback".to_owned(),
        )
    })?;
    let bucket = args.fallback_s3_bucket.clone().ok_or_else(|| {
        crate::CliError::Message(
            "--fallback-s3-bucket is required when configuring S3 fallback".to_owned(),
        )
    })?;
    let region = args
        .fallback_s3_region
        .clone()
        .unwrap_or_else(|| DEFAULT_S3_REGION.to_owned());
    let credentials = load_s3_credentials(args.fallback_s3_credentials_file.as_deref())?;
    let remote = mneme_sync::S3CaRemote::new(mneme_sync::S3RemoteConfig {
        endpoint_url,
        bucket,
        region,
        prefix: args.fallback_s3_prefix.clone(),
        credentials,
        path_style: args.fallback_s3_path_style,
        timeout: std::time::Duration::from_secs(args.fallback_s3_timeout_secs),
        clock: super::sync_clock(),
    })
    .map_err(super::sync_error)?;
    Ok(Some(remote))
}

fn load_s3_credentials(
    path: Option<&std::path::Path>,
) -> Result<mneme_sync::S3Credentials, crate::CliError> {
    if let Some(file_path) = path {
        return load_s3_credentials_from_file(file_path);
    }
    let access_key = std::env::var(ENV_S3_ACCESS_KEY_ID)
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var(ENV_AWS_ACCESS_KEY_ID)
                .ok()
                .filter(|value| !value.is_empty())
        })
        .ok_or_else(|| {
            crate::CliError::Message(format!(
                "S3 credentials missing: pass --s3-credentials-file or set {ENV_S3_ACCESS_KEY_ID}/{ENV_AWS_ACCESS_KEY_ID}"
            ))
        })?;
    let secret_key = std::env::var(ENV_S3_SECRET_ACCESS_KEY)
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var(ENV_AWS_SECRET_ACCESS_KEY)
                .ok()
                .filter(|value| !value.is_empty())
        })
        .ok_or_else(|| {
            crate::CliError::Message(format!(
                "S3 secret key missing: pass --s3-credentials-file or set {ENV_S3_SECRET_ACCESS_KEY}/{ENV_AWS_SECRET_ACCESS_KEY}"
            ))
        })?;
    let session_token = std::env::var(ENV_S3_SESSION_TOKEN)
        .ok()
        .filter(|value| !value.is_empty())
        .or_else(|| {
            std::env::var(ENV_AWS_SESSION_TOKEN)
                .ok()
                .filter(|value| !value.is_empty())
        });
    mneme_sync::S3Credentials::new(access_key, secret_key, session_token).map_err(super::sync_error)
}

fn load_s3_credentials_from_file(
    path: &std::path::Path,
) -> Result<mneme_sync::S3Credentials, crate::CliError> {
    let mut bytes =
        read_restricted_secret_file("s3 credentials", path, MAX_CREDENTIALS_FILE_BYTES)?;
    let parsed: Result<S3CredentialsFile, serde_json::Error> = serde_json::from_slice(&bytes);
    super::discovery::wipe_vec(&mut bytes);
    let mut creds = parsed.map_err(|_| {
        crate::CliError::Message(format!(
            "parse s3 credentials {}: invalid JSON structure",
            path.display()
        ))
    })?;
    let built = mneme_sync::S3Credentials::new(
        creds.access_key_id.clone(),
        creds.secret_access_key.clone(),
        creds.session_token.clone(),
    )
    .map_err(super::sync_error);
    super::discovery::wipe_string(&mut creds.access_key_id);
    super::discovery::wipe_string(&mut creds.secret_access_key);
    if let Some(token) = &mut creds.session_token {
        super::discovery::wipe_string(token);
    }
    built
}

fn build_transform(
    args: &TransformArgs,
) -> Result<mneme_sync::BlobTransformConfig, crate::CliError> {
    let key_path = match &args.encryption_key_file {
        Some(path) => Some(path.clone()),
        None => std::env::var_os(ENV_ENCRYPTION_KEY_FILE)
            .filter(|value| !value.is_empty())
            .map(std::path::PathBuf::from),
    };
    let encryption_key = match key_path {
        Some(path) => Some(load_encryption_key_file(&path)?),
        None => None,
    };
    Ok(mneme_sync::BlobTransformConfig {
        encryption_key,
        zstd_for_text: !args.no_zstd,
        max_decompressed_bytes: args.max_blob_bytes,
    })
}

fn load_encryption_key_file(
    path: &std::path::Path,
) -> Result<mneme_sync::RemoteEncryptionKey, crate::CliError> {
    let mut bytes =
        read_restricted_secret_file("remote encryption key", path, MAX_ENCRYPTION_KEY_FILE_BYTES)?;
    let decoded = decode_hex_key_32(&bytes);
    super::discovery::wipe_vec(&mut bytes);
    let mut raw = decoded.map_err(|reason| {
        crate::CliError::Message(format!(
            "read remote encryption key {}: {reason}",
            path.display()
        ))
    })?;
    let key = mneme_sync::RemoteEncryptionKey::from_bytes(raw).map_err(super::sync_error);
    super::discovery::wipe_key(&mut raw);
    key
}

fn decode_hex_key_32(bytes: &[u8]) -> Result<[u8; ENCRYPTION_KEY_BYTES], String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "not 64 hex characters".to_owned())?;
    let trimmed = text.trim();
    if trimmed.len() != ENCRYPTION_KEY_HEX_LEN {
        return Err("expected 64 hexadecimal characters".to_owned());
    }
    let mut lower = trimmed.to_ascii_lowercase();
    let decoded = mneme_core::decode_hex_32(&lower).map_err(|_| "not 64 hex characters".to_owned());
    super::discovery::wipe_string(&mut lower);
    decoded
}

fn read_restricted_secret_file(
    label: &str,
    path: &std::path::Path,
    max_bytes: u64,
) -> Result<Vec<u8>, crate::CliError> {
    let failure = |detail: &dyn std::fmt::Display| {
        crate::CliError::Message(format!("read {label} {}: {detail}", path.display()))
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
    super::discovery::check_key_permissions(label, path, &metadata)
        .map_err(crate::CliError::Message)?;
    let mut bytes = Vec::new();
    let read_result = file
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes);
    if let Err(error) = read_result {
        super::discovery::wipe_vec(&mut bytes);
        return Err(failure(&error));
    }
    let actual_len = u64::try_from(bytes.len()).map_err(|error| failure(&error))?;
    if actual_len > max_bytes {
        super::discovery::wipe_vec(&mut bytes);
        return Err(failure(&format!("larger than {max_bytes} bytes")));
    }
    Ok(bytes)
}

fn load_push_signing_key(
    paths: &mneme_sync::SyncPaths,
    explicit_identity: Option<&std::path::Path>,
) -> Result<iroh::SecretKey, crate::CliError> {
    match explicit_identity {
        Some(path) => super::load_existing_secret_key(path)?.ok_or_else(|| {
            crate::CliError::Message(format!("signing identity {} not found", path.display()))
        }),
        None => {
            mneme_sync::load_or_create_secret_key(&paths.identity_path()).map_err(super::sync_error)
        }
    }
}

fn resolve_target_vault_id(
    explicit: Option<&str>,
    root: Option<&std::path::Path>,
    state_dir: Option<std::path::PathBuf>,
) -> Result<String, crate::CliError> {
    if let Some(vault_id) = explicit {
        mneme_sync::validate_vault_id(vault_id).map_err(super::sync_error)?;
        return Ok(vault_id.to_owned());
    }
    if let Some(ws_root) = root {
        let paths = super::sync_paths(ws_root, state_dir);
        return super::resolve_cli_vault_id(ws_root, &paths);
    }
    Err(crate::CliError::Message(
        "pass --vault-id or --root to identify the vault".to_owned(),
    ))
}

fn collect_optional_trusted_signers(
    explicit: &[String],
    trust_state_dir: Option<&std::path::Path>,
) -> Result<Option<std::collections::BTreeSet<iroh::EndpointId>>, crate::CliError> {
    if explicit.is_empty() && trust_state_dir.is_none() {
        return Ok(None);
    }
    Ok(Some(collect_required_trusted_signers(
        explicit,
        trust_state_dir,
    )?))
}

fn collect_required_trusted_signers(
    explicit: &[String],
    trust_state_dir: Option<&std::path::Path>,
) -> Result<std::collections::BTreeSet<iroh::EndpointId>, crate::CliError> {
    let mut trusted = std::collections::BTreeSet::new();
    for raw in explicit {
        let id = mneme_sync::parse_endpoint_id(raw).map_err(super::sync_error)?;
        trusted.insert(id);
    }
    if let Some(dir) = trust_state_dir {
        let paths = mneme_sync::SyncPaths::new(dir.to_path_buf());
        if let Some(local_id) = super::load_existing_endpoint_id(&paths.identity_path())? {
            trusted.insert(local_id);
        }
        let allowlist =
            mneme_sync::PeerAllowlist::load(&paths.allowlist_path()).map_err(super::sync_error)?;
        for peer in allowlist.peers() {
            trusted.insert(peer.node_id);
        }
    }
    if trusted.is_empty() {
        return Err(crate::CliError::Message(
            "at least one --trusted-signer (or populated --trust-state-dir) is required".to_owned(),
        ));
    }
    Ok(trusted)
}

fn resolve_string_or_env(
    explicit: Option<&str>,
    env_name: &str,
) -> Result<Option<String>, crate::CliError> {
    if let Some(value) = explicit {
        return Ok(Some(value.to_owned()));
    }
    match std::env::var(env_name) {
        Ok(value) if !value.is_empty() => Ok(Some(value)),
        Ok(_) | Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(crate::CliError::Message(format!(
            "environment variable {env_name} is not valid UTF-8"
        ))),
    }
}

fn env_flag_enabled(env_name: &str) -> bool {
    std::env::var(env_name)
        .ok()
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "TRUE" | "yes" | "YES"))
}

fn format_content_digest(digest: &mneme_core::ContentDigest) -> String {
    format!("{}:{}", digest.algorithm().symbol(), digest.to_hex())
}

fn source_digest_from_bytes(
    algorithm: mneme_core::HashAlgorithm,
    bytes: [u8; ENCRYPTION_KEY_BYTES],
) -> Result<mneme_core::ContentDigest, crate::CliError> {
    mneme_core::ContentDigest::from_parts(
        algorithm,
        mneme_core::EncodingProfile::RawBytesV1,
        mneme_core::ValueBoundary::SourceBytes,
        bytes,
    )
    .map_err(|reason| crate::CliError::Message(format!("construct content digest: {reason}")))
}

fn parse_content_digest(raw: &str) -> Result<mneme_core::ContentDigest, crate::CliError> {
    let (alg, hex) = raw.split_once(':').ok_or_else(|| {
        crate::CliError::Message(format!(
            "invalid content digest {raw:?}: expected blake3:<64-hex> or sha256:<64-hex>"
        ))
    })?;
    let bytes = mneme_core::decode_hex_32(hex).map_err(|error| {
        crate::CliError::Message(format!("invalid content digest hex {raw:?}: {error}"))
    })?;
    match alg {
        "blake3" => source_digest_from_bytes(mneme_core::HashAlgorithm::Blake3, bytes),
        "sha256" => source_digest_from_bytes(mneme_core::HashAlgorithm::Sha256, bytes),
        other => Err(crate::CliError::Message(format!(
            "unsupported digest algorithm {other:?}: expected blake3 or sha256"
        ))),
    }
}

async fn preload_persisted_iroh_blobs(
    remote: &mneme_sync::IrohBlobsRemote,
    root: &std::path::Path,
    max_blob_bytes: u64,
) -> Result<(), crate::CliError> {
    use mneme_sync::CaRemote as _;

    let blobs_root = root.join("blobs");
    if std::fs::symlink_metadata(&blobs_root).is_err() {
        return Ok(());
    }
    let mut loaded_count = 0_u64;
    for (alg_name, alg) in [
        ("blake3", mneme_core::HashAlgorithm::Blake3),
        ("sha256", mneme_core::HashAlgorithm::Sha256),
    ] {
        let alg_dir = blobs_root.join(alg_name);
        if std::fs::symlink_metadata(&alg_dir).is_err() {
            continue;
        }
        let shard_entries = std::fs::read_dir(&alg_dir).map_err(|error| {
            crate::CliError::Message(format!("read {}: {error}", alg_dir.display()))
        })?;
        for shard_entry in shard_entries {
            let shard_entry = shard_entry.map_err(|error| {
                crate::CliError::Message(format!("iterate {}: {error}", alg_dir.display()))
            })?;
            let shard_path = shard_entry.path();
            let shard_meta = std::fs::symlink_metadata(&shard_path).map_err(|error| {
                crate::CliError::Message(format!("stat {}: {error}", shard_path.display()))
            })?;
            if !shard_meta.file_type().is_dir() {
                continue;
            }
            let shard_name = shard_entry
                .file_name()
                .to_str()
                .ok_or_else(|| {
                    crate::CliError::Message("non-UTF-8 shard directory in iroh-dir".to_owned())
                })?
                .to_owned();
            if shard_name.len() != SHARD_PREFIX_LEN {
                continue;
            }
            let files = std::fs::read_dir(&shard_path).map_err(|error| {
                crate::CliError::Message(format!("read {}: {error}", shard_path.display()))
            })?;
            for file_entry in files {
                let file_entry = file_entry.map_err(|error| {
                    crate::CliError::Message(format!("iterate {}: {error}", shard_path.display()))
                })?;
                let file_path = file_entry.path();
                let meta = std::fs::symlink_metadata(&file_path).map_err(|error| {
                    crate::CliError::Message(format!("stat {}: {error}", file_path.display()))
                })?;
                if !meta.file_type().is_file() {
                    continue;
                }
                let hex = file_entry
                    .file_name()
                    .to_str()
                    .ok_or_else(|| {
                        crate::CliError::Message("non-UTF-8 blob filename in iroh-dir".to_owned())
                    })?
                    .to_owned();
                if hex.starts_with('.') {
                    continue;
                }
                if !hex.starts_with(&shard_name) {
                    return Err(crate::CliError::Message(format!(
                        "persisted blob {} disagrees with shard directory {shard_name}",
                        file_path.display()
                    )));
                }
                loaded_count = loaded_count.saturating_add(1);
                if loaded_count > mneme_sync::MAX_REMOTE_MANIFEST_BLOBS {
                    return Err(crate::CliError::Message(format!(
                        "iroh-dir exceeds maximum {} persisted blobs",
                        mneme_sync::MAX_REMOTE_MANIFEST_BLOBS
                    )));
                }
                let key = format!("blobs/{alg_name}/{shard_name}/{hex}");
                mneme_sync::validate_remote_key(&key).map_err(super::sync_error)?;
                let digest_bytes = mneme_core::decode_hex_32(&hex).map_err(|error| {
                    crate::CliError::Message(format!(
                        "invalid persisted blob digest {}: {error}",
                        file_path.display()
                    ))
                })?;
                let digest = source_digest_from_bytes(alg, digest_bytes)?;
                let bytes = read_bounded_regular_file(&file_path, max_blob_bytes)?;
                let _disp = remote
                    .put_blob(&digest, &bytes)
                    .await
                    .map_err(super::sync_error)?;
            }
        }
    }
    Ok(())
}

fn register_manifest_sha256_mappings(
    remote: &mneme_sync::IrohBlobsRemote,
    root: &std::path::Path,
) -> Result<(), crate::CliError> {
    let manifests_dir = root.join("manifests");
    if std::fs::symlink_metadata(&manifests_dir).is_err() {
        return Ok(());
    }
    let vaults = std::fs::read_dir(&manifests_dir).map_err(|error| {
        crate::CliError::Message(format!("read {}: {error}", manifests_dir.display()))
    })?;
    for vault_entry in vaults {
        let vault_entry = vault_entry.map_err(|error| {
            crate::CliError::Message(format!("iterate {}: {error}", manifests_dir.display()))
        })?;
        let vault_path = vault_entry.path();
        if !std::fs::symlink_metadata(&vault_path)
            .map(|meta| meta.file_type().is_dir())
            .unwrap_or(false)
        {
            continue;
        }
        let files = std::fs::read_dir(&vault_path).map_err(|error| {
            crate::CliError::Message(format!("read {}: {error}", vault_path.display()))
        })?;
        for file_entry in files {
            let file_entry = file_entry.map_err(|error| {
                crate::CliError::Message(format!("iterate {}: {error}", vault_path.display()))
            })?;
            let file_path = file_entry.path();
            if !file_path.extension().is_some_and(|ext| ext == "json") {
                continue;
            }
            let raw = read_bounded_regular_file(&file_path, mneme_sync::MAX_REMOTE_MANIFEST_BYTES)?;
            let manifest: mneme_sync::SignedRemoteManifest =
                serde_json::from_slice(&raw).map_err(|error| {
                    crate::CliError::Message(format!(
                        "parse manifest {}: {error}",
                        file_path.display()
                    ))
                })?;
            remote
                .digest_map()
                .register_from_manifest(&manifest)
                .map_err(super::sync_error)?;
        }
    }
    Ok(())
}

fn persist_iroh_blob_write_once(
    root: &std::path::Path,
    digest: &mneme_core::ContentDigest,
    bytes: &[u8],
) -> mneme_sync::Result<()> {
    let key = mneme_sync::blob_object_key(digest);
    mneme_sync::validate_remote_key(&key)?;
    let target = root.join(&key);
    if std::fs::symlink_metadata(&target).is_ok() {
        return Ok(());
    }
    let parent = target.parent().ok_or_else(|| {
        mneme_sync::Failure::InvalidConfig("persisted blob path has no parent".to_owned())
    })?;
    std::fs::create_dir_all(parent).map_err(|error| {
        mneme_sync::Failure::Io(format!("create blob dir {}: {error}", parent.display()))
    })?;
    write_atomic_exclusive(
        &target,
        bytes,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
    )
    .map_err(|error| mneme_sync::Failure::Io(error.to_string()))
}

fn read_bounded_regular_file(
    path: &std::path::Path,
    max_bytes: u64,
) -> Result<Vec<u8>, crate::CliError> {
    let fd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| crate::CliError::Message(format!("open {}: {error}", path.display())))?;
    let file = std::fs::File::from(fd);
    let metadata = file
        .metadata()
        .map_err(|error| crate::CliError::Message(format!("stat {}: {error}", path.display())))?;
    if !metadata.file_type().is_file() {
        return Err(crate::CliError::Message(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", path.display())))?;
    let actual_len =
        u64::try_from(bytes.len()).map_err(|error| crate::CliError::Message(error.to_string()))?;
    if actual_len > max_bytes {
        return Err(crate::CliError::Message(format!(
            "{} exceeds byte limit {max_bytes}",
            path.display()
        )));
    }
    Ok(bytes)
}

fn write_secret_file_exclusive(
    path: &std::path::Path,
    bytes: &[u8],
) -> Result<(), crate::CliError> {
    write_atomic_exclusive(path, bytes, rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR)
}

fn write_file_exclusive(path: &std::path::Path, bytes: &[u8]) -> Result<(), crate::CliError> {
    write_atomic_exclusive(
        path,
        bytes,
        rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR | rustix::fs::Mode::RGRP,
    )
}

fn write_atomic_exclusive(
    path: &std::path::Path,
    bytes: &[u8],
    mode: rustix::fs::Mode,
) -> Result<(), crate::CliError> {
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(crate::CliError::Message(format!(
            "refusing to overwrite existing path {}",
            path.display()
        )));
    }
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    std::fs::create_dir_all(parent).map_err(|error| {
        crate::CliError::Message(format!("create {}: {error}", parent.display()))
    })?;
    let mut nonce = [0_u8; TEMP_NONCE_BYTES];
    getrandom::fill(&mut nonce)
        .map_err(|error| crate::CliError::Message(format!("generate temp nonce: {error}")))?;
    let tmp = parent.join(format!(
        ".mneme-remote-{}.tmp",
        mneme_core::encode_hex_bytes(&nonce)
    ));
    let fd = rustix::fs::open(
        &tmp,
        rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        mode,
    )
    .map_err(|error| crate::CliError::Message(format!("create {}: {error}", tmp.display())))?;
    let mut file = std::fs::File::from(fd);
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        if std::fs::remove_file(&tmp).is_err() {
            // Best-effort cleanup of temp file after write failure.
        }
        return Err(crate::CliError::Message(format!(
            "write {}: {error}",
            tmp.display()
        )));
    }
    drop(file);
    if std::fs::symlink_metadata(path).is_ok() {
        if std::fs::remove_file(&tmp).is_err() {
            // Best-effort cleanup of temp file after concurrent collision.
        }
        return Err(crate::CliError::Message(format!(
            "refusing to overwrite existing path {}",
            path.display()
        )));
    }
    if let Err(error) = std::fs::rename(&tmp, path) {
        if std::fs::remove_file(&tmp).is_err() {
            // Best-effort cleanup of temp file after rename failure.
        }
        return Err(crate::CliError::Message(format!(
            "publish {}: {error}",
            path.display()
        )));
    }
    let dir_file = std::fs::File::open(parent).map_err(|error| {
        crate::CliError::Message(format!("open {} for sync: {error}", parent.display()))
    })?;
    dir_file
        .sync_all()
        .map_err(|error| crate::CliError::Message(format!("sync {}: {error}", parent.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_format_content_digests_roundtrip() {
        let blake3_digest = mneme_core::ContentDigest::of_source_bytes(b"hello blake3");
        let encoded = format_content_digest(&blake3_digest);
        assert!(encoded.starts_with("blake3:"));
        let parsed = parse_content_digest(&encoded);
        assert_eq!(parsed.ok(), Some(blake3_digest));

        let sha_hex = "a".repeat(ENCRYPTION_KEY_HEX_LEN);
        let sha_parsed = parse_content_digest(&format!("sha256:{sha_hex}"));
        assert!(sha_parsed.is_ok());

        assert!(parse_content_digest("md5:0000").is_err());
        assert!(parse_content_digest("not-a-digest").is_err());
    }

    #[test]
    fn decode_hex_key_rejects_short_and_non_hex() {
        let valid = "11".repeat(ENCRYPTION_KEY_BYTES);
        assert_eq!(
            decode_hex_key_32(format!("{valid}\n").as_bytes()).ok(),
            Some([0x11_u8; ENCRYPTION_KEY_BYTES])
        );
        assert!(decode_hex_key_32(b"abcd").is_err());
        assert!(decode_hex_key_32("zz".repeat(ENCRYPTION_KEY_BYTES).as_bytes()).is_err());
    }
}
