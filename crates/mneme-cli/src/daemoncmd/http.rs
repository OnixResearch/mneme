//! Authenticated loopback Streamable HTTP MCP endpoint.
//!
//! Only a loopback address is accepted, and every request, `/health`
//! included, must present the bearer token; the token is compared through
//! SHA-256 digests in constant time. Requests are bounded (header bytes,
//! header count, `Content-Length`, one overall deadline) and refused when
//! chunked. `POST /mcp` answers one JSON-RPC message within the scopes fixed
//! at startup by `--http-scope`; `GET /events` streams invalidation events as
//! server-sent events; `GET /health` reports only that the daemon is up.

use sha2::Digest as _;

const MAX_CONNECTIONS: u32 = 64;
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MIN_TOKEN_CHARS: usize = 32;
const TOKEN_FILE_NAME: &str = "mnemed-http.token";

/// Where the endpoint listens and which file holds its token.
pub(super) struct Endpoint {
    pub(super) address: std::net::SocketAddr,
    pub(super) token_file: std::path::PathBuf,
}

/// Shared state of the HTTP listener.
struct Http {
    coordinator: std::sync::Arc<super::coordinator::Coordinator>,
    scopes: std::collections::BTreeSet<mneme_core::ScopeId>,
    token: [u8; 32],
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

/// Start the endpoint when `--http` was given.
pub(super) fn start(
    args: &super::ServeArgs,
    coordinator: &std::sync::Arc<super::coordinator::Coordinator>,
    socket: &std::path::Path,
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
    let (token, token_file) = match args.token_file.as_deref() {
        Some(path) => (read_token(path)?, path.to_path_buf()),
        None => generate_token(socket)?,
    };
    let listener = std::net::TcpListener::bind(address)
        .map_err(|error| super::DaemonError::new(format!("bind {address}: {error}")))?;
    let address = listener
        .local_addr()
        .map_err(|error| super::DaemonError::new(format!("local address: {error}")))?;
    let http = std::sync::Arc::new(Http {
        coordinator: std::sync::Arc::clone(coordinator),
        scopes,
        token: sha2::Sha256::digest(token.as_bytes()).into(),
    });
    let _listener = std::thread::Builder::new()
        .name("mnemed-http".to_owned())
        .spawn(move || accept(&listener, &http))
        .map_err(|error| super::DaemonError::new(format!("start HTTP listener: {error}")))?;
    Ok(Some(Endpoint {
        address,
        token_file,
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

fn read_token(path: &std::path::Path) -> Result<String, super::DaemonError> {
    use std::os::unix::fs::MetadataExt as _;
    let failure = |detail: String| {
        super::DaemonError::new(format!("token file {}: {detail}", path.display()))
    };
    let metadata = std::fs::metadata(path).map_err(|error| failure(error.to_string()))?;
    if metadata.mode() & 0o077 != 0 {
        return Err(failure(
            "must not be readable by group or others".to_owned(),
        ));
    }
    let text = std::fs::read_to_string(path).map_err(|error| failure(error.to_string()))?;
    let token = text.trim().to_owned();
    if token.chars().count() < MIN_TOKEN_CHARS || token.chars().any(char::is_whitespace) {
        return Err(failure(format!(
            "must hold one token of at least {MIN_TOKEN_CHARS} characters"
        )));
    }
    Ok(token)
}

/// Write a fresh per-run token beside the socket, mode `0600`.
fn generate_token(
    socket: &std::path::Path,
) -> Result<(String, std::path::PathBuf), super::DaemonError> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| super::DaemonError::new(format!("token entropy: {error}")))?;
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = socket.with_file_name(TOKEN_FILE_NAME);
    let failure = |error: std::io::Error| {
        super::DaemonError::new(format!("token file {}: {error}", path.display()))
    };
    match std::fs::remove_file(&path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(failure(error)),
        _ => {}
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(failure)?;
    writeln!(file, "{token}")
        .and_then(|()| file.sync_all())
        .map_err(failure)?;
    Ok((token, path))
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
    if authorized(&request, &http.token) {
        if foreign_origin(&request) {
            respond_text(&mut stream, 403, "origin is not loopback");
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
        ("POST", "/mcp") => mcp(&mut stream, http, request),
        ("GET", "/events") => {
            drop(watchdog);
            events(stream, http);
        }
        (_, "/health" | "/mcp" | "/events") => respond_text(&mut stream, 405, "method not allowed"),
        _ => respond_text(&mut stream, 404, "not found"),
    }
}

fn mcp(stream: &mut std::net::TcpStream, http: &Http, request: &Request) {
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
    };
    match super::mcp::handle(&binding, &message) {
        Some(frame) => respond_json(stream, 200, &frame),
        None => respond_text(stream, 202, ""),
    }
}

/// Stream invalidation events as server-sent events.
fn events(mut stream: std::net::TcpStream, http: &Http) {
    let Some((events, ready)) = http.coordinator.subscribe() else {
        respond_text(&mut stream, 503, "too many subscribers");
        return;
    };
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    let mut chunk = format!("{head}event: ready\ndata: {ready}\n\n");
    loop {
        // Each event write is bounded by its own watchdog.
        let written = super::wire::Watchdog::arm(&stream)
            .and_then(|_watchdog| super::wire::write_all(&mut stream, chunk.as_bytes()));
        if written.is_err() {
            return;
        }
        chunk = match events.recv_timeout(super::server::KEEPALIVE) {
            Ok(event) => format!("event: invalidate\ndata: {event}\n\n"),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => ": keepalive\n\n".to_owned(),
            // Dropped for falling behind: the client reconnects and re-reads.
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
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
        let (name, value) = line.split_once(':').ok_or_else(bad_request)?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let mut request = Request {
        method,
        path,
        headers,
        body: Vec::new(),
    };
    let already = received
        .get(head_end.saturating_add(4)..)
        .unwrap_or_default();
    request.body = read_body(stream, &request, already)?;
    Ok(request)
}

/// Read until the blank line ending the head; the index where it starts.
fn read_head(stream: &mut std::net::TcpStream, received: &mut Vec<u8>) -> Result<usize, Refusal> {
    loop {
        if let Some(end) = received.windows(4).position(|window| window == b"\r\n\r\n") {
            return Ok(end);
        }
        if received.len() > MAX_HEADER_BYTES {
            return Err(Refusal {
                status: 431,
                detail: "request head is too large",
            });
        }
        let mut chunk = [0_u8; 4096];
        let read = super::wire::read_some(stream, &mut chunk).map_err(|_| Refusal {
            status: 408,
            detail: "request deadline expired",
        })?;
        if read == 0 {
            return Err(bad_request());
        }
        received.extend_from_slice(&chunk[..read]);
    }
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
        if read == 0 {
            return Err(bad_request());
        }
        body.extend_from_slice(&chunk[..read]);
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
    let presented: [u8; 32] = sha2::Sha256::digest(token.trim().as_bytes()).into();
    presented
        .iter()
        .zip(expected)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

/// A browser origin other than loopback (DNS rebinding) is refused.
fn foreign_origin(request: &Request) -> bool {
    header(request, "origin").is_some_and(|origin| {
        let host = origin
            .strip_prefix("http://")
            .or_else(|| origin.strip_prefix("https://"))
            .unwrap_or(origin);
        let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
        !matches!(host, "127.0.0.1" | "localhost" | "[::1]")
    })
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
    respond(
        stream,
        Response {
            status,
            content_type: "application/json",
            extra: "",
            body: body.as_bytes(),
        },
    );
}

fn respond_text(stream: &mut std::net::TcpStream, status: u16, detail: &str) {
    let body = if detail.is_empty() {
        String::new()
    } else {
        format!("{detail}\n")
    };
    respond(
        stream,
        Response {
            status,
            content_type: "text/plain",
            extra: "",
            body: body.as_bytes(),
        },
    );
}

fn respond(stream: &mut std::net::TcpStream, response: Response<'_>) {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{}\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len(),
        response.extra,
    );
    let mut bytes = head.into_bytes();
    bytes.extend_from_slice(response.body);
    let written = super::wire::Watchdog::arm(stream)
        .and_then(|_watchdog| super::wire::write_all(stream, &bytes));
    if let Err(error) = written {
        eprintln!("mnemed: HTTP response: {error}");
    }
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
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        _ => "Service Unavailable",
    }
}
