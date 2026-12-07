//! Aspen-backed distributed exchange transport adapter (`mneme.aspen-exchange-envelope.v1`).
//!
//! Preserves Mneme's Ed25519 peer-key trust, scope allowlists, and
//! deletion-barrier-first import semantics by delegating bundle authoring and
//! admission to `mneme_desktop::notes::exchange::{export, import}` while
//! transporting signed bundles and asset chunks over an Aspen node Unix socket.
//!
//! The same socket also serves the bounded query, curator, and barrier RPC
//! (`mneme.aspen-query-rpc.v1`, see [`rpc`]). A relay configured with an
//! authority allowlist refuses every request, of either schema, that does not
//! carry only allowlisted `authorityRefs`; and once a scope barrier is
//! recorded (see [`state`]) a bundle below it is refused on push and withheld
//! on pull, so a stale peer cannot resurrect forgotten records.

mod child;
pub(crate) mod rpc;
mod state;

use sha2::Digest as _;
use std::io::{BufRead as _, Read as _, Write as _};

pub(crate) const ENVELOPE_SCHEMA: &str = "mneme.aspen-exchange-envelope.v1";
const MAX_FRAME_BYTES: u64 = 24 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
const MAX_FILES_PER_SYNC: usize = 4_096;
const MAX_AUTHORITY_REFS: usize = 32;
const MAX_AUTHORITY_REF_BYTES: usize = 256;
/// Server-side socket read/write bound for one request frame.
const SERVER_IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// Client-side bound; it covers the longest relay-side operation deadline.
const CLIENT_IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(150);
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

#[derive(Debug, serde::Serialize, serde::Deserialize)]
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
    /// The `(scope, eligibility_generation, head_digest)` state a pushed
    /// bundle was exported from; required once the relay records a barrier.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(crate) scope_heads: Vec<state::ScopeHead>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BundleEntry {
    pub(crate) device: String,
    pub(crate) rel_path: String,
    pub(crate) sha256: String,
    pub(crate) bytes: usize,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExchangeResponse {
    pub(crate) schema: String,
    pub(crate) decision: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub(crate) entries: Vec<BundleEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bytes_base64: Option<String>,
}

fn exchange_failure(error: mneme_desktop::notes::exchange::Error) -> crate::CliError {
    crate::CliError::Message(error.to_string())
}

fn staging_directory() -> Result<tempfile::TempDir, crate::CliError> {
    tempfile::tempdir()
        .map_err(|error| crate::CliError::Message(format!("staging tempdir: {error}")))
}

struct PushContext<'a> {
    socket: &'a std::path::Path,
    device: &'a str,
    device_dir: &'a std::path::Path,
    authority_refs: &'a [String],
    scope_heads: &'a [state::ScopeHead],
}

struct PushTally {
    bundles: usize,
    chunks: usize,
    bytes: usize,
}

impl PushTally {
    const fn empty() -> Self {
        Self {
            bundles: 0,
            chunks: 0,
            bytes: 0,
        }
    }

    fn record(&mut self, bytes: usize, is_chunk: bool) {
        self.bytes = self.bytes.saturating_add(bytes);
        if is_chunk {
            self.chunks = self.chunks.saturating_add(1);
        } else {
            self.bundles = self.bundles.saturating_add(1);
        }
    }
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

/// Export signed Mneme bundles + asset chunks into a staging dir and push them
/// over an Aspen Unix socket with SHA-256 verification.
pub(crate) fn push(options: PushOptions<'_>) -> Result<serde_json::Value, crate::CliError> {
    validate_segment(options.device, SegmentLabel::DEVICE)?;
    let scope_heads = declared_heads(options.root, options.scopes)?;
    let (staging, export_report) =
        stage_export(options.config, options.root, options.device, options.scopes)?;
    let device_dir = staging.path().join(options.device);
    let context = PushContext {
        socket: options.socket,
        device: options.device,
        device_dir: &device_dir,
        authority_refs: options.authority_refs,
        scope_heads: &scope_heads,
    };
    let tally = push_staged(&context)?;
    Ok(push_report(
        options.socket,
        options.device,
        tally,
        export_report,
        &scope_heads,
    ))
}

/// The workspace's eligibility generation and head manifest digest.
pub(crate) fn workspace_head(root: &std::path::Path) -> Result<(u64, String), crate::CliError> {
    let workspace = mneme_store::Workspace::open_read_only(root, crate::workspace_config())
        .map_err(|error| crate::CliError::Message(format!("open workspace: {error}")))?;
    let generation = workspace
        .eligibility_generation()
        .map_err(|error| crate::CliError::Message(format!("eligibility generation: {error}")))?;
    let digest = workspace
        .head_revision_digest()
        .map_err(|error| crate::CliError::Message(format!("head revision digest: {error}")))?;
    Ok((generation, digest.to_hex()))
}

/// One declared head per pushed scope, all at the workspace's current state.
fn declared_heads(
    root: &std::path::Path,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<Vec<state::ScopeHead>, crate::CliError> {
    let (generation, digest) = workspace_head(root)?;
    let heads = scopes
        .iter()
        .map(|scope| state::ScopeHead {
            scope: scope.to_string(),
            eligibility_generation: generation,
            head_digest: digest.clone(),
        })
        .collect::<Vec<_>>();
    state::canonical_heads(&heads).map_err(crate::CliError::Message)
}

fn stage_export(
    config: &std::path::Path,
    root: &std::path::Path,
    device: &str,
    scopes: &std::collections::BTreeSet<mneme_core::ScopeId>,
) -> Result<(tempfile::TempDir, serde_json::Value), crate::CliError> {
    let staging = staging_directory()?;
    let report =
        mneme_desktop::notes::exchange::export(config, root, staging.path(), device, scopes)
            .map_err(exchange_failure)?;
    Ok((staging, report))
}

fn push_staged(context: &PushContext<'_>) -> Result<PushTally, crate::CliError> {
    let mut tally = PushTally::empty();
    for rel in collect_relative_files(context.device_dir)? {
        push_one(context, &rel, &mut tally)?;
    }
    Ok(tally)
}

fn push_one(
    context: &PushContext<'_>,
    rel: &str,
    tally: &mut PushTally,
) -> Result<(), crate::CliError> {
    let bytes = staged_bytes(context.device_dir, rel)?;
    let digest = sha256_hex(&bytes);
    let is_chunk = rel.starts_with("assets/");
    send_put(
        context,
        std::path::Path::new(rel),
        &bytes,
        &digest,
        is_chunk,
    )?;
    tally.record(bytes.len(), is_chunk);
    Ok(())
}

fn staged_bytes(device_dir: &std::path::Path, rel: &str) -> Result<Vec<u8>, crate::CliError> {
    let full = device_dir.join(rel);
    let bytes = std::fs::read(&full)
        .map_err(|error| crate::CliError::Message(format!("read {}: {error}", full.display())))?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(crate::CliError::Message(format!(
            "staged artifact {rel} exceeds {MAX_PAYLOAD_BYTES} byte limit"
        )));
    }
    Ok(bytes)
}

fn put_op(is_chunk: bool) -> &'static str {
    if is_chunk { "put-chunk" } else { "put-bundle" }
}

fn send_put(
    context: &PushContext<'_>,
    rel: &std::path::Path,
    bytes: &[u8],
    digest: &str,
    is_chunk: bool,
) -> Result<(), crate::CliError> {
    let request = put_request(context, rel, bytes, digest, is_chunk);
    let response = send_request(context.socket, &request)?;
    require_admitted(&response, put_op(is_chunk), rel)?;
    require_receipt_digest(&response, rel, digest)
}

fn put_request(
    context: &PushContext<'_>,
    rel: &std::path::Path,
    bytes: &[u8],
    digest: &str,
    is_chunk: bool,
) -> ExchangeRequest {
    ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: put_op(is_chunk).to_owned(),
        device: Some(context.device.to_owned()),
        rel_path: Some(rel.display().to_string()),
        authority_refs: context.authority_refs.to_vec(),
        sha256: Some(digest.to_owned()),
        bytes_base64: Some(mneme_core::base64::encode(bytes)),
        scope_heads: if is_chunk {
            Vec::new()
        } else {
            context.scope_heads.to_vec()
        },
    }
}

fn require_admitted(
    response: &ExchangeResponse,
    op: &str,
    rel: &std::path::Path,
) -> Result<(), crate::CliError> {
    if response.decision != "admitted" {
        return Err(crate::CliError::Message(format!(
            "aspen refused {op} for {}: {}",
            rel.display(),
            response.detail.as_deref().unwrap_or("no detail")
        )));
    }
    Ok(())
}

fn require_receipt_digest(
    response: &ExchangeResponse,
    rel: &std::path::Path,
    digest: &str,
) -> Result<(), crate::CliError> {
    if response.sha256.as_deref() != Some(digest) {
        return Err(crate::CliError::Message(format!(
            "aspen receipt digest mismatch for {}",
            rel.display()
        )));
    }
    Ok(())
}

fn push_report(
    socket: &std::path::Path,
    device: &str,
    tally: PushTally,
    export_report: serde_json::Value,
    scope_heads: &[state::ScopeHead],
) -> serde_json::Value {
    serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": socket.display().to_string(),
        "device": device,
        "bundlesPushed": tally.bundles,
        "chunksPushed": tally.chunks,
        "bytesPushed": tally.bytes,
        "scopeHeads": scope_heads,
        "export": export_report,
    })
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

impl PullTally {
    const fn empty() -> Self {
        Self { files: 0, bytes: 0 }
    }

    fn record(&mut self, bytes: usize) {
        self.files = self.files.saturating_add(1);
        self.bytes = self.bytes.saturating_add(bytes);
    }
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
/// SHA-256 digests and relative paths, and import via Mneme's trusted exchange path.
pub(crate) fn pull(options: PullOptions<'_>) -> Result<serde_json::Value, crate::CliError> {
    validate_segment(options.device, SegmentLabel::DEVICE)?;
    let entries = list_peer_entries(options.socket, options.device, options.authority_refs)?;
    let staging = staging_directory()?;
    let tally = fetch_pull_entries(&options, staging.path(), &entries)?;
    let import_report = import_staged_exchange(&options, staging.path())?;
    Ok(pull_report(
        options.socket,
        options.device,
        tally,
        import_report,
    ))
}

fn import_staged_exchange(
    options: &PullOptions<'_>,
    staging: &std::path::Path,
) -> Result<serde_json::Value, crate::CliError> {
    mneme_desktop::notes::exchange::import(
        options.config,
        options.root,
        staging,
        options.device,
        options.actor,
    )
    .map_err(exchange_failure)
}

fn fetch_pull_entries(
    options: &PullOptions<'_>,
    staging: &std::path::Path,
    entries: &[BundleEntry],
) -> Result<PullTally, crate::CliError> {
    let context = FetchContext {
        socket: options.socket,
        device: options.device,
        authority_refs: options.authority_refs,
        staging,
    };
    fetch_entries(&context, entries)
}

fn list_request(device: &str, authority_refs: &[String]) -> ExchangeRequest {
    ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: "list-bundles".to_owned(),
        device: Some(device.to_owned()),
        rel_path: None,
        authority_refs: authority_refs.to_vec(),
        sha256: None,
        bytes_base64: None,
        scope_heads: Vec::new(),
    }
}

fn list_peer_entries(
    socket: &std::path::Path,
    device: &str,
    authority_refs: &[String],
) -> Result<Vec<BundleEntry>, crate::CliError> {
    let request = list_request(device, authority_refs);
    let response = send_request(socket, &request)?;
    accept_list(response)
}

fn accept_list(response: ExchangeResponse) -> Result<Vec<BundleEntry>, crate::CliError> {
    if response.decision != "admitted" {
        return Err(crate::CliError::Message(format!(
            "aspen refused list-bundles: {}",
            response.detail.as_deref().unwrap_or("no detail")
        )));
    }
    if response.entries.len() > MAX_FILES_PER_SYNC {
        return Err(crate::CliError::Message(format!(
            "aspen listed {} entries, exceeding limit {}",
            response.entries.len(),
            MAX_FILES_PER_SYNC
        )));
    }
    Ok(response.entries)
}

fn fetch_entries(
    context: &FetchContext<'_>,
    entries: &[BundleEntry],
) -> Result<PullTally, crate::CliError> {
    let mut tally = PullTally::empty();
    for entry in entries {
        fetch_entry(context, entry, &mut tally)?;
    }
    Ok(tally)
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
    validate_rel_path(&entry.rel_path)?;
    let bytes = fetched_bytes(context, entry)?;
    verify_digest(entry, &bytes)?;
    write_staged(context, entry, &bytes)?;
    tally.record(bytes.len());
    Ok(())
}

fn fetched_bytes(
    context: &FetchContext<'_>,
    entry: &BundleEntry,
) -> Result<Vec<u8>, crate::CliError> {
    let request = get_request(context, entry);
    let response = send_request(context.socket, &request)?;
    require_get_admitted(&response, entry)?;
    let encoded = required_bytes_base64(&response, entry)?;
    decode_fetched(encoded, entry)
}

fn get_request(context: &FetchContext<'_>, entry: &BundleEntry) -> ExchangeRequest {
    ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: entry_op(&entry.rel_path).to_owned(),
        device: Some(entry.device.clone()),
        rel_path: Some(entry.rel_path.clone()),
        authority_refs: context.authority_refs.to_vec(),
        sha256: Some(entry.sha256.clone()),
        bytes_base64: None,
        scope_heads: Vec::new(),
    }
}

fn entry_op(rel_path: &str) -> &'static str {
    if rel_path.starts_with("assets/") {
        "get-chunk"
    } else {
        "get-bundle"
    }
}

fn require_get_admitted(
    response: &ExchangeResponse,
    entry: &BundleEntry,
) -> Result<(), crate::CliError> {
    if response.decision != "admitted" {
        return Err(crate::CliError::Message(format!(
            "aspen refused {} for {}/{}: {}",
            entry_op(&entry.rel_path),
            entry.device,
            entry.rel_path,
            response.detail.as_deref().unwrap_or("no detail")
        )));
    }
    Ok(())
}

fn required_bytes_base64<'a>(
    response: &'a ExchangeResponse,
    entry: &BundleEntry,
) -> Result<&'a str, crate::CliError> {
    response.bytes_base64.as_deref().ok_or_else(|| {
        crate::CliError::Message(format!(
            "aspen {} response missing bytesBase64 for {}/{}",
            entry_op(&entry.rel_path),
            entry.device,
            entry.rel_path
        ))
    })
}

fn decode_fetched(encoded: &str, entry: &BundleEntry) -> Result<Vec<u8>, crate::CliError> {
    let bytes = mneme_core::base64::decode(encoded)
        .map_err(|msg| crate::CliError::Message(format!("invalid base64 from aspen: {msg}")))?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(crate::CliError::Message(format!(
            "fetched artifact {}/{} exceeds {} byte limit",
            entry.device, entry.rel_path, MAX_PAYLOAD_BYTES
        )));
    }
    Ok(bytes)
}

fn verify_digest(entry: &BundleEntry, bytes: &[u8]) -> Result<(), crate::CliError> {
    let actual = sha256_hex(bytes);
    if actual != entry.sha256 {
        return Err(crate::CliError::Message(format!(
            "digest mismatch fetching {}/{}: expected {}, got {actual}",
            entry.device, entry.rel_path, entry.sha256
        )));
    }
    Ok(())
}

fn write_staged(
    context: &FetchContext<'_>,
    entry: &BundleEntry,
    bytes: &[u8],
) -> Result<(), crate::CliError> {
    let dest = context.staging.join(&entry.device).join(&entry.rel_path);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            crate::CliError::Message(format!("mkdir {}: {error}", parent.display()))
        })?;
    }
    std::fs::write(&dest, bytes)
        .map_err(|error| crate::CliError::Message(format!("write {}: {error}", dest.display())))
}

fn pull_report(
    socket: &std::path::Path,
    device: &str,
    tally: PullTally,
    import_report: serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": socket.display().to_string(),
        "device": device,
        "filesFetched": tally.files,
        "bytesFetched": tally.bytes,
        "import": import_report,
    })
}

/// Named inputs for one relay run.
pub(crate) struct ServeOptions<'a> {
    pub(crate) socket: &'a std::path::Path,
    pub(crate) store: &'a std::path::Path,
    /// Stop after this many requests (bounded tests); `None` runs until killed.
    pub(crate) max_requests: Option<usize>,
    /// Workspace answering query RPC; `None` disables recall, Datalog and curation.
    pub(crate) workspace: Option<&'a std::path::Path>,
    /// Scopes a query RPC or declared bundle head may name.
    pub(crate) allowed_scopes: &'a std::collections::BTreeSet<mneme_core::ScopeId>,
    /// Authority references a request must carry; empty disables query RPC.
    pub(crate) authorities: &'a [String],
}

/// One relay's canonical store, workspace, and grants.
struct Relay {
    store: std::path::PathBuf,
    workspace: Option<std::path::PathBuf>,
    scopes: std::collections::BTreeSet<String>,
    authorities: std::collections::BTreeSet<String>,
}

impl Relay {
    fn new(options: &ServeOptions<'_>) -> Result<Self, crate::CliError> {
        let store = canonical_directory(options.store, "store")?;
        let workspace = options
            .workspace
            .map(|root| canonical_directory(root, "workspace"))
            .transpose()?;
        let authorities = options
            .authorities
            .iter()
            .map(|reference| valid_authority_ref(reference).map(str::to_owned))
            .collect::<Result<_, _>>()
            .map_err(crate::CliError::Message)?;
        Ok(Self {
            store,
            workspace,
            scopes: options
                .allowed_scopes
                .iter()
                .map(ToString::to_string)
                .collect(),
            authorities,
        })
    }

    fn store(&self) -> &std::path::Path {
        &self.store
    }

    fn workspace(&self) -> Result<&std::path::Path, String> {
        self.workspace
            .as_deref()
            .ok_or_else(|| "this relay serves no workspace".to_owned())
    }

    /// Query RPC always needs an allowlist and allowlisted references.
    fn authorize_rpc(&self, refs: &[String]) -> Result<(), String> {
        if self.authorities.is_empty() {
            return Err("this relay has no authority allowlist; query RPC is disabled".to_owned());
        }
        self.check_refs(refs)
    }

    /// Exchange operations need allowlisted references once an allowlist exists.
    fn authorize_exchange(&self, refs: &[String]) -> Result<(), String> {
        if self.authorities.is_empty() {
            return Ok(());
        }
        self.check_refs(refs)
    }

    fn check_refs(&self, refs: &[String]) -> Result<(), String> {
        if refs.is_empty() {
            return Err("missing authorityRefs".to_owned());
        }
        if refs.len() > MAX_AUTHORITY_REFS {
            return Err(format!(
                "request carries {} authorityRefs, exceeding limit {MAX_AUTHORITY_REFS}",
                refs.len()
            ));
        }
        match refs
            .iter()
            .find(|reference| !self.authorities.contains(reference.as_str()))
        {
            Some(unknown) => Err(format!(
                "authority ref {unknown:?} is not granted by this relay"
            )),
            None => Ok(()),
        }
    }

    /// The one scope a query RPC names, refused unless this relay grants it.
    fn granted_scope(&self, scope: Option<&str>) -> Result<mneme_core::ScopeId, String> {
        let text = scope.ok_or_else(|| "missing scope".to_owned())?;
        let scope = crate::parse_scope_id(text).map_err(|error| error.to_string())?;
        if !self.scopes.contains(&scope.to_string()) {
            return Err(format!("scope {scope} is not granted by this relay"));
        }
        Ok(scope)
    }

    /// Declared bundle heads may only name granted scopes when grants exist.
    fn check_declared_scopes(&self, heads: &[state::ScopeHead]) -> Result<(), String> {
        if self.scopes.is_empty() {
            return Ok(());
        }
        match heads.iter().find(|head| !self.scopes.contains(&head.scope)) {
            Some(head) => Err(format!(
                "declared scope {} is not granted by this relay",
                head.scope
            )),
            None => Ok(()),
        }
    }
}

fn valid_authority_ref(reference: &str) -> Result<&str, String> {
    let valid = !reference.trim().is_empty()
        && reference.len() <= MAX_AUTHORITY_REF_BYTES
        && !reference.chars().any(char::is_control);
    if !valid {
        return Err(format!(
            "authority ref {reference:?} must be non-empty printable text of at most {MAX_AUTHORITY_REF_BYTES} bytes"
        ));
    }
    Ok(reference)
}

fn canonical_directory(
    path: &std::path::Path,
    label: &str,
) -> Result<std::path::PathBuf, crate::CliError> {
    let canonical = std::fs::canonicalize(path).map_err(|error| {
        crate::CliError::Message(format!("{label} {}: {error}", path.display()))
    })?;
    if !canonical.is_dir() {
        return Err(crate::CliError::Message(format!(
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
    prepare_store(options.socket, options.store)?;
    let relay = Relay::new(&options)?;
    let listener = bind_listener(options.socket)?;
    let handled = accept_requests(listener, &relay, options.max_requests)?;
    Ok(serve_report(options.socket, &relay, handled))
}

fn prepare_store(
    socket: &std::path::Path,
    store_dir: &std::path::Path,
) -> Result<(), crate::CliError> {
    std::fs::create_dir_all(store_dir).map_err(|error| {
        crate::CliError::Message(format!("create store {}: {error}", store_dir.display()))
    })?;
    remove_stale_socket(socket)?;
    create_socket_parent(socket)
}

fn remove_stale_socket(socket: &std::path::Path) -> Result<(), crate::CliError> {
    if !socket.exists() {
        return Ok(());
    }
    std::fs::remove_file(socket).map_err(|error| {
        crate::CliError::Message(format!("remove stale socket {}: {error}", socket.display()))
    })
}

fn create_socket_parent(socket: &std::path::Path) -> Result<(), crate::CliError> {
    let Some(parent) = socket.parent() else {
        return Ok(());
    };
    if parent.as_os_str().is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(parent).map_err(|error| {
        crate::CliError::Message(format!("create socket dir {}: {error}", parent.display()))
    })
}

fn bind_listener(
    socket: &std::path::Path,
) -> Result<std::os::unix::net::UnixListener, crate::CliError> {
    std::os::unix::net::UnixListener::bind(socket).map_err(|error| {
        crate::CliError::Message(format!("bind socket {}: {error}", socket.display()))
    })
}

fn accept_requests(
    listener: std::os::unix::net::UnixListener,
    relay: &Relay,
    max_requests: Option<usize>,
) -> Result<usize, crate::CliError> {
    let mut handled = 0_usize;
    for stream_result in listener.incoming() {
        let stream = stream_result
            .map_err(|error| crate::CliError::Message(format!("accept error: {error}")))?;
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

fn serve_report(socket: &std::path::Path, relay: &Relay, handled: usize) -> serde_json::Value {
    serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "querySchema": rpc::QUERY_SCHEMA,
        "socket": socket.display().to_string(),
        "store": relay.store.display().to_string(),
        "workspace": relay.workspace.as_ref().map(|root| root.display().to_string()),
        "allowedScopes": relay.scopes,
        "authorityRefsConfigured": relay.authorities.len(),
        "requestsHandled": handled,
    })
}

/// A receipt in whichever schema the request spoke.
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

fn handle_connection(mut stream: std::os::unix::net::UnixStream, relay: &Relay) {
    if let Err(error) = stream
        .set_read_timeout(Some(SERVER_IO_TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(SERVER_IO_TIMEOUT)))
    {
        eprintln!("aspen relay: set socket timeouts: {error}");
        return;
    }
    let Some(response) = read_request(&mut stream, relay) else {
        return;
    };
    write_response(&mut stream, &response);
}

fn read_request(
    stream: &mut std::os::unix::net::UnixStream,
    relay: &Relay,
) -> Option<RelayResponse> {
    let mut line = String::new();
    let read_result = {
        let mut reader = std::io::BufReader::new(stream.take(MAX_FRAME_BYTES));
        reader.read_line(&mut line)
    };
    match read_result {
        Ok(0) => None,
        Ok(_) => Some(respond(&line, relay)),
        Err(error) => Some(RelayResponse::Exchange(refused(format!(
            "read error: {error}"
        )))),
    }
}

/// Route one frame by its declared schema; anything else is an exchange request.
fn respond(line: &str, relay: &Relay) -> RelayResponse {
    let value = match serde_json::from_str::<serde_json::Value>(line) {
        Ok(value) => value,
        Err(error) => {
            return RelayResponse::Exchange(refused(format!("malformed request JSON: {error}")));
        }
    };
    if value.get("schema").and_then(serde_json::Value::as_str) == Some(rpc::QUERY_SCHEMA) {
        return RelayResponse::Query(rpc::handle(relay, value));
    }
    RelayResponse::Exchange(match serde_json::from_value::<ExchangeRequest>(value) {
        Ok(request) => process_request(&request, relay),
        Err(error) => refused(format!("malformed request JSON: {error}")),
    })
}

fn write_response(stream: &mut std::os::unix::net::UnixStream, response: &RelayResponse) {
    let Ok(mut encoded) = response.encode() else {
        return;
    };
    encoded.push('\n');
    let written = stream
        .write_all(encoded.as_bytes())
        .and_then(|()| stream.flush());
    if let Err(error) = written {
        eprintln!("aspen response write failed: {error}");
    }
}

fn process_request(req: &ExchangeRequest, relay: &Relay) -> ExchangeResponse {
    if req.schema != ENVELOPE_SCHEMA {
        return refused(format!("unsupported schema {:?}", req.schema));
    }
    if req.op == "health" {
        return admitted(None, Vec::new(), None, None);
    }
    if let Err(detail) = relay.authorize_exchange(&req.authority_refs) {
        return refused(detail);
    }
    match req.op.as_str() {
        "put-bundle" | "put-chunk" => handle_put(req, relay),
        "list-bundles" => handle_list(relay.store()),
        "get-bundle" | "get-chunk" => handle_get(req, relay.store()),
        other => refused(format!("unknown operation {other:?}")),
    }
}

struct PutInput<'a> {
    device: &'a str,
    rel_path: &'a str,
    expected_sha: &'a str,
    encoded: &'a str,
}

fn handle_put(req: &ExchangeRequest, relay: &Relay) -> ExchangeResponse {
    match put_admitted(req, relay) {
        Ok(actual) => admitted(None, Vec::new(), Some(actual), None),
        Err(detail) => refused(detail),
    }
}

/// Store one artifact; a bundle must first clear every recorded scope barrier.
fn put_admitted(req: &ExchangeRequest, relay: &Relay) -> Result<String, String> {
    let input = put_input(req)?;
    let is_bundle = req.op == "put-bundle";
    if !is_bundle && !req.scope_heads.is_empty() {
        return Err("put-chunk takes no scopeHeads".to_owned());
    }
    let heads = state::canonical_heads(&req.scope_heads)?;
    relay.check_declared_scopes(&heads)?;
    let mut relay_state = state::RelayState::load(relay.store())?;
    if is_bundle {
        relay_state.admits(&heads)?;
    }
    let actual = store_put(&input, relay.store())?;
    if is_bundle {
        relay_state.record_bundle(state::bundle_key(input.device, input.rel_path), heads)?;
        relay_state.save(relay.store())?;
    }
    Ok(actual)
}

fn required_paths(req: &ExchangeRequest) -> Result<(&str, &str), String> {
    let device = req
        .device
        .as_deref()
        .ok_or_else(|| "missing device".to_owned())?;
    let rel_path = req
        .rel_path
        .as_deref()
        .ok_or_else(|| "missing relPath".to_owned())?;
    Ok((device, rel_path))
}

fn required_payload(req: &ExchangeRequest) -> Result<(&str, &str), String> {
    let expected_sha = req
        .sha256
        .as_deref()
        .ok_or_else(|| "missing sha256".to_owned())?;
    let encoded = req
        .bytes_base64
        .as_deref()
        .ok_or_else(|| "missing bytesBase64".to_owned())?;
    Ok((expected_sha, encoded))
}

fn put_input(req: &ExchangeRequest) -> Result<PutInput<'_>, String> {
    let (device, rel_path) = required_paths(req)?;
    let (expected_sha, encoded) = required_payload(req)?;
    validate_segment(device, SegmentLabel::DEVICE).map_err(|error| error.to_string())?;
    validate_rel_path(rel_path).map_err(|error| error.to_string())?;
    Ok(PutInput {
        device,
        rel_path,
        expected_sha,
        encoded,
    })
}

fn store_put(input: &PutInput<'_>, store_dir: &std::path::Path) -> Result<String, String> {
    let bytes = decode_payload(input.encoded)?;
    let actual = sha256_hex(&bytes);
    if actual != input.expected_sha {
        return Err(format!(
            "sha256 mismatch: expected {}, got {actual}",
            input.expected_sha
        ));
    }
    write_artifact(store_dir, input, &bytes)?;
    Ok(actual)
}

fn decode_payload(encoded: &str) -> Result<Vec<u8>, String> {
    let bytes =
        mneme_core::base64::decode(encoded).map_err(|msg| format!("invalid base64: {msg}"))?;
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return Err(format!("payload exceeds {MAX_PAYLOAD_BYTES} bytes"));
    }
    Ok(bytes)
}

fn write_artifact(
    store_dir: &std::path::Path,
    input: &PutInput<'_>,
    bytes: &[u8],
) -> Result<(), String> {
    let dest = store_dir.join(input.device).join(input.rel_path);
    if let Some(parent) = dest.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return Err(format!("create dir: {error}"));
    }
    if let Err(error) = std::fs::write(&dest, bytes) {
        return Err(format!("write artifact: {error}"));
    }
    Ok(())
}

fn handle_list(store_dir: &std::path::Path) -> ExchangeResponse {
    let relay_state = match state::RelayState::load(store_dir) {
        Ok(relay_state) => relay_state,
        Err(detail) => return refused(detail),
    };
    let Ok(read_dir) = std::fs::read_dir(store_dir) else {
        return admitted(None, Vec::new(), None, None);
    };
    let mut entries = Vec::new();
    for device in list_devices(read_dir) {
        collect_device_entries(store_dir, &device, &mut entries);
    }
    let listed = entries.len();
    entries.retain(|entry| bundle_is_current(&relay_state, entry));
    let withheld = listed.saturating_sub(entries.len());
    let detail = (withheld > 0)
        .then(|| format!("withheld {withheld} bundle(s) below recorded scope barriers"));
    admitted(detail, entries, None, None)
}

/// Chunks carry no records; a bundle is current when its declared heads clear
/// every recorded barrier.
fn bundle_is_current(relay_state: &state::RelayState, entry: &BundleEntry) -> bool {
    if entry_op(&entry.rel_path) == "get-chunk" {
        return true;
    }
    let key = state::bundle_key(&entry.device, &entry.rel_path);
    relay_state.admits(relay_state.bundle_heads(&key)).is_ok()
}

fn list_devices(read_dir: std::fs::ReadDir) -> Vec<String> {
    let mut devices = read_dir
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect::<Vec<_>>();
    devices.sort();
    devices
}

fn collect_device_entries(
    store_dir: &std::path::Path,
    device: &str,
    entries: &mut Vec<BundleEntry>,
) {
    if validate_segment(device, SegmentLabel::DEVICE).is_err() {
        return;
    }
    let device_dir = store_dir.join(device);
    let Ok(rels) = collect_relative_files(&device_dir) else {
        return;
    };
    collect_device_files(device, &device_dir, rels, entries);
}

fn collect_device_files(
    device: &str,
    device_dir: &std::path::Path,
    rels: Vec<String>,
    entries: &mut Vec<BundleEntry>,
) {
    for rel in rels {
        if entries.len() >= MAX_FILES_PER_SYNC {
            break;
        }
        let Ok(bytes) = std::fs::read(device_dir.join(&rel)) else {
            continue;
        };
        entries.push(bundle_entry(device, rel, &bytes));
    }
}

fn bundle_entry(device: &str, rel_path: String, bytes: &[u8]) -> BundleEntry {
    BundleEntry {
        device: device.to_owned(),
        rel_path,
        sha256: sha256_hex(bytes),
        bytes: bytes.len(),
    }
}

struct GetInput<'a> {
    device: &'a str,
    rel_path: &'a str,
    expected_sha: Option<&'a str>,
}

fn handle_get(req: &ExchangeRequest, store_dir: &std::path::Path) -> ExchangeResponse {
    let input = match get_input(req) {
        Ok(input) => input,
        Err(detail) => return refused(detail),
    };
    if req.op == "get-bundle"
        && let Err(detail) = get_bundle_is_current(store_dir, &input)
    {
        return refused(detail);
    }
    match read_artifact(store_dir, &input) {
        Err(detail) => refused(detail),
        Ok(bytes) => accept_get(&input, bytes),
    }
}

fn get_bundle_is_current(store_dir: &std::path::Path, input: &GetInput<'_>) -> Result<(), String> {
    let relay_state = state::RelayState::load(store_dir)?;
    let key = state::bundle_key(input.device, input.rel_path);
    relay_state.admits(relay_state.bundle_heads(&key))
}

fn accept_get(input: &GetInput<'_>, bytes: Vec<u8>) -> ExchangeResponse {
    let digest = sha256_hex(&bytes);
    if let Err(detail) = verify_get_digest(input.expected_sha, &digest) {
        return refused(detail);
    }
    admitted(
        None,
        Vec::new(),
        Some(digest),
        Some(mneme_core::base64::encode(&bytes)),
    )
}

fn get_input(req: &ExchangeRequest) -> Result<GetInput<'_>, String> {
    let (device, rel_path) = required_paths(req)?;
    validate_segment(device, SegmentLabel::DEVICE).map_err(|error| error.to_string())?;
    validate_rel_path(rel_path).map_err(|error| error.to_string())?;
    Ok(GetInput {
        device,
        rel_path,
        expected_sha: req.sha256.as_deref(),
    })
}

fn read_artifact(store_dir: &std::path::Path, input: &GetInput<'_>) -> Result<Vec<u8>, String> {
    let path = store_dir.join(input.device).join(input.rel_path);
    std::fs::read(&path).map_err(|error| format!("artifact not found: {error}"))
}

fn verify_get_digest(expected: Option<&str>, digest: &str) -> Result<(), String> {
    if let Some(expected) = expected
        && expected != digest
    {
        return Err(format!(
            "digest mismatch: expected {expected}, got {digest}"
        ));
    }
    Ok(())
}

fn send_request(
    socket: &std::path::Path,
    req: &ExchangeRequest,
) -> Result<ExchangeResponse, crate::CliError> {
    let response: ExchangeResponse = exchange_line(socket, req)?;
    verify_response_schema(&response)?;
    Ok(response)
}

/// Send one newline-delimited JSON request and decode its one-line receipt.
fn exchange_line<Request: serde::Serialize, Response: serde::de::DeserializeOwned>(
    socket: &std::path::Path,
    req: &Request,
) -> Result<Response, crate::CliError> {
    let mut stream = std::os::unix::net::UnixStream::connect(socket).map_err(|error| {
        crate::CliError::Message(format!(
            "connect aspen socket {}: {error}",
            socket.display()
        ))
    })?;
    stream
        .set_read_timeout(Some(CLIENT_IO_TIMEOUT))
        .and_then(|()| stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT)))
        .map_err(|error| crate::CliError::Message(format!("set socket timeouts: {error}")))?;
    write_request(&mut stream, req)?;
    read_response(&mut stream)
}

fn write_request<Request: serde::Serialize>(
    stream: &mut std::os::unix::net::UnixStream,
    req: &Request,
) -> Result<(), crate::CliError> {
    let mut encoded = serde_json::to_string(req)
        .map_err(|error| crate::CliError::Message(format!("encode request: {error}")))?;
    encoded.push('\n');
    stream
        .write_all(encoded.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|error| crate::CliError::Message(format!("write aspen socket: {error}")))
}

fn read_response<Response: serde::de::DeserializeOwned>(
    stream: &mut std::os::unix::net::UnixStream,
) -> Result<Response, crate::CliError> {
    let mut line = String::new();
    let mut reader = std::io::BufReader::new(stream.take(MAX_FRAME_BYTES));
    let n = reader
        .read_line(&mut line)
        .map_err(|error| crate::CliError::Message(format!("read aspen socket: {error}")))?;
    if n == 0 {
        return Err(crate::CliError::Message(
            "aspen socket closed without response".to_owned(),
        ));
    }
    serde_json::from_str(&line)
        .map_err(|error| crate::CliError::Message(format!("decode aspen response: {error}")))
}

fn verify_response_schema(response: &ExchangeResponse) -> Result<(), crate::CliError> {
    if response.schema != ENVELOPE_SCHEMA {
        return Err(crate::CliError::Message(format!(
            "unexpected aspen response schema {:?}",
            response.schema
        )));
    }
    Ok(())
}

fn admitted(
    detail: Option<String>,
    entries: Vec<BundleEntry>,
    sha256: Option<String>,
    bytes_base64: Option<String>,
) -> ExchangeResponse {
    ExchangeResponse {
        schema: ENVELOPE_SCHEMA.to_owned(),
        decision: "admitted".to_owned(),
        detail,
        entries,
        sha256,
        bytes_base64,
    }
}

fn refused(detail: String) -> ExchangeResponse {
    ExchangeResponse {
        schema: ENVELOPE_SCHEMA.to_owned(),
        decision: "refused".to_owned(),
        detail: Some(detail),
        entries: Vec::new(),
        sha256: None,
        bytes_base64: None,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = sha2::Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        hex.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
        hex.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
    }
    hex
}

/// The diagnostic label attached to one kind of validated path segment.
#[derive(Clone, Copy)]
struct SegmentLabel(&'static str);

impl SegmentLabel {
    const DEVICE: Self = Self("device");
    const PEER_DEVICE: Self = Self("peer device");
    const PATH_SEGMENT: Self = Self("path segment");

    fn text(self) -> &'static str {
        self.0
    }
}

fn validate_segment(seg: &str, label: SegmentLabel) -> Result<(), crate::CliError> {
    if seg.is_empty() || seg.len() > 128 {
        return Err(invalid_segment(seg, label));
    }
    if segment_is_reserved(seg) || !segment_characters_are_valid(seg) {
        return Err(invalid_segment(seg, label));
    }
    Ok(())
}

fn segment_is_reserved(seg: &str) -> bool {
    // A leading dot is reserved: the relay keeps its own state under
    // `.aspen-relay`, which no device or artifact path may name.
    seg.starts_with('.')
}

fn segment_characters_are_valid(seg: &str) -> bool {
    seg.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn invalid_segment(seg: &str, label: SegmentLabel) -> crate::CliError {
    crate::CliError::Message(format!("invalid {} identifier {seg:?}", label.text()))
}

fn rel_path_is_empty_or_contains_nul(rel: &str) -> bool {
    rel.is_empty() || rel.contains('\0')
}

fn rel_path_is_rooted(rel: &str) -> bool {
    rel.starts_with('/') || rel.starts_with('\\')
}

fn invalid_relative_path(rel: &str) -> crate::CliError {
    crate::CliError::Message(format!("invalid relative path {rel:?}"))
}

fn validate_rel_path(rel: &str) -> Result<(), crate::CliError> {
    if rel_path_is_empty_or_contains_nul(rel) || rel_path_is_rooted(rel) {
        return Err(invalid_relative_path(rel));
    }
    let path = std::path::Path::new(rel);
    let mut depth = 0_usize;
    for component in path.components() {
        depth = depth.saturating_add(component_depth(component, rel)?);
    }
    if depth == 0 || depth > 8 {
        return Err(crate::CliError::Message(format!(
            "path depth out of bounds in {rel:?}"
        )));
    }
    Ok(())
}

fn component_depth(
    component: std::path::Component<'_>,
    rel: &str,
) -> Result<usize, crate::CliError> {
    let std::path::Component::Normal(part) = component else {
        return Err(crate::CliError::Message(format!(
            "disallowed path component in {rel:?}"
        )));
    };
    let segment = part
        .to_str()
        .ok_or_else(|| crate::CliError::Message(format!("non-utf8 path segment in {rel:?}")))?;
    validate_segment(segment, SegmentLabel::PATH_SEGMENT)?;
    Ok(1)
}

fn collect_relative_files(root: &std::path::Path) -> Result<Vec<String>, crate::CliError> {
    let mut results = Vec::new();
    if !root.exists() {
        return Ok(results);
    }
    let mut stack: Vec<(std::path::PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        for entry in sorted_entries(&dir)? {
            visit_entry(entry, &prefix, &mut stack, &mut results)?;
        }
    }
    results.sort();
    Ok(results)
}

fn sorted_entries(directory: &std::path::Path) -> Result<Vec<std::fs::DirEntry>, crate::CliError> {
    let mut entries = std::fs::read_dir(directory)
        .map_err(|error| {
            crate::CliError::Message(format!("read {}: {error}", directory.display()))
        })?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    entries.sort_by_key(std::fs::DirEntry::file_name);
    Ok(entries)
}

fn entry_relative_path(entry: &std::fs::DirEntry, prefix: &str) -> Result<String, crate::CliError> {
    let name = entry.file_name().into_string().map_err(|_| {
        crate::CliError::Message("non-utf8 filename in exchange directory".to_owned())
    })?;
    if prefix.is_empty() {
        return Ok(name);
    }
    Ok(format!("{prefix}/{name}"))
}

fn visit_entry(
    entry: std::fs::DirEntry,
    prefix: &str,
    stack: &mut Vec<(std::path::PathBuf, String)>,
    results: &mut Vec<String>,
) -> Result<(), crate::CliError> {
    let rel = entry_relative_path(&entry, prefix)?;
    let kind = entry
        .file_type()
        .map_err(|error| crate::CliError::Message(format!("file type for {rel}: {error}")))?;
    if kind.is_dir() {
        stack.push((entry.path(), rel));
        return Ok(());
    }
    if !kind.is_file() {
        return Ok(());
    }
    validate_rel_path(&rel)?;
    record_relative_file(results, rel)
}

fn record_relative_file(results: &mut Vec<String>, rel: String) -> Result<(), crate::CliError> {
    results.push(rel);
    if results.len() > MAX_FILES_PER_SYNC {
        return Err(crate::CliError::Message(format!(
            "exchange tree exceeds {MAX_FILES_PER_SYNC} files"
        )));
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_and_bad_digests() {
        assert!(validate_rel_path("../escape.json").is_err());
        assert!(validate_rel_path("/abs/path.json").is_err());
        assert!(validate_rel_path(".aspen-relay/state.json").is_err());
        assert!(validate_rel_path("assets/abc/0.chunk").is_ok());

        let dir = tempfile::tempdir().expect("tempdir");
        let relay = Relay {
            store: dir.path().to_path_buf(),
            workspace: None,
            scopes: std::collections::BTreeSet::new(),
            authorities: std::collections::BTreeSet::new(),
        };
        let req = ExchangeRequest {
            schema: ENVELOPE_SCHEMA.to_owned(),
            op: "put-bundle".to_owned(),
            device: Some("dev-a".to_owned()),
            rel_path: Some("bundle.json".to_owned()),
            authority_refs: Vec::new(),
            sha256: Some("0".repeat(64)),
            bytes_base64: Some(mneme_core::base64::encode(b"tampered")),
            scope_heads: Vec::new(),
        };
        let resp = process_request(&req, &relay);
        assert_eq!(resp.decision, "refused");
        assert!(
            resp.detail
                .as_deref()
                .unwrap_or("")
                .contains("sha256 mismatch")
        );
    }
}
