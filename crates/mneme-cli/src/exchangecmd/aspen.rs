//! Aspen-backed distributed exchange transport adapter (`mneme.aspen-exchange-envelope.v1`).
//!
//! Preserves Mneme's Ed25519 peer-key trust, scope allowlists, and
//! deletion-barrier-first import semantics by delegating bundle authoring and
//! admission to `mneme_desktop::notes::exchange::{export, import}` while
//! transporting signed bundles and asset chunks over an Aspen node Unix socket.
//!
//! The same socket also serves the bounded query, curator, and barrier RPC
//! (`mneme.aspen-query-rpc.v1`, see [`rpc`]). Every request but `health` is
//! authorized by [`access`]: each presented authority reference must name a
//! grant bound to the connecting peer's user id, covering the operation and
//! its scopes. Artifacts are named canonically and kind-disjointly
//! ([`manifest`]), a pushed bundle carries a manifest signed with its device's
//! exchange key that binds its bytes to the exported snapshot's scope heads
//! and their place in the workspace history ([`lineage`]), and put, list and
//! get of any artifact are decided by the same eligibility check on its
//! committed record against the currently trusted keys ([`state`]), persisted
//! durably by [`store`]. Once a scope barrier is recorded, a bundle whose head
//! is neither the barrier head nor proven to descend from it, or whose
//! manifest no currently trusted key verifies, is refused on push and
//! withheld on pull, as are the chunks it names, so a stale or divergent peer
//! cannot resurrect forgotten records.

mod access;
mod child;
mod frame;
mod lineage;
mod manifest;
pub(crate) mod rpc;
mod state;
mod store;

use sha2::Digest as _;

pub(crate) const ENVELOPE_SCHEMA: &str = "mneme.aspen-exchange-envelope.v1";
/// The most bytes one frame may span, its terminating newline included.
const MAX_FRAME_BYTES: usize = 24 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
/// Most entries one listing page carries, and most chunks one manifest binds.
const MAX_FILES_PER_SYNC: usize = 4_096;
/// Most entries a pull accepts across all listing pages.
const MAX_LISTED_ENTRIES: usize = 65_536;
const MAX_CURSOR_BYTES: usize = 1_024;
/// How often a push re-exports when the workspace moved during its export.
const EXPORT_ATTEMPTS: usize = 3;
/// Absolute bound on reading one request frame, and on writing its receipt.
const SERVER_FRAME_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);
/// Absolute client bound for one request: it covers the longest relay-side
/// operation deadline plus connecting and both frame transfers.
const CLIENT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(150);
/// Bound on probing whether a relay already listens on a socket at startup.
const PROBE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);
/// How long a connect waits before retrying a full listener backlog.
const CONNECT_RETRY: std::time::Duration = std::time::Duration::from_millis(10);
const EXCHANGE_OPERATIONS: [(&str, &[&str]); 6] = [
    ("health", &[]),
    (
        "put-bundle",
        &[
            "device",
            "relPath",
            "sha256",
            "bytesBase64",
            "manifest",
            "ancestry",
        ],
    ),
    ("put-chunk", &["device", "relPath", "sha256", "bytesBase64"]),
    ("list-bundles", &["device", "after"]),
    ("get-bundle", &["device", "relPath", "sha256"]),
    ("get-chunk", &["device", "relPath", "sha256"]),
];
const EXCHANGE_COMMON_FIELDS: [&str; 3] = ["schema", "op", "authorityRefs"];

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExchangeRequest {
    pub(crate) schema: String,
    pub(crate) op: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) rel_path: Option<String>,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(crate) authority_refs: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bytes_base64: Option<String>,
    /// A pushed bundle's signed manifest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) manifest: Option<manifest::Signed>,
    /// For a pushed bundle: proofs that its lineage descends from barrier
    /// lineages (self-verifying, so unsigned).
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(crate) ancestry: Vec<lineage::Ancestry>,
    /// List only artifacts whose `device/relPath` key sorts after this cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) after: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct BundleEntry {
    pub(crate) device: String,
    pub(crate) rel_path: String,
    pub(crate) sha256: String,
    pub(crate) bytes: u64,
}

#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExchangeResponse {
    pub(crate) schema: String,
    pub(crate) decision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(crate) entries: Vec<BundleEntry>,
    /// For a listing: the cursor of the next page, absent on the last one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) next_after: Option<String>,
    /// For a listing: how many committed artifacts are withheld from this peer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) withheld: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bytes_base64: Option<String>,
}

fn exchange_failure(error: mneme_desktop::notes::exchange::Error) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn message(text: impl Into<String>) -> crate::CliError {
    crate::CliError::Message(text.into())
}

fn staging_directory() -> Result<tempfile::TempDir, crate::CliError> {
    tempfile::tempdir().map_err(|error| message(format!("staging tempdir: {error}")))
}

/// Named inputs for one signed-bundle push over an Aspen Unix socket.
pub(crate) struct PushOptions<'a> {
    pub(crate) config: &'a std::path::Path,
    pub(crate) root: &'a std::path::Path,
    pub(crate) socket: &'a std::path::Path,
    pub(crate) device: &'a str,
    pub(crate) scopes: &'a std::collections::BTreeSet<mneme_core::ScopeId>,
    pub(crate) authority_refs: &'a [String],
}

/// One consistent export: the staged files and the heads of the snapshot
/// they were exported from.
struct FencedExport {
    staging: tempfile::TempDir,
    report: serde_json::Value,
    head: WorkspaceHead,
    heads: Vec<state::ScopeHead>,
}

/// The staged artifacts of one export, by kind.
struct Staged {
    bundle: (String, Vec<u8>),
    chunks: Vec<(String, Vec<u8>)>,
}

/// Export signed Mneme bundles + asset chunks into a staging dir and push them
/// over an Aspen Unix socket: the bundle first, with its signed manifest, then
/// every chunk that manifest names.
pub(crate) fn push(options: PushOptions<'_>) -> Result<serde_json::Value, crate::CliError> {
    validate_segment(options.device, SegmentLabel::DEVICE)?;
    let export = fenced_export(&options)?;
    let secret = read_device_secret(options.config, options.device)?;
    let staged = collect_staged(&export.staging.path().join(options.device))?;
    debug_assert!(staged.chunks.len() <= MAX_FILES_PER_SYNC);
    let ancestry = barrier_ancestry(&options, &export.head)?;
    let signed = manifest_for(&options, &export, &staged)?
        .sign(&secret)
        .map_err(message)?;
    let (bundle_rel, bundle_bytes) = &staged.bundle;
    debug_assert!(bundle_bytes.len() <= MAX_PAYLOAD_BYTES);
    let device_key = iroh::SecretKey::from_bytes(&secret).public();
    verify_coverage(options.device, &device_key, &signed.body, bundle_bytes).map_err(message)?;
    let bundle_sha = sha256_hex(bundle_bytes);
    let mut request = put_request(&options, manifest::Kind::Bundle, bundle_rel, bundle_bytes);
    request.manifest = Some(signed);
    request.ancestry = ancestry;
    let ancestry_proofs = request.ancestry.len();
    send_put(options.socket, &request, &bundle_sha)?;
    let mut bytes_pushed = bundle_bytes.len();
    for (rel, bytes) in &staged.chunks {
        let request = put_request(&options, manifest::Kind::Chunk, rel, bytes);
        send_put(options.socket, &request, &sha256_hex(bytes))?;
        bytes_pushed = bytes_pushed.saturating_add(bytes.len());
    }
    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": options.socket.display().to_string(),
        "device": options.device,
        "bundlesPushed": 1,
        "chunksPushed": staged.chunks.len(),
        "bytesPushed": bytes_pushed,
        "scopeHeads": export.heads,
        "lineageTreeSize": export.head.lineage.leaf_count,
        "ancestryProofs": ancestry_proofs,
        "export": export.report,
    }))
}

/// Proofs that this export's history descends from each barrier the relay
/// holds for the pushed scopes, where the workspace's history does.
///
/// Barriers the pusher may not read, or that carry no lineage, yield no
/// proof; the relay then decides (and refuses unless the head is the barrier
/// head itself).
fn barrier_ancestry(
    options: &PushOptions<'_>,
    head: &WorkspaceHead,
) -> Result<Vec<lineage::Ancestry>, crate::CliError> {
    if options.authority_refs.is_empty() {
        return Ok(Vec::new());
    }
    let workspace = open_workspace(options.root)?;
    let proofs = options
        .scopes
        .iter()
        .filter_map(|scope| {
            let barrier = read_barrier(options.socket, scope.to_string(), options.authority_refs)?;
            let older = barrier.lineage?;
            lineage::Ancestry::between(&workspace, &older, &head.lineage)
                .map(|ancestry| (ancestry.old_leaf_count, ancestry))
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    debug_assert!(proofs.len() <= options.scopes.len());
    debug_assert!(proofs.values().all(|proof| proof.old_leaf_count >= 1));
    Ok(proofs.into_values().collect())
}

/// The relay's barrier for `scope`, when this peer may read it.
fn read_barrier(
    socket: &std::path::Path,
    scope: String,
    authority_refs: &[String],
) -> Option<state::Barrier> {
    let request = rpc::QueryRequest::new("get-barrier", scope, authority_refs);
    let report = rpc::call(socket, &request).ok()?;
    serde_json::from_value::<Option<state::Barrier>>(report.get("result")?.get("barrier")?.clone())
        .ok()
        .flatten()
}

/// Publish `root`'s current head as `scope`'s barrier, with its lineage and,
/// when the relay already records a barrier with a lineage this workspace's
/// history contains, the proof that the new head descends from it.
pub(crate) fn publish_barrier(
    socket: &std::path::Path,
    scope: &str,
    authority_refs: &[String],
    root: &std::path::Path,
) -> Result<serde_json::Value, crate::CliError> {
    let head = workspace_head(root)?;
    let mut request = rpc::QueryRequest::new("put-barrier", scope.to_owned(), authority_refs);
    request.eligibility_generation = Some(head.generation);
    request.head_digest = Some(head.digest.clone());
    if let Some(older) =
        read_barrier(socket, scope.to_owned(), authority_refs).and_then(|barrier| barrier.lineage)
    {
        request.ancestry =
            lineage::Ancestry::between(&open_workspace(root)?, &older, &head.lineage);
    }
    request.lineage = Some(head.lineage);
    rpc::call(socket, &request)
}

/// Export with the workspace head sampled before and after: when both agree,
/// nothing committed or forgot in between, so the export's snapshot is the
/// sampled one and its heads and lineage describe exactly the exported bytes.
fn fenced_export(options: &PushOptions<'_>) -> Result<FencedExport, crate::CliError> {
    let scope_names = options
        .scopes
        .iter()
        .map(|scope| scope.to_string())
        .collect::<Vec<_>>();
    for _ in 0..EXPORT_ATTEMPTS {
        let before = workspace_head(options.root)?;
        let staging = staging_directory()?;
        let report = mneme_desktop::notes::exchange::export(
            options.config,
            options.root,
            staging.path(),
            options.device,
            options.scopes,
        )
        .map_err(exchange_failure)?;
        let after = workspace_head(options.root)?;
        if before == after {
            let heads = scope_names
                .iter()
                .map(|scope| state::ScopeHead {
                    scope: scope.clone(),
                    eligibility_generation: after.generation,
                    head_digest: after.digest.clone(),
                })
                .collect::<Vec<_>>();
            let heads = state::canonical_heads(&heads).map_err(message)?;
            debug_assert_eq!(heads.len(), options.scopes.len());
            debug_assert!(heads.windows(2).all(|pair| pair[0].scope < pair[1].scope));
            return Ok(FencedExport {
                staging,
                report,
                head: after,
                heads,
            });
        }
    }
    Err(message(format!(
        "workspace moved during each of {EXPORT_ATTEMPTS} export attempts; no consistent snapshot to push"
    )))
}

/// A workspace's eligibility generation, head manifest digest, and the
/// history lineage binding them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceHead {
    pub(crate) generation: u64,
    pub(crate) digest: String,
    pub(crate) lineage: lineage::TreeHead,
}

fn open_workspace(root: &std::path::Path) -> Result<mneme_store::Workspace, crate::CliError> {
    mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| message(format!("open workspace: {error}")))
}

/// The workspace's current head and its lineage.
pub(crate) fn workspace_head(root: &std::path::Path) -> Result<WorkspaceHead, crate::CliError> {
    let (generation, digest, lineage) =
        lineage::TreeHead::of_workspace(&open_workspace(root)?).map_err(message)?;
    Ok(WorkspaceHead {
        generation,
        digest,
        lineage,
    })
}

/// The device's 32-byte exchange secret, which the export just used.
fn read_device_secret(config: &std::path::Path, device: &str) -> Result<[u8; 32], crate::CliError> {
    use std::io::Read as _;
    use std::os::unix::fs::PermissionsExt as _;
    let path = config.join("devices").join(format!("{device}.key"));
    let failure = |detail: String| message(format!("device secret {}: {detail}", path.display()));
    let fd = rustix::fs::open(
        &path,
        rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| failure(error.to_string()))?;
    let file = std::fs::File::from(fd);
    let metadata = file
        .metadata()
        .map_err(|error| failure(error.to_string()))?;
    if !metadata.file_type().is_file() || metadata.permissions().mode() & 0o077 != 0 {
        return Err(failure("must be a private regular file".to_owned()));
    }
    debug_assert!(metadata.permissions().mode() & 0o077 == 0);
    let mut bytes = Vec::new();
    file.take(33)
        .read_to_end(&mut bytes)
        .map_err(|error| failure(error.to_string()))?;
    debug_assert!(bytes.len() <= 33);
    bytes
        .try_into()
        .map_err(|_| failure("must hold exactly 32 bytes".to_owned()))
}

/// Read the staged export: exactly one bundle and the chunks beside it.
fn collect_staged(device_dir: &std::path::Path) -> Result<Staged, crate::CliError> {
    let files = collect_relative_files(device_dir)?;
    let mut bundles = Vec::with_capacity(1);
    let mut chunks = Vec::with_capacity(files.len());
    for rel in files {
        let kind = manifest::parse_name(&rel).map_err(message)?.kind();
        let bytes = staged_bytes(device_dir, &rel)?;
        match kind {
            manifest::Kind::Bundle => bundles.push((rel, bytes)),
            manifest::Kind::Chunk => chunks.push((rel, bytes)),
        }
    }
    let bundle = match <[_; 1]>::try_from(bundles) {
        Ok([bundle]) => bundle,
        Err(bundles) => {
            return Err(message(format!(
                "export staged {} bundles; a push carries exactly one",
                bundles.len()
            )));
        }
    };
    if chunks.len() > MAX_FILES_PER_SYNC {
        return Err(message(format!(
            "export staged {} chunks, exceeding limit {MAX_FILES_PER_SYNC}",
            chunks.len()
        )));
    }
    debug_assert!(chunks.len() <= MAX_FILES_PER_SYNC);
    debug_assert!(bundle.1.len() <= MAX_PAYLOAD_BYTES);
    Ok(Staged { bundle, chunks })
}

fn manifest_for(
    options: &PushOptions<'_>,
    export: &FencedExport,
    staged: &Staged,
) -> Result<manifest::Body, crate::CliError> {
    let (rel, bytes) = &staged.bundle;
    let body = manifest::Body {
        schema: manifest::MANIFEST_SCHEMA.to_owned(),
        device: options.device.to_owned(),
        rel_path: rel.clone(),
        sha256: sha256_hex(bytes),
        bytes: byte_length(bytes).map_err(message)?,
        scope_heads: export.heads.clone(),
        lineage: Some(export.head.lineage.clone()),
        chunks: staged
            .chunks
            .iter()
            .map(|(rel, bytes)| {
                Ok(manifest::ChunkEntry {
                    rel_path: rel.clone(),
                    sha256: sha256_hex(bytes),
                    bytes: byte_length(bytes)?,
                })
            })
            .collect::<Result<_, String>>()
            .map_err(message)?,
    };
    body.validate(MAX_FILES_PER_SYNC).map_err(message)?;
    debug_assert!(body.chunks.len() <= MAX_FILES_PER_SYNC);
    debug_assert!(
        body.scope_heads
            .windows(2)
            .all(|pair| pair[0].scope < pair[1].scope)
    );
    Ok(body)
}

fn staged_bytes(device_dir: &std::path::Path, rel: &str) -> Result<Vec<u8>, crate::CliError> {
    let full = device_dir.join(rel);
    let bytes = std::fs::read(&full)
        .map_err(|error| message(format!("read {}: {error}", full.display())))?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(message(format!(
            "staged artifact {rel} exceeds {MAX_PAYLOAD_BYTES} byte limit"
        )));
    }
    Ok(bytes)
}

fn put_request(
    options: &PushOptions<'_>,
    kind: manifest::Kind,
    rel: &str,
    bytes: &[u8],
) -> ExchangeRequest {
    ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: kind.put_operation().to_owned(),
        device: Some(options.device.to_owned()),
        rel_path: Some(rel.to_owned()),
        authority_refs: options.authority_refs.to_vec(),
        sha256: Some(sha256_hex(bytes)),
        bytes_base64: Some(mneme_core::base64::encode(bytes)),
        ..ExchangeRequest::default()
    }
}

fn send_put(
    socket: &std::path::Path,
    request: &ExchangeRequest,
    digest: &str,
) -> Result<(), crate::CliError> {
    let response = send_request(socket, request)?;
    let rel = request.rel_path.as_deref().unwrap_or_default();
    if response.decision != "admitted" {
        return Err(message(format!(
            "aspen refused {} for {rel}: {}",
            request.op,
            response.detail.as_deref().unwrap_or("no detail")
        )));
    }
    if response.sha256.as_deref() != Some(digest) {
        return Err(message(format!("aspen receipt digest mismatch for {rel}")));
    }
    Ok(())
}

struct FetchContext<'a> {
    socket: &'a std::path::Path,
    device: &'a str,
    authority_refs: &'a [String],
    staging: &'a std::path::Path,
}

struct PullTally {
    files: usize,
    bytes: usize,
}

/// Named inputs for one signed-bundle pull over an Aspen Unix socket.
pub(crate) struct PullOptions<'a> {
    pub(crate) config: &'a std::path::Path,
    pub(crate) root: &'a std::path::Path,
    pub(crate) socket: &'a std::path::Path,
    pub(crate) device: &'a str,
    pub(crate) actor: &'a str,
    pub(crate) authority_refs: &'a [String],
}

/// Pull peer signed bundles + asset chunks from an Aspen Unix socket, verify
/// SHA-256 digests and canonical names, and import via Mneme's trusted exchange path.
pub(crate) fn pull(options: PullOptions<'_>) -> Result<serde_json::Value, crate::CliError> {
    validate_segment(options.device, SegmentLabel::DEVICE)?;
    let (entries, withheld) =
        list_peer_entries(options.socket, options.device, options.authority_refs)?;
    debug_assert!(entries.len() <= MAX_LISTED_ENTRIES);
    let staging = staging_directory()?;
    let context = FetchContext {
        socket: options.socket,
        device: options.device,
        authority_refs: options.authority_refs,
        staging: staging.path(),
    };
    let mut tally = PullTally { files: 0, bytes: 0 };
    for entry in &entries {
        fetch_entry(&context, entry, &mut tally)?;
    }
    debug_assert!(tally.files <= entries.len());
    let import_report = mneme_desktop::notes::exchange::import(
        options.config,
        options.root,
        staging.path(),
        options.device,
        options.actor,
    )
    .map_err(exchange_failure)?;
    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": options.socket.display().to_string(),
        "device": options.device,
        "filesFetched": tally.files,
        "bytesFetched": tally.bytes,
        "withheldByRelay": withheld,
        "import": import_report,
    }))
}

fn list_request(device: &str, authority_refs: &[String], after: Option<String>) -> ExchangeRequest {
    ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: "list-bundles".to_owned(),
        device: Some(device.to_owned()),
        authority_refs: authority_refs.to_vec(),
        after,
        ..ExchangeRequest::default()
    }
}

/// Every eligible entry, page by page, refusing a cursor that does not advance.
fn list_peer_entries(
    socket: &std::path::Path,
    device: &str,
    authority_refs: &[String],
) -> Result<(Vec<BundleEntry>, u64), crate::CliError> {
    let mut entries = Vec::new();
    let mut after: Option<String> = None;
    loop {
        let response = send_request(socket, &list_request(device, authority_refs, after.clone()))?;
        if response.decision != "admitted" {
            return Err(message(format!(
                "aspen refused list-bundles: {}",
                response.detail.as_deref().unwrap_or("no detail")
            )));
        }
        if response.entries.len() > MAX_FILES_PER_SYNC {
            return Err(message(format!(
                "aspen listed {} entries in one page, exceeding limit {MAX_FILES_PER_SYNC}",
                response.entries.len()
            )));
        }
        debug_assert!(response.entries.len() <= MAX_FILES_PER_SYNC);
        entries.reserve(response.entries.len());
        entries.extend(response.entries);
        if entries.len() > MAX_LISTED_ENTRIES {
            return Err(message(format!(
                "aspen listed more than {MAX_LISTED_ENTRIES} entries"
            )));
        }
        debug_assert!(entries.len() <= MAX_LISTED_ENTRIES);
        let Some(next) = response.next_after else {
            return Ok((entries, response.withheld.unwrap_or(0)));
        };
        if after.as_ref().is_some_and(|previous| *previous >= next) {
            return Err(message("aspen listing cursor did not advance"));
        }
        after = Some(next);
    }
}

fn fetch_entry(
    context: &FetchContext<'_>,
    entry: &BundleEntry,
    tally: &mut PullTally,
) -> Result<(), crate::CliError> {
    if entry.device == context.device {
        return Ok(());
    }
    validate_segment(&entry.device, SegmentLabel::PEER_DEVICE)?;
    let kind = manifest::parse_name(&entry.rel_path)
        .map_err(message)?
        .kind();
    let request = ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: kind.get_operation().to_owned(),
        device: Some(entry.device.clone()),
        rel_path: Some(entry.rel_path.clone()),
        authority_refs: context.authority_refs.to_vec(),
        sha256: Some(entry.sha256.clone()),
        ..ExchangeRequest::default()
    };
    let response = send_request(context.socket, &request)?;
    let label = format!("{}/{}", entry.device, entry.rel_path);
    if response.decision != "admitted" {
        return Err(message(format!(
            "aspen refused {} for {label}: {}",
            request.op,
            response.detail.as_deref().unwrap_or("no detail")
        )));
    }
    let encoded = response.bytes_base64.as_deref().ok_or_else(|| {
        message(format!(
            "aspen {} response missing bytesBase64 for {label}",
            request.op
        ))
    })?;
    let bytes = mneme_core::base64::decode(encoded)
        .map_err(|detail| message(format!("invalid base64 from aspen: {detail}")))?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(message(format!(
            "fetched artifact {label} exceeds {MAX_PAYLOAD_BYTES} byte limit"
        )));
    }
    debug_assert!(bytes.len() <= MAX_PAYLOAD_BYTES);
    let actual = sha256_hex(&bytes);
    if actual != entry.sha256 {
        return Err(message(format!(
            "digest mismatch fetching {label}: expected {}, got {actual}",
            entry.sha256
        )));
    }
    debug_assert_eq!(actual, entry.sha256);
    let dest = context.staging.join(&entry.device).join(&entry.rel_path);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| message(format!("mkdir {}: {error}", parent.display())))?;
    }
    std::fs::write(&dest, &bytes)
        .map_err(|error| message(format!("write {}: {error}", dest.display())))?;
    tally.files = tally.files.saturating_add(1);
    tally.bytes = tally.bytes.saturating_add(bytes.len());
    Ok(())
}

/// Named inputs for one relay run.
pub(crate) struct ServeOptions<'a> {
    pub(crate) socket: &'a std::path::Path,
    pub(crate) store: &'a std::path::Path,
    /// Stop after this many requests (bounded tests); `None` runs until killed.
    pub(crate) max_requests: Option<usize>,
    /// Workspace answering query RPC; `None` disables recall, Datalog and curation.
    pub(crate) workspace: Option<&'a std::path::Path>,
    /// `ref=…;uid=…;ops=…;scopes=…` grants (see [`access`]).
    pub(crate) grants: &'a [String],
    /// `device=<64 hex>` exchange keys whose bundle manifests this relay verifies.
    pub(crate) trusted_peers: &'a [String],
    /// Admit exchange operations that present no authority reference.
    pub(crate) legacy_exchange: bool,
}

/// One relay's store, workspace, grants and trusted device keys.
struct Relay {
    store: store::Root,
    workspace: Option<std::path::PathBuf>,
    policy: access::Policy,
    trusted: std::collections::BTreeMap<String, iroh::PublicKey>,
    /// The same keys as 64 hex digits, as eligibility compares them.
    trusted_hex: std::collections::BTreeMap<String, String>,
}

impl Relay {
    fn new(options: &ServeOptions<'_>) -> Result<Self, crate::CliError> {
        let policy =
            access::Policy::new(options.grants, options.legacy_exchange).map_err(message)?;
        if policy.has_grants() && !access::PEER_CREDENTIALS_SUPPORTED {
            return Err(message(
                "relay grants bind peers by SO_PEERCRED, which this platform does not provide; refusing to start with grants",
            ));
        }
        let trusted = parse_trusted_peers(options.trusted_peers)?;
        let trusted_hex: std::collections::BTreeMap<String, String> = trusted
            .iter()
            .map(|(device, key)| (device.clone(), manifest::hex(key.as_bytes())))
            .collect();
        debug_assert_eq!(trusted.len(), trusted_hex.len());
        debug_assert!(trusted_hex.values().all(|hex| hex.len() == 64));
        let workspace = options
            .workspace
            .map(|root| canonical_directory(root, "workspace"))
            .transpose()?;
        let store = store::Root::open(options.store).map_err(message)?;
        Ok(Self {
            store,
            workspace,
            policy,
            trusted,
            trusted_hex,
        })
    }

    fn viewer<'a>(&'a self, access: &'a access::Admission) -> state::Viewer<'a> {
        state::Viewer {
            access,
            trusted: &self.trusted_hex,
        }
    }

    fn workspace(&self) -> Result<&std::path::Path, String> {
        self.workspace
            .as_deref()
            .ok_or_else(|| "this relay serves no workspace".to_owned())
    }
}

fn parse_trusted_peers(
    specs: &[String],
) -> Result<std::collections::BTreeMap<String, iroh::PublicKey>, crate::CliError> {
    specs.iter().try_fold(
        std::collections::BTreeMap::<String, iroh::PublicKey>::new(),
        |mut trusted, spec| {
            let (device, key) = spec
                .split_once('=')
                .ok_or_else(|| message(format!("trusted peer {spec:?} must be device=<64 hex>")))?;
            validate_segment(device, SegmentLabel::DEVICE)?;
            let key = manifest::parse_public_key(key)
                .map_err(|detail| message(format!("trusted peer {device}: {detail}")))?;
            if trusted.insert(device.to_owned(), key).is_some() {
                return Err(message(format!(
                    "trusted peer {device} is configured twice"
                )));
            }
            Ok(trusted)
        },
    )
}

fn canonical_directory(
    path: &std::path::Path,
    label: &str,
) -> Result<std::path::PathBuf, crate::CliError> {
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| message(format!("{label} {}: {error}", path.display())))?;
    if !canonical.is_dir() {
        return Err(message(format!(
            "{label} {} is not a directory",
            canonical.display()
        )));
    }
    Ok(canonical)
}

/// Run a bounded local Unix-socket Aspen relay backed by a directory store.
///
/// Serves `max_requests` requests when set (used by bounded tests), or runs
/// indefinitely until terminated when `None`. Requests are served one at a
/// time, so a query or curator run holds the socket until its deadline.
pub(crate) fn serve(options: ServeOptions<'_>) -> Result<serde_json::Value, crate::CliError> {
    // The socket name is claimed first, so two relays racing for one socket
    // serialize here whatever stores they name.
    let (listener, _socket_lock) = bind_listener(options.socket)?;
    let relay = Relay::new(&options)?;
    let handled = accept_requests(&listener, &relay, options.max_requests)?;
    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "querySchema": rpc::QUERY_SCHEMA,
        "socket": options.socket.display().to_string(),
        "store": relay.store.path().display().to_string(),
        "orphansRemoved": relay.store.swept().orphans,
        "workspace": relay.workspace.as_ref().map(|root| root.display().to_string()),
        "access": relay.policy.json(),
        "trustedPeers": relay.trusted.keys().collect::<Vec<_>>(),
        "requestsHandled": handled,
    }))
}

/// Initialize a new relay store (absent or empty) at `path`.
pub(crate) fn init_store(path: &std::path::Path) -> Result<serde_json::Value, crate::CliError> {
    store::Root::initialize(path).map_err(message)?;
    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "store": path.display().to_string(),
        "initialized": true,
    }))
}

/// Bind in a private directory, replacing only a stale socket this user owns.
///
/// Startup is serialized per socket name by an exclusive lock on
/// `<socket>.lock` in the same private directory, held for the relay's
/// lifetime, so probing, removing a stale socket, and binding cannot
/// interleave with another starter's.
fn bind_listener(
    socket: &std::path::Path,
) -> Result<(std::os::unix::net::UnixListener, std::fs::File), crate::CliError> {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _};
    let failure = |detail: String| message(format!("socket {}: {detail}", socket.display()));
    let parent = socket
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    debug_assert!(!parent.as_os_str().is_empty());
    if !parent.exists() {
        std::fs::create_dir_all(parent)
            .and_then(|()| std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700)))
            .map_err(|error| failure(format!("create directory: {error}")))?;
    }
    let me = rustix::process::getuid().as_raw();
    let directory = std::fs::symlink_metadata(parent)
        .map_err(|error| failure(format!("inspect directory: {error}")))?;
    if !directory.file_type().is_dir() || directory.uid() != me || directory.mode() & 0o022 != 0 {
        return Err(failure(
            "its directory must be a real directory owned by the relay user and not group- or world-writable".to_owned(),
        ));
    }
    debug_assert!(directory.file_type().is_dir());
    let lock = lock_socket_name(socket).map_err(failure)?;
    match std::fs::symlink_metadata(socket) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(failure(format!("inspect: {error}"))),
        Ok(existing) => {
            if !existing.file_type().is_socket() {
                return Err(failure(
                    "exists and is not a socket; refusing to remove it".to_owned(),
                ));
            }
            if existing.uid() != me {
                return Err(failure("is a socket owned by another user".to_owned()));
            }
            match connect_within(socket, PROBE_DEADLINE) {
                Ok(_) => return Err(failure("a live relay is already listening".to_owned())),
                Err(ConnectFailure::Refused) => {
                    std::fs::remove_file(socket)
                        .map_err(|error| failure(format!("remove stale socket: {error}")))?;
                }
                Err(ConnectFailure::TimedOut) => {
                    return Err(failure(
                        "a live relay is already listening (its backlog is full)".to_owned(),
                    ));
                }
                Err(ConnectFailure::Other(detail)) => {
                    return Err(failure(format!("probe existing socket: {detail}")));
                }
            }
        }
    }
    let listener = std::os::unix::net::UnixListener::bind(socket)
        .map_err(|error| failure(format!("bind: {error}")))?;
    Ok((listener, lock))
}

/// Take the exclusive startup lock for `socket`'s name.
fn lock_socket_name(socket: &std::path::Path) -> Result<std::fs::File, String> {
    let mut name = socket.as_os_str().to_owned();
    name.push(".lock");
    let fd = rustix::fs::open(
        std::path::Path::new(&name),
        rustix::fs::OFlags::RDWR
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .map_err(|error| format!("open startup lock: {error}"))?;
    let file = std::fs::File::from(fd);
    let is_file = file
        .metadata()
        .map_err(|error| format!("inspect startup lock: {error}"))?
        .file_type()
        .is_file();
    if !is_file {
        return Err("its startup lock is not a regular file".to_owned());
    }
    debug_assert!(is_file);
    debug_assert_ne!(std::path::Path::new(&name), socket);
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => {
            Err("a live relay already holds this socket name".to_owned())
        }
        Err(std::fs::TryLockError::Error(error)) => Err(format!("lock startup lock: {error}")),
    }
}

/// Why a bounded connect produced no stream.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum ConnectFailure {
    /// Nobody listens on the socket.
    Refused,
    /// The deadline passed while the listener's backlog stayed full.
    TimedOut,
    Other(String),
}

impl std::fmt::Display for ConnectFailure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused => formatter.write_str("connection refused"),
            Self::TimedOut => formatter.write_str("connect deadline expired"),
            Self::Other(detail) => formatter.write_str(detail),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn socket_flags() -> rustix::net::SocketFlags {
    rustix::net::SocketFlags::CLOEXEC
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn socket_flags() -> rustix::net::SocketFlags {
    rustix::net::SocketFlags::empty()
}

/// Connect to `socket` before `deadline`, never blocking past it: the socket
/// is non-blocking while connecting, and a full listener backlog is retried
/// until the deadline rather than waited on indefinitely.
fn connect_before(
    socket: &std::path::Path,
    deadline: std::time::Instant,
) -> Result<std::os::unix::net::UnixStream, ConnectFailure> {
    use std::os::unix::io::AsRawFd as _;
    debug_assert!(CONNECT_RETRY > std::time::Duration::ZERO);
    let other = |error: &dyn std::fmt::Display| ConnectFailure::Other(error.to_string());
    let address = rustix::net::SocketAddrUnix::new(socket).map_err(|error| other(&error))?;
    let fd = rustix::net::socket_with(
        rustix::net::AddressFamily::UNIX,
        rustix::net::SocketType::STREAM,
        socket_flags(),
        None,
    )
    .map_err(|error| other(&error))?;
    let stream = std::os::unix::net::UnixStream::from(fd);
    debug_assert!(stream.as_raw_fd() >= 0);
    stream
        .set_nonblocking(true)
        .map_err(|error| other(&error))?;
    loop {
        match rustix::net::connect(&stream, &address) {
            Ok(()) | Err(rustix::io::Errno::ISCONN) => break,
            Err(rustix::io::Errno::CONNREFUSED | rustix::io::Errno::NOENT) => {
                return Err(ConnectFailure::Refused);
            }
            Err(
                rustix::io::Errno::AGAIN
                | rustix::io::Errno::INPROGRESS
                | rustix::io::Errno::ALREADY
                | rustix::io::Errno::INTR,
            ) => {
                let left = deadline.saturating_duration_since(crate::clock::monotonic_now());
                if left.is_zero() {
                    return Err(ConnectFailure::TimedOut);
                }
                std::thread::sleep(left.min(CONNECT_RETRY));
            }
            Err(error) => return Err(other(&error)),
        }
    }
    stream
        .set_nonblocking(false)
        .map_err(|error| other(&error))?;
    Ok(stream)
}

fn connect_within(
    socket: &std::path::Path,
    span: std::time::Duration,
) -> Result<std::os::unix::net::UnixStream, ConnectFailure> {
    let deadline = deadline_after(span)
        .ok_or_else(|| ConnectFailure::Other("deadline overflows".to_owned()))?;
    connect_before(socket, deadline)
}

fn accept_requests(
    listener: &std::os::unix::net::UnixListener,
    relay: &Relay,
    max_requests: Option<usize>,
) -> Result<usize, crate::CliError> {
    let mut handled = 0_usize;
    for stream_result in listener.incoming() {
        let stream = stream_result.map_err(|error| message(format!("accept error: {error}")))?;
        handle_connection(stream, relay);
        handled = handled.saturating_add(1);
        if let Some(limit) = max_requests
            && handled >= limit
        {
            break;
        }
    }
    Ok(handled)
}

/// A receipt in whichever schema the request spoke.
#[cfg_attr(dylint_lib = "octet", octet::sealed_enum)]
enum RelayResponse {
    Exchange(ExchangeResponse),
    Query(rpc::QueryResponse),
}

impl RelayResponse {
    fn encode(&self) -> Result<String, serde_json::Error> {
        match self {
            Self::Exchange(response) => serde_json::to_string(response),
            Self::Query(response) => serde_json::to_string(response),
        }
    }
}

fn deadline_after(span: std::time::Duration) -> Option<std::time::Instant> {
    crate::clock::monotonic_now().checked_add(span)
}

fn handle_connection(mut stream: std::os::unix::net::UnixStream, relay: &Relay) {
    let peer = access::peer_uid(&stream);
    let Some(read_deadline) = deadline_after(SERVER_FRAME_DEADLINE) else {
        return;
    };
    let response = match frame::read(&mut stream, read_deadline, MAX_FRAME_BYTES) {
        Ok(text) => respond(&text, relay, peer),
        Err(frame::Fault::Closed) => return,
        Err(error) => RelayResponse::Exchange(refused(error.to_string())),
    };
    write_receipt(&mut stream, &response);
}

/// Write one response frame, logging the reason when it cannot be written.
fn write_receipt(stream: &mut std::os::unix::net::UnixStream, response: &RelayResponse) {
    let Ok(encoded) = response.encode() else {
        eprintln!("aspen relay: encode response failed");
        return;
    };
    let Some(write_deadline) = deadline_after(SERVER_FRAME_DEADLINE) else {
        return;
    };
    if let Err(error) = frame::write(stream, write_deadline, &encoded, MAX_FRAME_BYTES) {
        eprintln!("aspen relay: response write failed: {error}");
    }
}

#[derive(serde::Deserialize)]
struct SchemaProbe {
    schema: Option<String>,
}

/// Route one frame by its declared schema; anything else is an exchange request.
fn respond(text: &str, relay: &Relay, peer: Option<u32>) -> RelayResponse {
    let keys = match frame::keys(text) {
        Ok(keys) => keys,
        Err(detail) => {
            return RelayResponse::Exchange(refused(format!("malformed request JSON: {detail}")));
        }
    };
    let schema = serde_json::from_str::<SchemaProbe>(text)
        .ok()
        .and_then(|probe| probe.schema);
    if schema.as_deref() == Some(rpc::QUERY_SCHEMA) {
        return RelayResponse::Query(rpc::handle(relay, peer, text, &keys));
    }
    RelayResponse::Exchange(match serde_json::from_str::<ExchangeRequest>(text) {
        Ok(request) => process_request(&request, &keys, relay, peer),
        Err(error) => refused(format!("malformed request JSON: {error}")),
    })
}

fn process_request(
    req: &ExchangeRequest,
    keys: &std::collections::BTreeSet<String>,
    relay: &Relay,
    peer: Option<u32>,
) -> ExchangeResponse {
    match admit_exchange(req, keys, relay, peer) {
        Ok(response) => response,
        Err(detail) => refused(detail),
    }
}

fn admit_exchange(
    req: &ExchangeRequest,
    keys: &std::collections::BTreeSet<String>,
    relay: &Relay,
    peer: Option<u32>,
) -> Result<ExchangeResponse, String> {
    if req.schema != ENVELOPE_SCHEMA {
        return Err(format!("unsupported schema {:?}", req.schema));
    }
    let (operation, fields) = EXCHANGE_OPERATIONS
        .iter()
        .find(|(operation, _)| *operation == req.op)
        .ok_or_else(|| format!("unknown operation {:?}", req.op))?;
    debug_assert_eq!(*operation, req.op.as_str());
    debug_assert!(
        fields
            .iter()
            .all(|field| !EXCHANGE_COMMON_FIELDS.contains(field))
    );
    if let Some(field) = keys.iter().find(|key| {
        !EXCHANGE_COMMON_FIELDS.contains(&key.as_str()) && !fields.contains(&key.as_str())
    }) {
        return Err(format!("field {field:?} is not accepted by {}", req.op));
    }
    if req.op == "health" {
        return Ok(admitted(None, None));
    }
    let access = relay.policy.authorize(peer, &req.authority_refs, &req.op)?;
    match req.op.as_str() {
        "put-bundle" => put_bundle(req, relay, &access),
        "put-chunk" => put_chunk(req, relay, &access),
        "list-bundles" => list(req, relay, &access),
        _ => get(req, relay, &access),
    }
}

/// The device and canonical artifact name a put or get addresses.
fn addressed(req: &ExchangeRequest) -> Result<(&str, &str, manifest::Name), String> {
    let device = req
        .device
        .as_deref()
        .ok_or_else(|| "missing device".to_owned())?;
    let rel_path = req
        .rel_path
        .as_deref()
        .ok_or_else(|| "missing relPath".to_owned())?;
    validate_segment(device, SegmentLabel::DEVICE).map_err(|error| error.to_string())?;
    let name = manifest::name_for(manifest::Operation(&req.op), rel_path)?;
    Ok((device, rel_path, name))
}

/// The pushed bytes, verified against the request's digest.
fn payload(req: &ExchangeRequest) -> Result<(Vec<u8>, String), String> {
    let expected = req
        .sha256
        .as_deref()
        .ok_or_else(|| "missing sha256".to_owned())?;
    let encoded = req
        .bytes_base64
        .as_deref()
        .ok_or_else(|| "missing bytesBase64".to_owned())?;
    let bytes = mneme_core::base64::decode(encoded)
        .map_err(|detail| format!("invalid base64: {detail}"))?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(format!("payload exceeds {MAX_PAYLOAD_BYTES} bytes"));
    }
    debug_assert!(bytes.len() <= MAX_PAYLOAD_BYTES);
    let actual = sha256_hex(&bytes);
    if actual != expected {
        return Err(format!(
            "sha256 mismatch: expected {expected}, got {actual}"
        ));
    }
    debug_assert_eq!(actual, expected);
    Ok((bytes, actual))
}

fn byte_length(bytes: &[u8]) -> Result<u64, String> {
    u64::try_from(bytes.len()).map_err(|error| format!("artifact length: {error}"))
}

/// Admit a bundle: its manifest must describe exactly these bytes, its scopes
/// must be granted, it must be verified for scoped access, and its head must
/// be each barrier's head or a proven descendant. The prospective state is
/// validated and encoded first, so a refused put writes nothing; only then
/// are the bytes staged, before the manifest that names them is committed.
fn put_bundle(
    req: &ExchangeRequest,
    relay: &Relay,
    access: &access::Admission,
) -> Result<ExchangeResponse, String> {
    let (device, rel_path, _) = addressed(req)?;
    let (bytes, actual) = payload(req)?;
    if manifest::bundle_name(&bytes) != rel_path {
        return Err(format!(
            "bundle name {rel_path:?} is not the digest of its bytes"
        ));
    }
    let signed = req
        .manifest
        .as_ref()
        .ok_or_else(|| "put-bundle needs a signed manifest".to_owned())?;
    let body = &signed.body;
    body.validate(MAX_FILES_PER_SYNC)?;
    debug_assert!(body.chunks.len() <= MAX_FILES_PER_SYNC);
    debug_assert!(!body.scope_heads.is_empty());
    let is_named = body.device == device && body.rel_path == rel_path;
    let is_digest_equal = is_named && body.sha256 == actual;
    let is_described = is_digest_equal && body.bytes == byte_length(&bytes)?;
    if !is_described {
        return Err("manifest does not describe this bundle".to_owned());
    }
    let verified_key = match relay.trusted.get(device) {
        Some(key) => {
            signed.verify(key)?;
            verify_coverage(device, key, body, &bytes)?;
            Some(manifest::hex(key.as_bytes()))
        }
        None => None,
    };
    let ancestry = canonical_ancestry(&req.ancestry)?;
    let mut stored = state::StoredBundle {
        device: device.to_owned(),
        rel_path: rel_path.to_owned(),
        sha256: actual.clone(),
        bytes: body.bytes,
        scope_heads: body.scope_heads.clone(),
        chunks: body.chunks.clone(),
        lineage: body.lineage.clone(),
        ancestry,
        verified_key,
    };
    let mut relay_state = relay.store.load_state()?;
    relay_state.carry_verification(&mut stored);
    relay_state.bundle_eligible(&stored, &relay.viewer(access))?;
    relay_state.record_bundle(stored)?;
    let encoded = relay_state.encode(state::MAX_STATE_BYTES)?;
    relay.store.put_object(&actual, &bytes)?;
    relay.store.save_encoded(&encoded)?;
    Ok(admitted(Some(actual), None))
}

/// Shape-check and deduplicate a push's ancestry proofs (one per old tree
/// size, at most [`state::MAX_SCOPE_HEADS`]); each is verified when used.
fn canonical_ancestry(proofs: &[lineage::Ancestry]) -> Result<Vec<lineage::Ancestry>, String> {
    if proofs.len() > state::MAX_SCOPE_HEADS {
        return Err(format!(
            "push carries {} ancestry proofs, exceeding limit {}",
            proofs.len(),
            state::MAX_SCOPE_HEADS
        ));
    }
    debug_assert!(proofs.len() <= state::MAX_SCOPE_HEADS);
    let mut unique = std::collections::BTreeMap::new();
    for proof in proofs {
        proof.validate()?;
        if unique.insert(proof.old_leaf_count, proof.clone()).is_some() {
            return Err(format!(
                "push carries two ancestry proofs from tree size {}",
                proof.old_leaf_count
            ));
        }
    }
    debug_assert_eq!(unique.len(), proofs.len());
    Ok(unique.into_values().collect())
}

/// Authenticate the bundle with the device key against exactly the declared
/// scopes, verify that the bundle's signed [`mneme_memory::exchange::WorkspaceHeadCommitment`]
/// cryptographically binds its records and suppressions to the manifest's
/// declared head and history lineage, and require every manifest chunk to be
/// a chunk of one of its assets.
fn verify_coverage(
    device: &str,
    key: &iroh::PublicKey,
    body: &manifest::Body,
    bytes: &[u8],
) -> Result<(), String> {
    let scopes = body
        .scope_heads
        .iter()
        .map(|head| crate::parse_scope_id(&head.scope).map_err(|error| error.to_string()))
        .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
    debug_assert!(!body.scope_heads.is_empty());
    debug_assert!(scopes.len() <= body.scope_heads.len());
    let policy = mneme_memory::exchange::Policy::new([mneme_memory::exchange::Peer {
        issuer: device.to_owned(),
        public_key: *key.as_bytes(),
        scopes,
    }])
    .map_err(|error| format!("trusted key for {device}: {error}"))?;
    let bundle = mneme_memory::exchange::authenticate_json(bytes, &policy).map_err(|error| {
        format!("bundle is not covered by its manifest's device key and declared scopes: {error}")
    })?;
    verify_bundle_head_commitment(&bundle, body)?;
    for chunk in &body.chunks {
        let manifest::Name::Chunk { asset, index } = manifest::parse_name(&chunk.rel_path)? else {
            return Err(format!(
                "manifest chunk {:?} is not a chunk",
                chunk.rel_path
            ));
        };
        let is_named = bundle.assets().iter().any(|candidate| {
            candidate.digest().to_hex() == asset && index < candidate.chunk_count()
        });
        if !is_named {
            return Err(format!(
                "manifest chunk {:?} is not a chunk of any asset the bundle signs",
                chunk.rel_path
            ));
        }
    }
    Ok(())
}

/// Verify that `bundle`'s signed workspace head commitment binds it to every
/// declared scope head in `body` (and to `body.lineage` with a verified tip
/// inclusion proof when lineage is present).
fn verify_bundle_head_commitment(
    bundle: &mneme_memory::exchange::AuthenticatedBundle,
    body: &manifest::Body,
) -> Result<(), String> {
    let actual = bundle
        .head()
        .ok_or_else(|| "bundle carries no workspace head commitment".to_owned())?;
    let algorithm = actual.manifest_digest.algorithm();
    if let Some(lineage) = &body.lineage {
        for head in &body.scope_heads {
            let (expected, proof) = lineage.head_commitment_and_proof(
                head.eligibility_generation,
                &head.head_digest,
                algorithm,
            )?;
            mneme_memory::exchange::verify_bundle_head_with_proof(
                bundle,
                &expected,
                lineage.tip_generation,
                &proof,
            )
            .map_err(|error| {
                format!(
                    "bundle workspace head commitment for {} does not match manifest lineage: {error}",
                    head.scope
                )
            })?;
        }
        return Ok(());
    }
    for head in &body.scope_heads {
        let expected = mneme_memory::exchange::WorkspaceHeadCommitment {
            workspace_revision: actual.workspace_revision,
            sequence: actual.sequence,
            manifest_digest: lineage::manifest_digest_from_hex(&head.head_digest, algorithm)?,
            history_tree_root: actual.history_tree_root,
            eligibility_generation: head.eligibility_generation,
        };
        mneme_memory::exchange::verify_bundle_head_binding(bundle, &expected).map_err(|error| {
            format!(
                "bundle workspace head commitment for {} does not match manifest head: {error}",
                head.scope
            )
        })?;
    }
    Ok(())
}

/// Admit a chunk only while an eligible bundle of its device names it; as
/// for bundles, nothing is written unless the commit can succeed.
fn put_chunk(
    req: &ExchangeRequest,
    relay: &Relay,
    access: &access::Admission,
) -> Result<ExchangeResponse, String> {
    let (device, rel_path, _) = addressed(req)?;
    let (bytes, actual) = payload(req)?;
    let chunk = state::StoredChunk {
        device: device.to_owned(),
        rel_path: rel_path.to_owned(),
        sha256: actual.clone(),
        bytes: byte_length(&bytes)?,
    };
    let mut relay_state = relay.store.load_state()?;
    relay_state.chunk_eligible(&chunk, &relay.viewer(access))?;
    relay_state.record_chunk(chunk)?;
    let encoded = relay_state.encode(state::MAX_STATE_BYTES)?;
    relay.store.put_object(&actual, &bytes)?;
    relay.store.save_encoded(&encoded)?;
    Ok(admitted(Some(actual), None))
}

/// One page of the artifacts eligible for this peer, in key order.
fn list(
    req: &ExchangeRequest,
    relay: &Relay,
    access: &access::Admission,
) -> Result<ExchangeResponse, String> {
    if let Some(device) = req.device.as_deref() {
        validate_segment(device, SegmentLabel::DEVICE).map_err(|error| error.to_string())?;
    }
    let after = req.after.as_deref();
    if after.is_some_and(|cursor| cursor.len() > MAX_CURSOR_BYTES) {
        return Err(format!("cursor exceeds {MAX_CURSOR_BYTES} bytes"));
    }
    debug_assert!(after.is_none_or(|cursor| cursor.len() <= MAX_CURSOR_BYTES));
    let relay_state = relay.store.load_state()?;
    let (eligible, withheld) = relay_state.eligible_artifacts(&relay.viewer(access));
    let mut candidates = eligible
        .iter()
        .filter(|(key, _)| after.is_none_or(|cursor| *key > cursor));
    let entries = candidates
        .by_ref()
        .take(MAX_FILES_PER_SYNC)
        .map(|(key, artifact)| {
            let (device, rel_path) = key
                .split_once('/')
                .ok_or_else(|| format!("relay state key {key:?} is malformed"))?;
            Ok(BundleEntry {
                device: device.to_owned(),
                rel_path: rel_path.to_owned(),
                sha256: artifact.sha256().to_owned(),
                bytes: artifact.bytes(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let is_truncated = candidates.next().is_some();
    debug_assert!(entries.len() <= MAX_FILES_PER_SYNC);
    let next_after = if is_truncated {
        entries.last().map(|entry: &BundleEntry| {
            state::ArtifactName {
                device: &entry.device,
                rel_path: &entry.rel_path,
            }
            .key()
        })
    } else {
        None
    };
    let mut response = admitted(None, None);
    response.entries = entries;
    response.next_after = next_after;
    response.withheld = Some(withheld);
    if withheld > 0 {
        response.detail = Some(format!(
            "withheld {withheld} artifact(s): not the barrier head nor a proven descendant of it, not verified by a currently trusted key, or named only by such a bundle"
        ));
    }
    Ok(response)
}

/// Serve committed bytes, deciding eligibility exactly as put and list do.
fn get(
    req: &ExchangeRequest,
    relay: &Relay,
    access: &access::Admission,
) -> Result<ExchangeResponse, String> {
    let (device, rel_path, name) = addressed(req)?;
    let relay_state = relay.store.load_state()?;
    let key = state::ArtifactName { device, rel_path }.key();
    debug_assert!(key.contains('/'));
    let artifact = relay_state
        .artifact(&key)
        .ok_or_else(|| format!("artifact {key} is not committed"))?;
    let stored_kind = match artifact {
        state::Stored::Bundle(_) => manifest::Kind::Bundle,
        state::Stored::Chunk(_) => manifest::Kind::Chunk,
    };
    if stored_kind != name.kind() {
        return Err(format!("{} cannot address the {key} artifact", req.op));
    }
    relay_state.eligible(&artifact, &relay.viewer(access))?;
    if let Some(expected) = req.sha256.as_deref()
        && expected != artifact.sha256()
    {
        return Err(format!(
            "digest mismatch: expected {expected}, got {}",
            artifact.sha256()
        ));
    }
    let bytes = relay
        .store
        .read_object(artifact.sha256(), MAX_PAYLOAD_BYTES)?;
    debug_assert!(bytes.len() <= MAX_PAYLOAD_BYTES);
    Ok(admitted(
        Some(artifact.sha256().to_owned()),
        Some(mneme_core::base64::encode(&bytes)),
    ))
}

fn send_request(
    socket: &std::path::Path,
    req: &ExchangeRequest,
) -> Result<ExchangeResponse, crate::CliError> {
    let response: ExchangeResponse = exchange_line(socket, req)?;
    if response.schema != ENVELOPE_SCHEMA {
        return Err(message(format!(
            "unexpected aspen response schema {:?}",
            response.schema
        )));
    }
    Ok(response)
}

/// Send one request frame and decode its one-frame receipt, all before one
/// absolute deadline.
fn exchange_line<Request: serde::Serialize, Response: serde::de::DeserializeOwned>(
    socket: &std::path::Path,
    req: &Request,
) -> Result<Response, crate::CliError> {
    let deadline =
        deadline_after(CLIENT_DEADLINE).ok_or_else(|| message("client deadline overflows"))?;
    let mut stream = connect_before(socket, deadline).map_err(|error| {
        message(format!(
            "connect aspen socket {}: {error}",
            socket.display()
        ))
    })?;
    let encoded =
        serde_json::to_string(req).map_err(|error| message(format!("encode request: {error}")))?;
    frame::write(&mut stream, deadline, &encoded, MAX_FRAME_BYTES)
        .map_err(|error| message(format!("write aspen socket: {error}")))?;
    let text = frame::read(&mut stream, deadline, MAX_FRAME_BYTES)
        .map_err(|error| message(format!("read aspen socket: {error}")))?;
    frame::keys(&text).map_err(|detail| message(format!("decode aspen response: {detail}")))?;
    serde_json::from_str(&text).map_err(|error| message(format!("decode aspen response: {error}")))
}

fn admitted(sha256: Option<String>, bytes_base64: Option<String>) -> ExchangeResponse {
    ExchangeResponse {
        schema: ENVELOPE_SCHEMA.to_owned(),
        decision: "admitted".to_owned(),
        sha256,
        bytes_base64,
        ..ExchangeResponse::default()
    }
}

fn refused(detail: String) -> ExchangeResponse {
    ExchangeResponse {
        schema: ENVELOPE_SCHEMA.to_owned(),
        decision: "refused".to_owned(),
        detail: Some(detail),
        ..ExchangeResponse::default()
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    manifest::hex(&sha2::Sha256::digest(bytes))
}

/// The diagnostic label attached to one kind of validated path segment.
#[derive(Clone, Copy)]
struct SegmentLabel(&'static str);

impl SegmentLabel {
    const DEVICE: Self = Self("device");
    const PEER_DEVICE: Self = Self("peer device");

    fn text(self) -> &'static str {
        self.0
    }
}

/// A device identifier: 1–128 of `[A-Za-z0-9._-]`, not starting with `.`.
fn validate_segment(seg: &str, label: SegmentLabel) -> Result<(), crate::CliError> {
    let is_valid = !seg.is_empty()
        && seg.len() <= 128
        && !seg.starts_with('.')
        && seg
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if !is_valid {
        return Err(message(format!(
            "invalid {} identifier {seg:?}",
            label.text()
        )));
    }
    Ok(())
}

/// Every regular file below `root`, as sorted `/`-joined relative names.
fn collect_relative_files(root: &std::path::Path) -> Result<Vec<String>, crate::CliError> {
    let mut results = Vec::new();
    if !root.exists() {
        return Ok(results);
    }
    let mut stack: Vec<(std::path::PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let mut entries = std::fs::read_dir(&dir)
            .map_err(|error| message(format!("read {}: {error}", dir.display())))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| message(format!("read {}: {error}", dir.display())))?;
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| message("non-utf8 filename in exchange directory"))?;
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let kind = entry
                .file_type()
                .map_err(|error| message(format!("file type for {rel}: {error}")))?;
            if kind.is_dir() {
                stack.push((entry.path(), rel));
            } else if kind.is_file() {
                if results.len() >= MAX_FILES_PER_SYNC.saturating_add(1) {
                    return Err(message(format!(
                        "exchange tree exceeds {MAX_FILES_PER_SYNC} files"
                    )));
                }
                results.push(rel);
            } else {
                return Err(message(format!("{rel} is neither a file nor a directory")));
            }
        }
    }
    debug_assert!(results.len() <= MAX_FILES_PER_SYNC.saturating_add(1));
    results.sort();
    debug_assert!(results.windows(2).all(|pair| pair[0] <= pair[1]));
    Ok(results)
}
