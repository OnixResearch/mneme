//! Authenticated loopback Streamable HTTP MCP endpoint.
//!
//! Only a loopback address is accepted. Every request must name this
//! endpoint in exactly one `Host` header (a loopback host and the bound
//! port), may carry at most one `Origin`, which must be a well-formed
//! loopback origin (DNS-rebinding defense), and, `/health` included, must
//! present the bearer token; the token is compared through SHA-256 digests
//! with no early exit. Header field names must be RFC 9110 tokens and only
//! optional whitespace (SP, HTAB) is trimmed from values, so a malformed
//! security header is refused rather than normalized. Requests are bounded
//! (header bytes with the blank line counted, header count,
//! `Content-Length`, one overall deadline) and refused when chunked.
//! `POST /mcp` answers one JSON-RPC message within the scopes fixed at
//! startup by `--http-scope`; `GET /events` streams invalidation events as
//! server-sent events while the session still grants one of those scopes,
//! rechecked before every event is written; `GET /health` reports only that
//! the daemon is up.
//!
//! A generated token is published only after the listener is bound, by
//! linking a complete private file into place; a file already at its name is
//! replaced only when the socket's startup lock records it as this socket
//! name's earlier generated token, and is otherwise refused and left alone.

use sha2::Digest as _;

const MAX_CONNECTIONS: u32 = 64;
/// Bytes of a request head, its terminating blank line included.
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MIN_TOKEN_CHARS: usize = 32;
/// Largest operator-supplied token file read.
const MAX_TOKEN_FILE_BYTES: u64 = 4 * 1024;
/// Suffix appended to the socket's file name to name its generated token.
const TOKEN_FILE_SUFFIX: &str = ".http-token";
/// What the startup lock records about the generated token it published.
const TOKEN_RECORD: &str = "mnemed-http-token";
/// Largest startup-lock record read.
const MAX_RECORD_BYTES: usize = 256;
/// The port a `Host` header may omit.
const DEFAULT_HTTP_PORT: u16 = 80;
/// The blank line ending a request head.
const HEAD_END: &[u8] = b"\r\n\r\n";

/// Where the endpoint listens and which file holds its token.
pub(super) struct Endpoint {
    pub(super) address: std::net::SocketAddr,
    pub(super) token_file: std::path::PathBuf,
    pub(super) generated: Option<Generated>,
}

/// A token file this daemon published, withdrawn when dropped.
pub(super) struct Generated(Retirement);

/// How to withdraw a published token file: only while it is still the file
/// that was published.
#[derive(Clone)]
pub(super) struct Retirement {
    path: std::path::PathBuf,
    device: u64,
    inode: u64,
}

impl Generated {
    /// What a shutdown path needs to withdraw the token.
    pub(super) fn retirement(&self) -> Retirement {
        self.0.clone()
    }
}

impl Drop for Generated {
    fn drop(&mut self) {
        self.0.withdraw();
    }
}

impl Retirement {
    /// Remove the published token unless something else now holds its name.
    pub(super) fn withdraw(&self) {
        use std::os::unix::fs::MetadataExt as _;
        let published = std::fs::symlink_metadata(&self.path)
            .is_ok_and(|metadata| (metadata.dev(), metadata.ino()) == (self.device, self.inode));
        if published && let Err(error) = std::fs::remove_file(&self.path) {
            eprintln!("mnemed: remove token file: {error}");
        }
    }
}

/// Shared state of the HTTP listener.
struct Http {
    coordinator: std::sync::Arc<super::coordinator::Coordinator>,
    scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
    token: [u8; 32],
    port: u16,
}

/// One parsed request.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// A request refused before routing.
struct Refusal {
    status: u16,
    detail: &'static str,
}

/// Start the endpoint when `--http` was given; the listener is bound before
/// any token file is written.
pub(super) fn start(
    args: &super::ServeArgs,
    coordinator: &std::sync::Arc<super::coordinator::Coordinator>,
    (socket, lock): (&std::path::Path, &std::fs::File),
) -> Result<Option<Endpoint>, super::DaemonError> {
    let Some(address) = args.http else {
        return Ok(None);
    };
    if !address.ip().is_loopback() {
        return Err(super::DaemonError::new(
            "--http must name a loopback address",
        ));
    }
    let scopes = http_scopes(&args.http_scopes, coordinator)?;
    let listener = std::net::TcpListener::bind(address)
        .map_err(|error| super::DaemonError::new(format!("bind {address}: {error}")))?;
    let address = listener
        .local_addr()
        .map_err(|error| super::DaemonError::new(format!("local address: {error}")))?;
    let (token, token_file, generated) = match args.token_file.as_deref() {
        Some(path) => (read_token(path)?, path.to_path_buf(), None),
        None => {
            let (token, generated) = publish_token(socket, lock)?;
            (token, generated.0.path.clone(), Some(generated))
        }
    };
    let http = std::sync::Arc::new(Http {
        coordinator: std::sync::Arc::clone(coordinator),
        scopes,
        token: sha2::Sha256::digest(token.as_bytes()).into(),
        port: address.port(),
    });
    let _listener = std::thread::Builder::new()
        .name("mnemed-http".to_owned())
        .spawn(move || accept(&listener, &http))
        .map_err(|error| super::DaemonError::new(format!("start HTTP listener: {error}")))?;
    Ok(Some(Endpoint {
        address,
        token_file,
        generated,
    }))
}

fn http_scopes(
    texts: &[String],
    coordinator: &super::coordinator::Coordinator,
) -> Result<std::collections::BTreeSet<mneme_core::ScopeId>, super::DaemonError> {
    if texts.is_empty() {
        return Err(super::DaemonError::new(
            "--http needs at least one --http-scope",
        ));
    }
    let mut scopes = std::collections::BTreeSet::new();
    for text in texts {
        let scope = super::parse_scope(text)?;
        coordinator.admit(&scope).map_err(|_| {
            super::DaemonError::new(format!("--http-scope {text} is not granted by the session"))
        })?;
        scopes.insert(scope);
    }
    Ok(scopes)
}

/// Read the operator's token file through one descriptor.
///
/// The file is opened once without following a final symlink and without
/// blocking on a special file; type, owner, mode and size are checked on that
/// descriptor, and the read is bounded, so the bytes accepted are the bytes of
/// the object whose permissions passed.
fn read_token(path: &std::path::Path) -> Result<String, super::DaemonError> {
    use std::io::Read as _;
    use std::os::unix::fs::MetadataExt as _;
    let failure = |detail: String| {
        super::DaemonError::new(format!("token file {}: {detail}", path.display()))
    };
    let descriptor = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDONLY
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::NONBLOCK
            | rustix::fs::OFlags::NOCTTY
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )
    .map_err(|error| failure(format!("open: {error}")))?;
    let file = std::fs::File::from(descriptor);
    let metadata = file
        .metadata()
        .map_err(|error| failure(format!("inspect: {error}")))?;
    let refusal = if !metadata.file_type().is_file() {
        Some("must be a regular file")
    } else if metadata.uid() != rustix::process::getuid().as_raw() {
        Some("must be owned by the daemon user")
    } else if metadata.mode() & 0o077 != 0 {
        Some("must not be accessible by group or others")
    } else if metadata.len() > MAX_TOKEN_FILE_BYTES {
        Some("is too large to hold one token")
    } else {
        None
    };
    if let Some(detail) = refusal {
        return Err(failure(detail.to_owned()));
    }
    let mut bytes = Vec::new();
    (&file)
        .take(MAX_TOKEN_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| failure(format!("read: {error}")))?;
    let text = String::from_utf8(bytes).map_err(|_| failure("is not UTF-8".to_owned()))?;
    if text.len() as u64 > MAX_TOKEN_FILE_BYTES {
        return Err(failure("is too large to hold one token".to_owned()));
    }
    let token = text.trim().to_owned();
    if token.chars().count() < MIN_TOKEN_CHARS || token.chars().any(char::is_whitespace) {
        return Err(failure(format!(
            "must hold one token of at least {MIN_TOKEN_CHARS} characters"
        )));
    }
    Ok(token)
}

/// Publish a fresh per-run token beside the socket, mode `0600`.
///
/// The file is named after the socket (`<socket>.http-token`), whose startup
/// lock this daemon holds. The token is written and synced to a new private
/// file first and then linked into place, so it appears whole or not at all.
/// A file already at that name is replaced only when the startup lock records
/// it (by device and inode, still a private regular file of this user) as the
/// token an earlier run of this socket name published; anything else there is
/// refused and left untouched.
fn publish_token(
    socket: &std::path::Path,
    lock: &std::fs::File,
) -> Result<(String, Generated), super::DaemonError> {
    use std::os::unix::fs::MetadataExt as _;
    let token = fresh_hex()?;
    let mut name = socket
        .file_name()
        .ok_or_else(|| super::DaemonError::new("the socket path names no file"))?
        .to_owned();
    name.push(TOKEN_FILE_SUFFIX);
    let path = socket.with_file_name(&name);
    let shown = path.display().to_string();
    let failure = |detail: String| super::DaemonError::new(format!("token file {shown}: {detail}"));
    name.push(format!(".{}.tmp", fresh_hex()?));
    let staged = socket.with_file_name(name);
    stage(&staged, &token).map_err(|error| failure(format!("stage: {error}")))?;
    let linked = link_into_place(&staged, &path, lock);
    match std::fs::remove_file(&staged) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            eprintln!("mnemed: remove staged token file: {error}");
        }
        _ => {}
    }
    linked.map_err(failure)?;
    let metadata =
        std::fs::symlink_metadata(&path).map_err(|error| failure(format!("inspect: {error}")))?;
    let generated = Generated(Retirement {
        path,
        device: metadata.dev(),
        inode: metadata.ino(),
    });
    record(lock, &generated.0).map_err(|error| failure(format!("record: {error}")))?;
    Ok((token, generated))
}

/// 32 fresh random bytes as lowercase hex.
fn fresh_hex() -> Result<String, super::DaemonError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| super::DaemonError::new(format!("token entropy: {error}")))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Write `token` to a new private file at `staged` and sync it.
fn stage(staged: &std::path::Path, token: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(staged)?;
    writeln!(file, "{token}").and_then(|()| file.sync_all())
}

/// Link the staged token to `path`, replacing only this socket name's
/// recorded earlier token.
fn link_into_place(
    staged: &std::path::Path,
    path: &std::path::Path,
    lock: &std::fs::File,
) -> Result<(), String> {
    match std::fs::hard_link(staged, path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            if recorded_earlier_token(path, lock) {
                std::fs::rename(staged, path).map_err(|error| format!("replace: {error}"))
            } else {
                Err("exists and is not a token this daemon published; \
                     remove it or pass --token-file"
                    .to_owned())
            }
        }
        Err(error) => Err(format!("publish: {error}")),
    }
}

/// Whether `path` is the private regular file the startup lock records as
/// this socket name's earlier generated token.
fn recorded_earlier_token(path: &std::path::Path, lock: &std::fs::File) -> bool {
    use std::os::unix::fs::{FileExt as _, MetadataExt as _};
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return false;
    };
    let private = metadata.file_type().is_file()
        && metadata.uid() == rustix::process::getuid().as_raw()
        && metadata.mode() & 0o777 == 0o600;
    let mut buffer = [0_u8; MAX_RECORD_BYTES];
    let Ok(read) = lock.read_at(&mut buffer, 0) else {
        return false;
    };
    let expected = format!("{TOKEN_RECORD} {} {}\n", metadata.dev(), metadata.ino());
    private && buffer.get(..read) == Some(expected.as_bytes())
}

/// Record the published token's identity in the startup lock.
fn record(lock: &std::fs::File, published: &Retirement) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt as _;
    let line = format!("{TOKEN_RECORD} {} {}\n", published.device, published.inode);
    lock.set_len(0)?;
    lock.write_all_at(line.as_bytes(), 0)?;
    lock.sync_data()
}

fn accept(listener: &std::net::TcpListener, http: &std::sync::Arc<Http>) {
    let slots = super::server::Slots::new(MAX_CONNECTIONS);
    for incoming in listener.incoming() {
        let mut stream = match incoming {
            Ok(stream) => stream,
            Err(error) => {
                eprintln!("mnemed: HTTP accept: {error}");
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            }
        };
        let Some(slot) = slots.acquire() else {
            respond_text(&mut stream, 503, "too many connections");
            continue;
        };
        let http = std::sync::Arc::clone(http);
        let spawned = std::thread::Builder::new()
            .name("mnemed-http-connection".to_owned())
            .spawn(move || {
                let _slot = slot;
                connection(stream, &http);
            });
        if let Err(error) = spawned {
            eprintln!("mnemed: HTTP connection thread: {error}");
        }
    }
}

fn connection(mut stream: std::net::TcpStream, http: &Http) {
    let watchdog = match super::wire::Watchdog::arm(&stream) {
        Ok(watchdog) => watchdog,
        Err(error) => {
            eprintln!("mnemed: HTTP {error}");
            return;
        }
    };
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(refusal) => {
            respond_text(&mut stream, refusal.status, refusal.detail);
            return;
        }
    };
    if !names_endpoint(&request, http.port) {
        respond_text(&mut stream, 421, "host is not this endpoint");
        return;
    }
    if authorized(&request, &http.token) {
        if origin_refused(&request) {
            respond_text(&mut stream, 403, "origin is not one loopback origin");
            return;
        }
        route(stream, http, &request, watchdog);
    } else {
        respond(
            &mut stream,
            Response {
                status: 401,
                content_type: "text/plain",
                extra: "WWW-Authenticate: Bearer\r\n",
                body: b"unauthorized\n",
            },
        );
    }
}

/// Answer one authorized request; the watchdog bounds it unless it streams.
fn route(
    mut stream: std::net::TcpStream,
    http: &Http,
    request: &Request,
    watchdog: super::wire::Watchdog,
) {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/health") => {
            respond_json(&mut stream, 200, &serde_json::json!({ "status": "ok" }));
        }
        ("POST", "/mcp") => mcp(&mut stream, http, request, &watchdog.deadline()),
        ("GET", "/events") => {
            drop(watchdog);
            events(stream, http);
        }
        (_, "/health" | "/mcp" | "/events") => respond_text(&mut stream, 405, "method not allowed"),
        _ => respond_text(&mut stream, 404, "not found"),
    }
}

/// Answer one JSON-RPC message; its fence is released only after the
/// response has been written, and before anything is logged, so a blocked
/// log pipe can never extend it.
fn mcp(
    stream: &mut std::net::TcpStream,
    http: &Http,
    request: &Request,
    deadline: &super::wire::Deadline,
) {
    let json = header(request, "content-type")
        .is_some_and(|value| value.to_ascii_lowercase().starts_with("application/json"));
    if !json {
        respond_text(stream, 415, "content type must be application/json");
        return;
    }
    let message = std::str::from_utf8(&request.body)
        .map_err(|error| error.to_string())
        .and_then(super::protocol::parse_unique);
    let Ok(message) = message else {
        let frame = super::mcp::error_frame(
            &serde_json::Value::Null,
            super::mcp::PARSE_ERROR,
            "parse error",
        );
        respond_json(stream, 400, &frame);
        return;
    };
    let binding = super::mcp::Binding {
        coordinator: &http.coordinator,
        scopes: &http.scopes,
        deadline,
    };
    let reply = super::mcp::handle(&binding, &message);
    let body = reply.frame.as_ref().map(serde_json::Value::to_string);
    let sent = match &body {
        Some(body) => send(stream, json_response(200, body)),
        None => send(stream, text_response(202, b"")),
    };
    drop(reply.fence);
    if let Err(error) = sent {
        eprintln!("mnemed: HTTP response: {error}");
    }
}

/// Whether the session still grants one of the endpoint's scopes.
fn granted(http: &Http) -> bool {
    http.scopes
        .iter()
        .any(|scope| http.coordinator.admit(scope).is_ok())
}

/// Stream invalidation events as server-sent events while the session still
/// grants one of the endpoint's scopes, checked again immediately before every
/// write (the first included); the peer's departure ends the stream when a
/// bounded event or keepalive write fails.
fn events(mut stream: std::net::TcpStream, http: &Http) {
    let live = || {
        if granted(http) {
            Ok(())
        } else {
            Err("no endpoint scope is granted")
        }
    };
    if live().is_err() {
        respond_text(&mut stream, 403, "no endpoint scope is granted");
        return;
    }
    let Some((events, ready)) = http.coordinator.subscribe() else {
        respond_text(&mut stream, 503, "too many subscribers");
        return;
    };
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    let mut chunk = format!("{head}event: ready\ndata: {ready}\n\n");
    loop {
        if live().is_err() {
            return;
        }
        // Each event write is bounded by its own watchdog.
        let written = super::wire::Watchdog::arm(&stream)
            .and_then(|_watchdog| super::wire::write_all(&mut stream, chunk.as_bytes()));
        if written.is_err() {
            return;
        }
        chunk = match events.next(live) {
            super::events::Next::Event(event) => format!("event: invalidate\ndata: {event}\n\n"),
            super::events::Next::Keepalive => ": keepalive\n\n".to_owned(),
            // Dropped for falling behind or revoked: the client reconnects
            // (and is admitted again only while granted) and re-reads.
            super::events::Next::End(_) => return,
        };
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> Result<Request, Refusal> {
    let mut received = Vec::new();
    let head_end = read_head(stream, &mut received)?;
    let head = std::str::from_utf8(&received[..head_end]).map_err(|_| bad_request())?;
    let mut lines = head.split("\r\n");
    let (method, path) = request_line(lines.next().unwrap_or_default())?;
    let mut headers = Vec::new();
    for line in lines.filter(|line| !line.is_empty()) {
        if headers.len() >= MAX_HEADERS {
            return Err(Refusal {
                status: 431,
                detail: "too many headers",
            });
        }
        headers.push(header_field(line)?);
    }
    let mut request = Request {
        method,
        path,
        headers,
        body: Vec::new(),
    };
    let already = received
        .get(head_end.saturating_add(HEAD_END.len())..)
        .unwrap_or_default();
    request.body = read_body(stream, &request, already)?;
    Ok(request)
}

/// One `name: value` field.
///
/// The name must be an RFC 9110 token, so whitespace before the colon is
/// refused; only optional whitespace (SP and HTAB) is trimmed from the value,
/// which may hold no other control character.
fn header_field(line: &str) -> Result<(String, String), Refusal> {
    let (name, value) = line.split_once(':').ok_or_else(bad_request)?;
    if name.is_empty() || !name.bytes().all(token_byte) {
        return Err(bad_request());
    }
    let value = value.trim_matches(optional_whitespace);
    if value
        .bytes()
        .any(|byte| byte.is_ascii_control() && byte != b'\t')
    {
        return Err(bad_request());
    }
    Ok((name.to_ascii_lowercase(), value.to_owned()))
}

/// Whether `byte` may appear in an RFC 9110 token.
fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte)
}

/// HTTP optional whitespace: SP and HTAB, nothing else.
fn optional_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t')
}

/// Read until the blank line ending the head; the index where it starts.
fn read_head(stream: &mut std::net::TcpStream, received: &mut Vec<u8>) -> Result<usize, Refusal> {
    let mut scanned: usize = 0;
    loop {
        if let Some(end) = head_end(received, scanned)? {
            return Ok(end);
        }
        scanned = received.len();
        let mut chunk = [0_u8; 4096];
        let read = super::wire::read_some(stream, &mut chunk).map_err(|_| Refusal {
            status: 408,
            detail: "request deadline expired",
        })?;
        if read.is_empty() {
            return Err(bad_request());
        }
        received.extend_from_slice(read);
    }
}

/// Where the head in `received` ends (the index its blank line starts at),
/// searching from `scanned` less the bytes a blank line split across reads
/// can occupy.
///
/// Only the first [`MAX_HEADER_BYTES`] bytes are searched, the blank line
/// included, so whether a head fits depends on its bytes alone, never on how
/// they were split across reads.
fn head_end(received: &[u8], scanned: usize) -> Result<Option<usize>, Refusal> {
    let window = received.get(..MAX_HEADER_BYTES).unwrap_or(received);
    let from = scanned
        .saturating_sub(HEAD_END.len().saturating_sub(1))
        .min(window.len());
    let unscanned = window.get(from..).unwrap_or_default();
    if let Some(offset) = unscanned
        .windows(HEAD_END.len())
        .position(|candidate| candidate == HEAD_END)
    {
        return Ok(Some(from.saturating_add(offset)));
    }
    if received.len() >= MAX_HEADER_BYTES {
        return Err(Refusal {
            status: 431,
            detail: "request head is too large",
        });
    }
    Ok(None)
}

fn request_line(line: &str) -> Result<(String, String), Refusal> {
    let mut parts = line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad_request());
    };
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(bad_request());
    }
    let path = target.split('?').next().unwrap_or_default();
    Ok((method.to_owned(), path.to_owned()))
}

fn read_body(
    stream: &mut std::net::TcpStream,
    request: &Request,
    already: &[u8],
) -> Result<Vec<u8>, Refusal> {
    if header(request, "transfer-encoding").is_some() {
        return Err(Refusal {
            status: 501,
            detail: "chunked request bodies are not supported",
        });
    }
    let length = content_length(request)?;
    if length > MAX_BODY_BYTES {
        return Err(Refusal {
            status: 413,
            detail: "request body is too large",
        });
    }
    let mut body = already
        .get(..length.min(already.len()))
        .unwrap_or_default()
        .to_vec();
    while body.len() < length {
        let mut chunk = vec![0_u8; (length - body.len()).min(64 * 1024)];
        let read = super::wire::read_some(stream, &mut chunk).map_err(|_| Refusal {
            status: 408,
            detail: "request deadline expired",
        })?;
        if read.is_empty() {
            return Err(bad_request());
        }
        body.extend_from_slice(read);
    }
    Ok(body)
}

/// The one declared body length; POST must declare it.
fn content_length(request: &Request) -> Result<usize, Refusal> {
    let mut declared = request
        .headers
        .iter()
        .filter(|(name, _)| name == "content-length");
    match (declared.next(), declared.next()) {
        (None, _) if request.method == "POST" => Err(Refusal {
            status: 411,
            detail: "Content-Length is required",
        }),
        (None, _) => Ok(0),
        (Some((_, value)), None) if value.bytes().all(|byte| byte.is_ascii_digit()) => {
            value.parse().map_err(|_| Refusal {
                status: 413,
                detail: "request body is too large",
            })
        }
        _ => Err(bad_request()),
    }
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(header, _)| header == name)
        .map(|(_, value)| value.as_str())
}

/// Whether exactly one `Authorization: Bearer` header carries the token.
fn authorized(request: &Request, expected: &[u8; 32]) -> bool {
    let mut values = request
        .headers
        .iter()
        .filter(|(name, _)| name == "authorization");
    let (Some((_, value)), None) = (values.next(), values.next()) else {
        return false;
    };
    let Some(token) = value.strip_prefix("Bearer ") else {
        return false;
    };
    let presented: [u8; 32] =
        sha2::Sha256::digest(token.trim_matches(optional_whitespace).as_bytes()).into();
    presented
        .iter()
        .zip(expected)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

/// Whether exactly one `Host` header names a loopback host and this port.
///
/// A request for another name that happens to resolve here (DNS
/// rebinding) is refused; a port may be omitted only when it is 80.
fn names_endpoint(request: &Request, port: u16) -> bool {
    let mut hosts = request.headers.iter().filter(|(name, _)| name == "host");
    let (Some((_, value)), None) = (hosts.next(), hosts.next()) else {
        return false;
    };
    authority(value).is_some_and(|(host, given)| {
        loopback_host(host) && given.map_or(port == DEFAULT_HTTP_PORT, |given| given == port)
    })
}

/// Whether a browser origin is present and is anything but one well-formed
/// loopback origin: duplicates, `null`, non-HTTP schemes, paths, user info,
/// invalid ports and non-loopback hosts are all refused.
fn origin_refused(request: &Request) -> bool {
    let mut origins = request.headers.iter().filter(|(name, _)| name == "origin");
    match (origins.next(), origins.next()) {
        (None, _) => false,
        (Some((_, origin)), None) => {
            let authority_text = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"));
            !authority_text
                .and_then(authority)
                .is_some_and(|(host, _)| loopback_host(host))
        }
        _ => true,
    }
}

/// Split `host[:port]`, with an IPv6 host bracketed (`[::1]` or
/// `[::1]:8080`); `None` when malformed.
fn authority(text: &str) -> Option<(&str, Option<u16>)> {
    let (host, port) = if text.starts_with('[') {
        let close = text.find(']')?;
        let (host, after) = text.split_at(close.saturating_add(1));
        let port = match after {
            "" => None,
            _ => Some(after.strip_prefix(':')?),
        };
        (host, port)
    } else {
        match text.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (text, None),
        }
    };
    let port = match port {
        None => None,
        Some(digits) => Some(parse_port(digits)?),
    };
    (!host.is_empty()).then_some((host, port))
}

/// A decimal port of one to five digits within `u16`.
fn parse_port(digits: &str) -> Option<u16> {
    let decimal =
        (1..=5).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit());
    decimal.then(|| digits.parse().ok()).flatten()
}

/// Whether `host` is `localhost`, an IPv4 loopback address, or a bracketed
/// IPv6 loopback address.
fn loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    if let Some(inner) = host
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return inner
            .parse::<std::net::Ipv6Addr>()
            .is_ok_and(|address| address.is_loopback());
    }
    host.parse::<std::net::Ipv4Addr>()
        .is_ok_and(|address| address.is_loopback())
}

fn bad_request() -> Refusal {
    Refusal {
        status: 400,
        detail: "malformed request",
    }
}

/// One complete response.
struct Response<'a> {
    status: u16,
    content_type: &'a str,
    extra: &'a str,
    body: &'a [u8],
}

fn respond_json(stream: &mut std::net::TcpStream, status: u16, value: &serde_json::Value) {
    let body = value.to_string();
    respond(stream, json_response(status, &body));
}

fn respond_text(stream: &mut std::net::TcpStream, status: u16, detail: &str) {
    let body = if detail.is_empty() {
        String::new()
    } else {
        format!("{detail}\n")
    };
    respond(stream, text_response(status, body.as_bytes()));
}

fn json_response(status: u16, body: &str) -> Response<'_> {
    Response {
        status,
        content_type: "application/json",
        extra: "",
        body: body.as_bytes(),
    }
}

fn text_response(status: u16, body: &[u8]) -> Response<'_> {
    Response {
        status,
        content_type: "text/plain",
        extra: "",
        body,
    }
}

/// Send one response, reporting a failure.
fn respond(stream: &mut std::net::TcpStream, response: Response<'_>) {
    if let Err(error) = send(stream, response) {
        eprintln!("mnemed: HTTP response: {error}");
    }
}

/// Send one response under its own watchdog.
fn send(stream: &mut std::net::TcpStream, response: Response<'_>) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{}\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len(),
        response.extra,
    );
    // Head and body are written separately so the body is never copied.
    super::wire::Watchdog::arm(stream).and_then(|_watchdog| {
        super::wire::write_all(stream, head.as_bytes())?;
        super::wire::write_all(stream, response.body)
    })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        _ => "Service Unavailable",
    }
}

#[cfg(test)]
#[path = "http/tests.rs"]
mod tests;
