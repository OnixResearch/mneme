//! Aspen-backed distributed exchange transport adapter (`mneme.aspen-exchange-envelope.v1`).
//!
//! Preserves Mneme's Ed25519 peer-key trust, scope allowlists, and
//! deletion-barrier-first import semantics by delegating bundle authoring and
//! admission to `mneme_desktop::notes::exchange::{export, import}` while
//! transporting signed bundles and asset chunks over an Aspen node Unix socket.

use sha2::Digest as _;
use std::collections::BTreeSet;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Component, Path, PathBuf};

pub(crate) const ENVELOPE_SCHEMA: &str = "mneme.aspen-exchange-envelope.v1";
const MAX_FRAME_BYTES: u64 = 24 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: usize = 16 * 1024 * 1024;
const MAX_FILES_PER_SYNC: usize = 4_096;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExchangeRequest {
    pub(crate) schema: String,
    pub(crate) op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rel_path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) authority_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) bytes_base64: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) detail: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) entries: Vec<BundleEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) bytes_base64: Option<String>,
}

/// Export signed Mneme bundles + asset chunks into a staging dir and push them
/// over an Aspen Unix socket with SHA-256 verification.
pub(crate) fn push(
    config: &Path,
    root: &Path,
    socket: &Path,
    device: &str,
    scopes: &BTreeSet<mneme_core::ScopeId>,
    authority_refs: &[String],
) -> Result<serde_json::Value, crate::CliError> {
    validate_segment(device, "device")?;
    let staging = tempfile::tempdir()
        .map_err(|error| crate::CliError::Message(format!("staging tempdir: {error}")))?;
    let export_report =
        mneme_desktop::notes::exchange::export(config, root, staging.path(), device, scopes)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;

    let device_dir = staging.path().join(device);
    let files = collect_relative_files(&device_dir)?;
    let mut bundles_pushed: usize = 0;
    let mut chunks_pushed: usize = 0;
    let mut bytes_pushed: usize = 0;

    for rel in files {
        let full = device_dir.join(&rel);
        let bytes = std::fs::read(&full).map_err(|error| {
            crate::CliError::Message(format!("read {}: {error}", full.display()))
        })?;
        if bytes.len() > MAX_PAYLOAD_BYTES {
            return Err(crate::CliError::Message(format!(
                "staged artifact {} exceeds {} byte limit",
                rel, MAX_PAYLOAD_BYTES
            )));
        }
        let digest = sha256_hex(&bytes);
        let is_chunk = rel.starts_with("assets/");
        let op = if is_chunk { "put-chunk" } else { "put-bundle" };
        let req = ExchangeRequest {
            schema: ENVELOPE_SCHEMA.to_owned(),
            op: op.to_owned(),
            device: Some(device.to_owned()),
            rel_path: Some(rel.clone()),
            authority_refs: authority_refs.to_vec(),
            sha256: Some(digest.clone()),
            bytes_base64: Some(mneme_core::base64::encode(&bytes)),
        };
        let resp = send_request(socket, &req)?;
        if resp.decision != "admitted" {
            return Err(crate::CliError::Message(format!(
                "aspen refused {op} for {rel}: {}",
                resp.detail.unwrap_or_else(|| "no detail".to_owned())
            )));
        }
        if resp.sha256.as_deref() != Some(digest.as_str()) {
            return Err(crate::CliError::Message(format!(
                "aspen receipt digest mismatch for {rel}"
            )));
        }
        bytes_pushed += bytes.len();
        if is_chunk {
            chunks_pushed += 1;
        } else {
            bundles_pushed += 1;
        }
    }

    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": socket.display().to_string(),
        "device": device,
        "bundlesPushed": bundles_pushed,
        "chunksPushed": chunks_pushed,
        "bytesPushed": bytes_pushed,
        "export": export_report,
    }))
}

/// Pull peer signed bundles + asset chunks from an Aspen Unix socket, verify
/// SHA-256 digests and relative paths, and import via Mneme's trusted exchange path.
pub(crate) fn pull(
    config: &Path,
    root: &Path,
    socket: &Path,
    device: &str,
    actor: &str,
    authority_refs: &[String],
) -> Result<serde_json::Value, crate::CliError> {
    validate_segment(device, "device")?;
    let list_req = ExchangeRequest {
        schema: ENVELOPE_SCHEMA.to_owned(),
        op: "list-bundles".to_owned(),
        device: Some(device.to_owned()),
        rel_path: None,
        authority_refs: authority_refs.to_vec(),
        sha256: None,
        bytes_base64: None,
    };
    let list_resp = send_request(socket, &list_req)?;
    if list_resp.decision != "admitted" {
        return Err(crate::CliError::Message(format!(
            "aspen refused list-bundles: {}",
            list_resp.detail.unwrap_or_else(|| "no detail".to_owned())
        )));
    }
    if list_resp.entries.len() > MAX_FILES_PER_SYNC {
        return Err(crate::CliError::Message(format!(
            "aspen listed {} entries, exceeding limit {}",
            list_resp.entries.len(),
            MAX_FILES_PER_SYNC
        )));
    }

    let staging = tempfile::tempdir()
        .map_err(|error| crate::CliError::Message(format!("staging tempdir: {error}")))?;
    let mut files_fetched: usize = 0;
    let mut bytes_fetched: usize = 0;

    for entry in &list_resp.entries {
        if entry.device == device {
            continue;
        }
        validate_segment(&entry.device, "peer device")?;
        validate_rel_path(&entry.rel_path)?;
        let is_chunk = entry.rel_path.starts_with("assets/");
        let op = if is_chunk { "get-chunk" } else { "get-bundle" };
        let get_req = ExchangeRequest {
            schema: ENVELOPE_SCHEMA.to_owned(),
            op: op.to_owned(),
            device: Some(entry.device.clone()),
            rel_path: Some(entry.rel_path.clone()),
            authority_refs: authority_refs.to_vec(),
            sha256: Some(entry.sha256.clone()),
            bytes_base64: None,
        };
        let get_resp = send_request(socket, &get_req)?;
        if get_resp.decision != "admitted" {
            return Err(crate::CliError::Message(format!(
                "aspen refused {op} for {}/{}: {}",
                entry.device,
                entry.rel_path,
                get_resp.detail.unwrap_or_else(|| "no detail".to_owned())
            )));
        }
        let encoded = get_resp.bytes_base64.ok_or_else(|| {
            crate::CliError::Message(format!(
                "aspen {op} response missing bytesBase64 for {}/{}",
                entry.device, entry.rel_path
            ))
        })?;
        let bytes = mneme_core::base64::decode(&encoded)
            .map_err(|msg| crate::CliError::Message(format!("invalid base64 from aspen: {msg}")))?;
        if bytes.len() > MAX_PAYLOAD_BYTES {
            return Err(crate::CliError::Message(format!(
                "fetched artifact {}/{} exceeds {} byte limit",
                entry.device, entry.rel_path, MAX_PAYLOAD_BYTES
            )));
        }
        let actual = sha256_hex(&bytes);
        if actual != entry.sha256 {
            return Err(crate::CliError::Message(format!(
                "digest mismatch fetching {}/{}: expected {}, got {actual}",
                entry.device, entry.rel_path, entry.sha256
            )));
        }
        let dest = staging.path().join(&entry.device).join(&entry.rel_path);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                crate::CliError::Message(format!("mkdir {}: {error}", parent.display()))
            })?;
        }
        std::fs::write(&dest, &bytes).map_err(|error| {
            crate::CliError::Message(format!("write {}: {error}", dest.display()))
        })?;
        files_fetched += 1;
        bytes_fetched += bytes.len();
    }

    let import_report =
        mneme_desktop::notes::exchange::import(config, root, staging.path(), device, actor)
            .map_err(|error| crate::CliError::Message(error.to_string()))?;

    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": socket.display().to_string(),
        "device": device,
        "filesFetched": files_fetched,
        "bytesFetched": bytes_fetched,
        "import": import_report,
    }))
}

/// Run a bounded local Unix-socket Aspen exchange relay backed by `store_dir`.
///
/// Serves `max_requests` requests when set (used by bounded tests), or runs
/// indefinitely until terminated when `None`.
pub(crate) fn serve(
    socket: &Path,
    store_dir: &Path,
    max_requests: Option<usize>,
) -> Result<serde_json::Value, crate::CliError> {
    std::fs::create_dir_all(store_dir).map_err(|error| {
        crate::CliError::Message(format!("create store {}: {error}", store_dir.display()))
    })?;
    if socket.exists() {
        std::fs::remove_file(socket).map_err(|error| {
            crate::CliError::Message(format!("remove stale socket {}: {error}", socket.display()))
        })?;
    }
    if let Some(parent) = socket.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|error| {
            crate::CliError::Message(format!("create socket dir {}: {error}", parent.display()))
        })?;
    }
    let listener = UnixListener::bind(socket).map_err(|error| {
        crate::CliError::Message(format!("bind socket {}: {error}", socket.display()))
    })?;

    let mut handled: usize = 0;
    for stream_res in listener.incoming() {
        let stream = stream_res
            .map_err(|error| crate::CliError::Message(format!("accept error: {error}")))?;
        handle_connection(stream, store_dir);
        handled += 1;
        if let Some(limit) = max_requests
            && handled >= limit
        {
            break;
        }
    }

    Ok(serde_json::json!({
        "schema": ENVELOPE_SCHEMA,
        "socket": socket.display().to_string(),
        "store": store_dir.display().to_string(),
        "requestsHandled": handled,
    }))
}

fn handle_connection(mut stream: UnixStream, store_dir: &Path) {
    let mut line = String::new();
    let read_res = {
        let mut reader = BufReader::new((&stream).take(MAX_FRAME_BYTES));
        reader.read_line(&mut line)
    };
    let response = match read_res {
        Ok(0) => return,
        Ok(_) => match serde_json::from_str::<ExchangeRequest>(&line) {
            Ok(req) => process_request(&req, store_dir),
            Err(error) => refused(format!("malformed request JSON: {error}")),
        },
        Err(error) => refused(format!("read error: {error}")),
    };
    if let Ok(mut encoded) = serde_json::to_string(&response) {
        encoded.push('\n');
        let _ = stream.write_all(encoded.as_bytes());
        let _ = stream.flush();
    }
}

pub(crate) fn process_request(req: &ExchangeRequest, store_dir: &Path) -> ExchangeResponse {
    if req.schema != ENVELOPE_SCHEMA {
        return refused(format!("unsupported schema {:?}", req.schema));
    }
    match req.op.as_str() {
        "health" => admitted(None, Vec::new(), None, None),
        "put-bundle" | "put-chunk" => handle_put(req, store_dir),
        "list-bundles" => handle_list(store_dir),
        "get-bundle" | "get-chunk" => handle_get(req, store_dir),
        other => refused(format!("unknown operation {other:?}")),
    }
}

fn handle_put(req: &ExchangeRequest, store_dir: &Path) -> ExchangeResponse {
    let Some(device) = req.device.as_deref() else {
        return refused("missing device".to_owned());
    };
    let Some(rel_path) = req.rel_path.as_deref() else {
        return refused("missing relPath".to_owned());
    };
    let Some(expected_sha) = req.sha256.as_deref() else {
        return refused("missing sha256".to_owned());
    };
    let Some(encoded) = req.bytes_base64.as_deref() else {
        return refused("missing bytesBase64".to_owned());
    };
    if let Err(err) = validate_segment(device, "device") {
        return refused(err.to_string());
    }
    if let Err(err) = validate_rel_path(rel_path) {
        return refused(err.to_string());
    }
    let bytes = match mneme_core::base64::decode(encoded) {
        Ok(b) => b,
        Err(msg) => return refused(format!("invalid base64: {msg}")),
    };
    if bytes.len() > MAX_PAYLOAD_BYTES {
        return refused(format!("payload exceeds {} bytes", MAX_PAYLOAD_BYTES));
    }
    let actual = sha256_hex(&bytes);
    if actual != expected_sha {
        return refused(format!(
            "sha256 mismatch: expected {expected_sha}, got {actual}"
        ));
    }
    let dest = store_dir.join(device).join(rel_path);
    if let Some(parent) = dest.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return refused(format!("create dir: {error}"));
    }
    if let Err(error) = std::fs::write(&dest, &bytes) {
        return refused(format!("write artifact: {error}"));
    }
    admitted(None, Vec::new(), Some(actual), None)
}

fn handle_list(store_dir: &Path) -> ExchangeResponse {
    let mut entries = Vec::new();
    let Ok(read_dir) = std::fs::read_dir(store_dir) else {
        return admitted(None, entries, None, None);
    };
    let mut devices: Vec<String> = read_dir
        .filter_map(Result::ok)
        .filter(|e| e.file_type().map(|ft| ft.is_dir()).unwrap_or(false))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    devices.sort();
    for device in devices {
        if validate_segment(&device, "device").is_err() {
            continue;
        }
        let dev_dir = store_dir.join(&device);
        let Ok(rels) = collect_relative_files(&dev_dir) else {
            continue;
        };
        for rel in rels {
            if entries.len() >= MAX_FILES_PER_SYNC {
                break;
            }
            if let Ok(bytes) = std::fs::read(dev_dir.join(&rel)) {
                entries.push(BundleEntry {
                    device: device.clone(),
                    rel_path: rel,
                    sha256: sha256_hex(&bytes),
                    bytes: bytes.len(),
                });
            }
        }
    }
    admitted(None, entries, None, None)
}

fn handle_get(req: &ExchangeRequest, store_dir: &Path) -> ExchangeResponse {
    let Some(device) = req.device.as_deref() else {
        return refused("missing device".to_owned());
    };
    let Some(rel_path) = req.rel_path.as_deref() else {
        return refused("missing relPath".to_owned());
    };
    if let Err(err) = validate_segment(device, "device") {
        return refused(err.to_string());
    }
    if let Err(err) = validate_rel_path(rel_path) {
        return refused(err.to_string());
    }
    let path = store_dir.join(device).join(rel_path);
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(error) => return refused(format!("artifact not found: {error}")),
    };
    let digest = sha256_hex(&bytes);
    if let Some(expected) = req.sha256.as_deref()
        && expected != digest
    {
        return refused(format!(
            "digest mismatch: expected {expected}, got {digest}"
        ));
    }
    admitted(
        None,
        Vec::new(),
        Some(digest),
        Some(mneme_core::base64::encode(&bytes)),
    )
}

fn send_request(socket: &Path, req: &ExchangeRequest) -> Result<ExchangeResponse, crate::CliError> {
    let mut stream = UnixStream::connect(socket).map_err(|error| {
        crate::CliError::Message(format!(
            "connect aspen socket {}: {error}",
            socket.display()
        ))
    })?;
    let mut encoded = serde_json::to_string(req)
        .map_err(|error| crate::CliError::Message(format!("encode request: {error}")))?;
    encoded.push('\n');
    stream
        .write_all(encoded.as_bytes())
        .and_then(|()| stream.flush())
        .map_err(|error| crate::CliError::Message(format!("write aspen socket: {error}")))?;

    let mut line = String::new();
    let mut reader = BufReader::new((&stream).take(MAX_FRAME_BYTES));
    let n = reader
        .read_line(&mut line)
        .map_err(|error| crate::CliError::Message(format!("read aspen socket: {error}")))?;
    if n == 0 {
        return Err(crate::CliError::Message(
            "aspen socket closed without response".to_owned(),
        ));
    }
    let resp: ExchangeResponse = serde_json::from_str(&line)
        .map_err(|error| crate::CliError::Message(format!("decode aspen response: {error}")))?;
    if resp.schema != ENVELOPE_SCHEMA {
        return Err(crate::CliError::Message(format!(
            "unexpected aspen response schema {:?}",
            resp.schema
        )));
    }
    Ok(resp)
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
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn validate_segment(seg: &str, label: &str) -> Result<(), crate::CliError> {
    if seg.is_empty()
        || seg.len() > 128
        || seg == "."
        || seg == ".."
        || !seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(crate::CliError::Message(format!(
            "invalid {label} identifier {seg:?}"
        )));
    }
    Ok(())
}

fn validate_rel_path(rel: &str) -> Result<(), crate::CliError> {
    if rel.is_empty() || rel.contains('\0') || rel.starts_with('/') || rel.starts_with('\\') {
        return Err(crate::CliError::Message(format!(
            "invalid relative path {rel:?}"
        )));
    }
    let path = Path::new(rel);
    let mut depth = 0_usize;
    for comp in path.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_str().ok_or_else(|| {
                    crate::CliError::Message(format!("non-utf8 path segment in {rel:?}"))
                })?;
                validate_segment(s, "path segment")?;
                depth += 1;
            }
            _ => {
                return Err(crate::CliError::Message(format!(
                    "disallowed path component in {rel:?}"
                )));
            }
        }
    }
    if depth == 0 || depth > 8 {
        return Err(crate::CliError::Message(format!(
            "path depth out of bounds in {rel:?}"
        )));
    }
    Ok(())
}

fn collect_relative_files(root: &Path) -> Result<Vec<String>, crate::CliError> {
    let mut results = Vec::new();
    if !root.exists() {
        return Ok(results);
    }
    let mut stack: Vec<(PathBuf, String)> = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = stack.pop() {
        let mut entries: Vec<std::fs::DirEntry> = std::fs::read_dir(&dir)
            .map_err(|error| crate::CliError::Message(format!("read {}: {error}", dir.display())))?
            .filter_map(Result::ok)
            .collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let name = entry.file_name().into_string().map_err(|_| {
                crate::CliError::Message("non-utf8 filename in exchange directory".to_owned())
            })?;
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let ft = entry.file_type().map_err(|error| {
                crate::CliError::Message(format!("file type for {rel}: {error}"))
            })?;
            if ft.is_dir() {
                stack.push((entry.path(), rel));
            } else if ft.is_file() {
                validate_rel_path(&rel)?;
                results.push(rel);
                if results.len() > MAX_FILES_PER_SYNC {
                    return Err(crate::CliError::Message(format!(
                        "exchange tree exceeds {MAX_FILES_PER_SYNC} files"
                    )));
                }
            }
        }
    }
    results.sort();
    Ok(results)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_and_bad_digests() {
        assert!(validate_rel_path("../escape.json").is_err());
        assert!(validate_rel_path("/abs/path.json").is_err());
        assert!(validate_rel_path("assets/abc/0.chunk").is_ok());

        let dir = tempfile::tempdir().expect("tempdir");
        let req = ExchangeRequest {
            schema: ENVELOPE_SCHEMA.to_owned(),
            op: "put-bundle".to_owned(),
            device: Some("dev-a".to_owned()),
            rel_path: Some("bundle.json".to_owned()),
            authority_refs: Vec::new(),
            sha256: Some("0".repeat(64)),
            bytes_base64: Some(mneme_core::base64::encode(b"tampered")),
        };
        let resp = process_request(&req, dir.path());
        assert_eq!(resp.decision, "refused");
        assert!(
            resp.detail
                .as_deref()
                .unwrap_or("")
                .contains("sha256 mismatch")
        );
    }
}
