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
//! startup by `--http-scope`, and only when its `Content-Type` media type
//! (parameters aside) is exactly `application/json`, compared without regard
//! to case; `GET /events` streams invalidation events as server-sent events
//! while the session still grants one of those scopes, rechecked after each
//! event's watchdog is armed and immediately before it is written;
//! `GET /health` reports only that the daemon is up.
//!
//! A generated token is published only after the listener is bound, in a
//! fresh file created exclusively (never through a symlink, mode `0600`) under
//! a name of its own (`token-<pid>-<random>.txt`) inside the daemon-owned
//! `0700` directory `<socket>.tokens/`, and the exact path is announced. No
//! existing file is ever overwritten, linked over or written to. The daemon
//! holds that directory open and creates, inspects and removes the token
//! relative to it; the file's device and inode are taken from its own
//! descriptor when it is created, that descriptor stays open until the token
//! is retired (so its inode cannot be reused meanwhile), and shutdown removes
//! the name only while it still refers to that file.

use sha2::Digest as _;

const MAX_CONNECTIONS: u32 = 64;
/// Bytes of a request head, its terminating blank line included.
pub(super) const MAX_HEADER_BYTES: usize = 16 * 1024;
pub(super) const MAX_HEADERS: usize = 64;
pub(super) const MAX_BODY_BYTES: usize = 1024 * 1024;
const MIN_TOKEN_CHARS: usize = 32;
/// Largest operator-supplied token file read.
const MAX_TOKEN_FILE_BYTES: u64 = 4 * 1024;
/// Suffix appended to the socket's file name to name its token directory.
const TOKEN_DIRECTORY_SUFFIX: &str = ".tokens";
/// The port a `Host` header may omit.
const DEFAULT_HTTP_PORT: u16 = 80;
/// The blank line ending a request head.
pub(super) const HEAD_END: &[u8] = b"\r\n\r\n";

/// Where the endpoint listens and which file holds its token.
pub(super) struct Endpoint {
    pub(super) address: std::net::SocketAddr,
    pub(super) token_file: std::path::PathBuf,
    pub(super) generated: Option<Generated>,
}

/// A token file this daemon created, withdrawn when dropped.
pub(super) struct Generated(super::server::Owned);

impl Generated {
    /// What a shutdown path needs to withdraw the token.
    pub(super) fn retirement(&self) -> super::server::Owned {
        self.0.clone()
    }
}

impl Drop for Generated {
    fn drop(&mut self) {
        self.0.withdraw();
    }
}

/// Shared state of the HTTP listener.
struct Listener {
    coordinator: std::sync::Arc<super::coordinator::Daemon>,
    scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
    policy: std::sync::Arc<super::capability::Policy>,
    tracer: Option<std::sync::Arc<mneme_cli::mcptrace::TraceLogger>>,
    token: [u8; 32],
    port: u16,
}

/// One parsed request.
pub(super) struct Request {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

/// A request refused before routing.
pub(super) struct Refusal {
    pub(super) status: u16,
    pub(super) detail: &'static str,
}

/// Start the endpoint when `--http` was given; the listener is bound before
/// any token file is written.
pub(super) fn start(
    args: &super::ServeArgs,
    coordinator: &std::sync::Arc<super::coordinator::Daemon>,
    policy: &std::sync::Arc<super::capability::Policy>,
    tracer: Option<&std::sync::Arc<mneme_cli::mcptrace::TraceLogger>>,
    (socket, ambient): (&std::path::Path, super::Ambient),
) -> Result<Option<Endpoint>, super::DaemonError> {
    let Some(address) = args.http else {
        return Ok(None);
    };
    if !address.ip().is_loopback() {
        return Err(super::DaemonError::new(
            "--http must name a loopback address",
        ));
    }
    debug_assert!(address.ip().is_loopback(), "http address is loopback");
    let scopes = endpoint_scopes(&args.http_scopes, coordinator)?;
    debug_assert!(!scopes.is_empty(), "endpoint has at least one scope");
    let listener = std::net::TcpListener::bind(address)
        .map_err(|error| super::DaemonError::new(format!("bind {address}: {error}")))?;
    let address = listener
        .local_addr()
        .map_err(|error| super::DaemonError::new(format!("local address: {error}")))?;
    let (token, token_file, generated) = match args.token_file.as_deref() {
        Some(path) => (read_token(path)?, path.to_path_buf(), None),
        None => {
            let (token, generated) = publish_token(socket, ambient.entropy)?;
            (token, generated.0.path().to_path_buf(), Some(generated))
        }
    };
    let http = std::sync::Arc::new(Listener {
        coordinator: std::sync::Arc::clone(coordinator),
        scopes,
        policy: std::sync::Arc::clone(policy),
        tracer: tracer.map(std::sync::Arc::clone),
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

fn endpoint_scopes(
    texts: &[String],
    coordinator: &super::coordinator::Daemon,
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
    debug_assert!(
        metadata.len() <= MAX_TOKEN_FILE_BYTES,
        "token file is bounded"
    );
    debug_assert!(
        metadata.file_type().is_file(),
        "token file is a regular file"
    );
    let mut bytes = Vec::new();
    (&file)
        .take(MAX_TOKEN_FILE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| failure(format!("read: {error}")))?;
    let text = String::from_utf8(bytes).map_err(|_| failure("is not UTF-8".to_owned()))?;
    let is_oversized = u64::try_from(text.len())
        .ok()
        .is_none_or(|length| length > MAX_TOKEN_FILE_BYTES);
    if is_oversized {
        return Err(failure("is too large to hold one token".to_owned()));
    }
    let token = text.trim().to_owned();
    if token.chars().count() < MIN_TOKEN_CHARS || token.chars().any(char::is_whitespace) {
        return Err(failure(format!(
            "must hold one token of at least {MIN_TOKEN_CHARS} characters"
        )));
    }
    debug_assert!(
        token.chars().count() >= MIN_TOKEN_CHARS,
        "token meets the minimum length"
    );
    Ok(token)
}

/// Create a fresh per-run token file, mode `0600`, in the daemon-owned
/// `<socket>.tokens/` directory.
///
/// The name (`token-<pid>-<random>.txt`) is new to this run and the file is
/// created exclusively without following a symlink, so nothing already there
/// is touched; its identity comes from the created descriptor itself.
fn publish_token(
    socket: &std::path::Path,
    entropy: super::Entropy,
) -> Result<(String, Generated), super::DaemonError> {
    use std::io::Write as _;
    let token = fresh_hex(entropy)?;
    debug_assert_eq!(token.len(), 64, "token is 32 random bytes as hex");
    let directory = token_directory(socket)?;
    let unique = fresh_hex(entropy)?;
    debug_assert_eq!(unique.len(), 64, "unique name is 32 random bytes as hex");
    let name = std::ffi::OsString::from(format!(
        "token-{}-{}.txt",
        std::process::id(),
        unique.get(..16).unwrap_or(&unique)
    ));
    let shown = directory.path().join(&name).display().to_string();
    let failure = |detail: String| super::DaemonError::new(format!("token file {shown}: {detail}"));
    let descriptor = rustix::fs::openat(
        directory.descriptor(),
        &name,
        rustix::fs::OFlags::WRONLY
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::EXCL
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_raw_mode(0o600),
    )
    .map_err(|error| failure(format!("create: {error}")))?;
    let mut file = std::fs::File::from(descriptor);
    let created = file
        .metadata()
        .map_err(|error| failure(format!("inspect: {error}")))?;
    debug_assert!(created.is_file(), "created token file is a regular file");
    let written = writeln!(file, "{token}").and_then(|()| file.sync_all());
    // From here a failure drops `generated`, which removes the file it created.
    let generated = Generated(super::server::Owned::new(
        &directory,
        name,
        &created,
        Some(file),
    ));
    written.map_err(|error| failure(format!("write: {error}")))?;
    Ok((token, generated))
}

/// The daemon-owned `0700` directory `<socket>.tokens/`, created when absent
/// and held open; an existing one must be private to this user.
fn token_directory(socket: &std::path::Path) -> Result<super::server::Private, super::DaemonError> {
    let mut name = socket
        .file_name()
        .ok_or_else(|| super::DaemonError::new("the socket path names no file"))?
        .to_owned();
    name.push(TOKEN_DIRECTORY_SUFFIX);
    let directory = socket.with_file_name(name);
    super::server::private_directory(&directory).map_err(|detail| {
        super::DaemonError::new(format!("token directory {}: {detail}", directory.display()))
    })
}

/// 32 fresh random bytes as lowercase hex.
fn fresh_hex(entropy: super::Entropy) -> Result<String, super::DaemonError> {
    let mut bytes = [0_u8; 32];
    entropy(&mut bytes)
        .map_err(|error| super::DaemonError::new(format!("token entropy: {error}")))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn accept(listener: &std::net::TcpListener, http: &std::sync::Arc<Listener>) {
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
        serve_connection(stream, slot, http);
    }
}

/// Serve one accepted connection on a thread of its own, holding `slot`.
fn serve_connection(
    stream: std::net::TcpStream,
    slot: super::server::Slot,
    http: &std::sync::Arc<Listener>,
) {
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

fn connection(mut stream: std::net::TcpStream, http: &Listener) {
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
    debug_assert!(
        names_endpoint(&request, http.port),
        "host names this endpoint"
    );
    if authorized(&request, &http.token) {
        debug_assert!(authorized(&request, &http.token), "request is authorized");
        if origin_refused(&request) {
            respond_text(&mut stream, 403, "origin is not one loopback origin");
            return;
        }
        route(stream, http, &request, watchdog);
    } else {
        debug_assert!(
            !authorized(&request, &http.token),
            "request is not authorized"
        );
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
    http: &Listener,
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
            events(stream, http, request);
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
    http: &Listener,
    request: &Request,
    deadline: &super::wire::Deadline,
) {
    debug_assert!(
        request.body.len() <= MAX_BODY_BYTES,
        "request body is bounded"
    );
    let is_json = header(request, "content-type").is_some_and(json_media_type);
    if !is_json {
        respond_text(stream, 415, "content type must be application/json");
        return;
    }
    debug_assert!(is_json, "content type is application/json");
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
    let capability = match capability_headers(request) {
        Ok(presented) => presented,
        Err(refusal) => {
            respond_text(stream, refusal.status, refusal.detail);
            return;
        }
    };
    if http.policy.is_required() && capability.is_none() {
        respond_text(stream, 403, "capability token required");
        return;
    }
    if capability.is_some()
        && !http.scopes.iter().any(|scope| {
            http.policy
                .authorize(
                    capability.as_ref(),
                    scope,
                    mneme_sync::CapabilityAuthority::ReadOnly,
                )
                .is_ok()
        })
    {
        respond_text(stream, 403, "capability token denied");
        return;
    }
    let clock = mneme_store::SystemClock;
    let binding = super::mcp::Binding {
        coordinator: &http.coordinator,
        scopes: &http.scopes,
        admitted: None,
        deadline,
        access: super::mcp::Access::ReadWrite,
        clock: &clock,
        policy: Some(&http.policy),
        capability: capability.as_ref(),
    };
    let trace_start = http
        .tracer
        .as_ref()
        .map(|_| mneme_cli::mcptrace::monotonic_nanos());
    let reply = super::mcp::handle(&binding, &message);
    let body = reply.frame.as_ref().map(serde_json::Value::to_string);
    let sent = match &body {
        Some(body) => send(stream, json_response(200, body)),
        None => send(stream, text_response(202, b"")),
    };
    drop(reply.fence);
    if let (Some(tracer), Some(start)) = (http.tracer.as_ref(), trace_start) {
        let elapsed = mneme_cli::mcptrace::elapsed_us(start);
        let fallback_scope = (http.scopes.len() == 1)
            .then(|| http.scopes.first().map(ToString::to_string))
            .flatten();
        tracer.record_exchange_on(
            mneme_eval::fleettrace::TraceTransport::Http,
            Some(&message),
            reply.frame.as_ref(),
            fallback_scope.as_deref(),
            elapsed,
        );
    }
    if let Err(error) = sent {
        eprintln!("mnemed: HTTP response: {error}");
    }
}

/// Whether a `Content-Type` value's media type, its parameters and optional
/// whitespace aside, is `application/json` (RFC 9110 §8.3.1).
pub(super) fn json_media_type(value: &str) -> bool {
    value
        .split(';')
        .next()
        .unwrap_or_default()
        .trim_matches(optional_whitespace)
        .eq_ignore_ascii_case("application/json")
}

/// Extract optional `X-Mneme-Capability` and `X-Mneme-Presenter` headers,
/// rejecting duplicate headers fail-closed.
fn capability_headers(request: &Request) -> Result<Option<super::capability::Presented>, Refusal> {
    let mut caps = request
        .headers
        .iter()
        .filter(|(name, _)| name == "x-mneme-capability");
    let cap_value = match (caps.next(), caps.next()) {
        (None, _) => None,
        (Some((_, value)), None) => Some(value.clone()),
        _ => {
            return Err(Refusal {
                status: 400,
                detail: "duplicate X-Mneme-Capability header",
            });
        }
    };
    let mut presenters = request
        .headers
        .iter()
        .filter(|(name, _)| name == "x-mneme-presenter");
    let presenter = match (presenters.next(), presenters.next()) {
        (None, _) => None,
        (Some((_, value)), None) => Some(value.clone()),
        _ => {
            return Err(Refusal {
                status: 400,
                detail: "duplicate X-Mneme-Presenter header",
            });
        }
    };
    match cap_value {
        Some(raw) => Ok(Some(super::capability::Presented { raw, presenter })),
        None if presenter.is_some() => Err(Refusal {
            status: 400,
            detail: "X-Mneme-Presenter requires X-Mneme-Capability",
        }),
        None => Ok(None),
    }
}

/// Whether the session and capability policy still grant one of the endpoint's scopes.
fn granted(http: &Listener, capability: Option<&super::capability::Presented>) -> bool {
    http.scopes.iter().any(|scope| {
        http.policy
            .authorize(capability, scope, mneme_sync::CapabilityAuthority::ReadOnly)
            .is_ok()
            && http.coordinator.admit(scope).is_ok()
    })
}

/// Stream invalidation events as server-sent events while the session still
/// grants one of the endpoint's scopes: every chunk, the first included, is
/// prepared and its watchdog armed first, and the grant is checked again
/// immediately before it is written; the peer's departure ends the stream
/// when a bounded event or keepalive write fails.
fn events(mut stream: std::net::TcpStream, http: &Listener, request: &Request) {
    let capability = match capability_headers(request) {
        Ok(presented) => presented,
        Err(refusal) => {
            respond_text(&mut stream, refusal.status, refusal.detail);
            return;
        }
    };
    let live = || {
        if granted(http, capability.as_ref()) {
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
    debug_assert!(!http.scopes.is_empty(), "endpoint has scopes");
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    let mut chunk =
        std::borrow::Cow::<'static, str>::Owned(format!("{head}event: ready\ndata: {ready}\n\n"));
    loop {
        debug_assert!(!chunk.is_empty(), "event chunk is non-empty");
        // Each event write is bounded by its own watchdog.
        let Ok(watchdog) = super::wire::Watchdog::arm(&stream) else {
            return;
        };
        if live().is_err() || super::wire::write_all(&mut stream, chunk.as_bytes()).is_err() {
            return;
        }
        drop(watchdog);
        chunk = match events.next(live) {
            super::events::Next::Event(event) => {
                std::borrow::Cow::Owned(format!("event: invalidate\ndata: {event}\n\n"))
            }
            super::events::Next::Keepalive => std::borrow::Cow::Borrowed(": keepalive\n\n"),
            // Dropped for falling behind or revoked: the client reconnects
            // (and is admitted again only while granted) and re-reads.
            super::events::Next::End(_) => return,
        };
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> Result<Request, Refusal> {
    let mut received = Vec::new();
    let head_end = read_head(stream, &mut received)?;
    debug_assert!(
        head_end <= received.len(),
        "head end is within the received bytes"
    );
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
    debug_assert!(headers.len() <= MAX_HEADERS, "header count is bounded");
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
pub(super) fn header_field(line: &str) -> Result<(String, String), Refusal> {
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
pub(super) fn head_end(received: &[u8], scanned: usize) -> Result<Option<usize>, Refusal> {
    let window = received.get(..MAX_HEADER_BYTES).unwrap_or(received);
    debug_assert!(window.len() <= MAX_HEADER_BYTES, "search window is bounded");
    let from = scanned
        .saturating_sub(HEAD_END.len().saturating_sub(1))
        .min(window.len());
    debug_assert!(from <= window.len(), "search start is within the window");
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

pub(super) fn request_line(line: &str) -> Result<(String, String), Refusal> {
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
    let length_bytes = content_length(request)?;
    if length_bytes > MAX_BODY_BYTES {
        return Err(Refusal {
            status: 413,
            detail: "request body is too large",
        });
    }
    debug_assert!(length_bytes <= MAX_BODY_BYTES, "body length is bounded");
    let mut body = already
        .get(..length_bytes.min(already.len()))
        .unwrap_or_default()
        .to_vec();
    while body.len() < length_bytes {
        let mut chunk = vec![0_u8; length_bytes.saturating_sub(body.len()).min(64 * 1024)];
        let read = super::wire::read_some(stream, &mut chunk).map_err(|_| Refusal {
            status: 408,
            detail: "request deadline expired",
        })?;
        if read.is_empty() {
            return Err(bad_request());
        }
        body.extend_from_slice(read);
    }
    debug_assert_eq!(body.len(), length_bytes, "body holds the declared length");
    Ok(body)
}

/// The one declared body length; POST must declare it.
pub(super) fn content_length(request: &Request) -> Result<usize, Refusal> {
    let mut declared = request
        .headers
        .iter()
        .filter(|(name, _)| name == "content-length");
    match (declared.next(), declared.next()) {
        (None, _) if request.method == "POST" => {
            debug_assert!(
                header(request, "content-length").is_none(),
                "no content-length was declared"
            );
            Err(Refusal {
                status: 411,
                detail: "Content-Length is required",
            })
        }
        (None, _) => Ok(0),
        (Some((_, value)), None) if value.bytes().all(|byte| byte.is_ascii_digit()) => {
            debug_assert!(
                value.bytes().all(|byte| byte.is_ascii_digit()),
                "declared length is decimal digits"
            );
            value.parse().map_err(|_| Refusal {
                status: 413,
                detail: "request body is too large",
            })
        }
        _ => Err(bad_request()),
    }
}

pub(super) fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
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
    debug_assert_eq!(
        request
            .headers
            .iter()
            .filter(|(name, _)| name == "authorization")
            .count(),
        1,
        "exactly one authorization header"
    );
    let Some(token) = value.strip_prefix("Bearer ") else {
        return false;
    };
    debug_assert!(
        token.len() <= value.len(),
        "bearer token is a suffix of the header"
    );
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
        debug_assert!(close < text.len(), "closing bracket is inside the text");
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
        Some(digits) => {
            let parsed = parse_port(digits)?;
            debug_assert!(
                (1..=5).contains(&digits.len()),
                "declared port has one to five digits"
            );
            Some(parsed)
        }
    };
    (!host.is_empty()).then_some((host, port))
}

/// A decimal port of one to five digits within `u16`.
fn parse_port(digits: &str) -> Option<u16> {
    let is_decimal =
        (1..=5).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit());
    is_decimal.then(|| digits.parse().ok()).flatten()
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

pub(super) fn bad_request() -> Refusal {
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

pub(super) fn reason(status: u16) -> &'static str {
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
