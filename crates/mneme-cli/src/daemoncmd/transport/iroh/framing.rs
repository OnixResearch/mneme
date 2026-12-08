//! Bounded async HTTP/1.1 framing over Iroh QUIC bidirectional streams.
//!
//! Reuses `daemoncmd::transport::http`'s RFC 9110 header syntax, header limits
//! (`MAX_HEADER_BYTES`, `MAX_HEADERS`), `Content-Length` rules, and body cap
//! (`MAX_BODY_BYTES`). Request heads are read and validated BEFORE reading any
//! body, so the caller can gate peer and capability authorization before
//! allocating or reading body bytes.

use super::super::http;

/// Maximum response body size read by the client (4 MiB).
const MAX_RESPONSE_BODY_BYTES: usize = 4 * 1024 * 1024;

/// Chunk size for incremental stream reads.
const READ_CHUNK_BYTES: usize = 4096;

/// Parsed HTTP/1.1 request head plus any body bytes that arrived in the same
/// read as the head.
pub(super) struct ParsedHead {
    pub(super) method: String,
    pub(super) path: String,
    pub(super) headers: Vec<(String, String)>,
    already_body: Vec<u8>,
}

impl ParsedHead {
    /// Convert into an `http::Request` with an empty body for header helpers.
    pub(super) fn as_header_request(&self) -> http::Request {
        http::Request {
            method: self.method.clone(),
            path: self.path.clone(),
            headers: self.headers.clone(),
            body: Vec::new(),
        }
    }
}

/// Parsed HTTP/1.1 response returned to an Iroh QUIC client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HttpResponse {
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: Vec<u8>,
}

/// Read and parse one HTTP/1.1 request head from `recv` within `io_timeout`.
pub(super) async fn read_request_head(
    recv: &mut iroh::endpoint::RecvStream,
    io_timeout: std::time::Duration,
) -> Result<ParsedHead, http::Refusal> {
    let mut received = Vec::new();
    let head_end = tokio::time::timeout(io_timeout, read_head_bytes(recv, &mut received))
        .await
        .map_err(|_| http::Refusal {
            status: 408,
            detail: "request deadline expired",
        })??;
    let head_text = std::str::from_utf8(&received[..head_end]).map_err(|_| http::bad_request())?;
    let mut lines = head_text.split("\r\n");
    let (method, path) = http::request_line(lines.next().unwrap_or_default())?;
    let mut headers = Vec::new();
    for line in lines.filter(|line| !line.is_empty()) {
        if headers.len() >= http::MAX_HEADERS {
            return Err(http::Refusal {
                status: 431,
                detail: "too many headers",
            });
        }
        headers.push(http::header_field(line)?);
    }
    let already_body = received
        .get(head_end.saturating_add(http::HEAD_END.len())..)
        .unwrap_or_default()
        .to_vec();
    Ok(ParsedHead {
        method,
        path,
        headers,
        already_body,
    })
}

async fn read_head_bytes(
    recv: &mut iroh::endpoint::RecvStream,
    received: &mut Vec<u8>,
) -> Result<usize, http::Refusal> {
    let mut scanned: usize = 0;
    loop {
        if let Some(end) = http::head_end(received, scanned)? {
            return Ok(end);
        }
        scanned = received.len();
        let mut chunk = [0_u8; READ_CHUNK_BYTES];
        let count = recv
            .read(&mut chunk)
            .await
            .map_err(|_| http::bad_request())?;
        let Some(count) = count else {
            return Err(http::bad_request());
        };
        if count == 0 {
            return Err(http::bad_request());
        }
        received.extend_from_slice(&chunk[..count]);
    }
}

/// Read the declared request body for `head` within `max_body_bytes` and `io_timeout`.
pub(super) async fn read_request_body(
    recv: &mut iroh::endpoint::RecvStream,
    head: &ParsedHead,
    max_body_bytes: usize,
    io_timeout: std::time::Duration,
) -> Result<Vec<u8>, http::Refusal> {
    let header_view = head.as_header_request();
    if http::header(&header_view, "transfer-encoding").is_some() {
        return Err(http::Refusal {
            status: 501,
            detail: "chunked request bodies are not supported",
        });
    }
    let length_bytes = http::content_length(&header_view)?;
    if length_bytes > max_body_bytes {
        return Err(http::Refusal {
            status: 413,
            detail: "request body is too large",
        });
    }
    let mut body = head
        .already_body
        .get(..length_bytes.min(head.already_body.len()))
        .unwrap_or_default()
        .to_vec();
    if body.len() < length_bytes {
        tokio::time::timeout(
            io_timeout,
            read_exact_remaining(recv, &mut body, length_bytes),
        )
        .await
        .map_err(|_| http::Refusal {
            status: 408,
            detail: "request deadline expired",
        })??;
    }
    debug_assert_eq!(body.len(), length_bytes);
    Ok(body)
}

async fn read_exact_remaining(
    recv: &mut iroh::endpoint::RecvStream,
    body: &mut Vec<u8>,
    target_len: usize,
) -> Result<(), http::Refusal> {
    while body.len() < target_len {
        let remaining = target_len.saturating_sub(body.len());
        let mut chunk = vec![0_u8; remaining.min(64 * 1024)];
        let count = recv
            .read(&mut chunk)
            .await
            .map_err(|_| http::bad_request())?;
        let Some(count) = count else {
            return Err(http::bad_request());
        };
        if count == 0 {
            return Err(http::bad_request());
        }
        body.extend_from_slice(&chunk[..count]);
    }
    Ok(())
}

/// Write one complete HTTP/1.1 response and finish the QUIC send stream.
pub(super) async fn write_response(
    send: &mut iroh::endpoint::SendStream,
    status: u16,
    content_type: &str,
    body: &[u8],
    io_timeout: std::time::Duration,
) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        http::reason(status),
        content_type,
        body.len(),
    );
    tokio::time::timeout(io_timeout, async {
        send.write_all(head.as_bytes())
            .await
            .map_err(|error| format!("write response head: {error}"))?;
        if !body.is_empty() {
            send.write_all(body)
                .await
                .map_err(|error| format!("write response body: {error}"))?;
        }
        send.finish()
            .map_err(|error| format!("finish response stream: {error}"))?;
        send.stopped()
            .await
            .map_err(|error| format!("await response delivery: {error}"))?;
        Ok::<(), String>(())
    })
    .await
    .map_err(|_| "response write deadline expired".to_owned())?
}

/// Write one plain-text HTTP/1.1 response.
pub(super) async fn write_text(
    send: &mut iroh::endpoint::SendStream,
    status: u16,
    detail: &str,
    io_timeout: std::time::Duration,
) -> Result<(), String> {
    let body = if detail.is_empty() {
        String::new()
    } else {
        format!("{detail}\n")
    };
    write_response(send, status, "text/plain", body.as_bytes(), io_timeout).await
}

/// Write one JSON HTTP/1.1 response.
pub(super) async fn write_json(
    send: &mut iroh::endpoint::SendStream,
    status: u16,
    value: &serde_json::Value,
    io_timeout: std::time::Duration,
) -> Result<(), String> {
    let body = value.to_string();
    write_response(
        send,
        status,
        "application/json",
        body.as_bytes(),
        io_timeout,
    )
    .await
}

/// Write one HTTP/1.1 request over a client QUIC stream and finish the write half.
pub(super) async fn write_client_request(
    send: &mut iroh::endpoint::SendStream,
    method: &str,
    path: &str,
    capability: Option<&str>,
    body: Option<&[u8]>,
    io_timeout: std::time::Duration,
) -> Result<(), super::super::DaemonError> {
    let mut head =
        format!("{method} {path} HTTP/1.1\r\nHost: mnemed.iroh\r\nConnection: close\r\n");
    if let Some(token) = capability {
        head.push_str("X-Mneme-Capability: ");
        head.push_str(token);
        head.push_str("\r\n");
    }
    if let Some(payload) = body {
        head.push_str("Content-Type: application/json\r\n");
        head.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    head.push_str("\r\n");

    tokio::time::timeout(io_timeout, async {
        send.write_all(head.as_bytes()).await.map_err(|error| {
            super::super::DaemonError::new(format!("write Iroh HTTP request head: {error}"))
        })?;
        if let Some(payload) = body
            && !payload.is_empty()
        {
            send.write_all(payload).await.map_err(|error| {
                super::super::DaemonError::new(format!("write Iroh HTTP request body: {error}"))
            })?;
        }
        send.finish().map_err(|error| {
            super::super::DaemonError::new(format!("finish Iroh HTTP request: {error}"))
        })?;
        Ok::<(), super::super::DaemonError>(())
    })
    .await
    .map_err(|_| super::super::DaemonError::new("Iroh HTTP request write timed out"))?
}

/// Read one bounded HTTP/1.1 response from a client QUIC stream.
pub(super) async fn read_client_response(
    recv: &mut iroh::endpoint::RecvStream,
    io_timeout: std::time::Duration,
) -> Result<HttpResponse, super::super::DaemonError> {
    tokio::time::timeout(io_timeout, read_client_response_inner(recv))
        .await
        .map_err(|_| super::super::DaemonError::new("Iroh HTTP response timed out"))?
}

async fn read_client_response_inner(
    recv: &mut iroh::endpoint::RecvStream,
) -> Result<HttpResponse, super::super::DaemonError> {
    let mut received = Vec::new();
    let head_end = read_head_bytes(recv, &mut received)
        .await
        .map_err(|refusal| {
            super::super::DaemonError::new(format!("malformed HTTP response: {}", refusal.detail))
        })?;
    let head_text = std::str::from_utf8(&received[..head_end])
        .map_err(|_| super::super::DaemonError::new("HTTP response head is not UTF-8"))?;
    let mut lines = head_text.split("\r\n");
    let status = parse_status_line(lines.next().unwrap_or_default())?;
    let mut headers = Vec::new();
    for line in lines.filter(|line| !line.is_empty()) {
        if headers.len() >= http::MAX_HEADERS {
            return Err(super::super::DaemonError::new(
                "HTTP response carries too many headers",
            ));
        }
        let pair = http::header_field(line).map_err(|_| {
            super::super::DaemonError::new("HTTP response carries a malformed header")
        })?;
        headers.push(pair);
    }
    let declared_len = response_content_length(&headers)?;
    let already = received
        .get(head_end.saturating_add(http::HEAD_END.len())..)
        .unwrap_or_default();
    let mut body = already.to_vec();
    if let Some(expected) = declared_len {
        if expected > MAX_RESPONSE_BODY_BYTES {
            return Err(super::super::DaemonError::new(
                "HTTP response body exceeds client limit",
            ));
        }
        body.truncate(expected);
        if body.len() < expected {
            read_exact_remaining(recv, &mut body, expected)
                .await
                .map_err(|_| {
                    super::super::DaemonError::new("HTTP response body ended prematurely")
                })?;
        }
    } else {
        while body.len() <= MAX_RESPONSE_BODY_BYTES {
            let mut chunk = [0_u8; READ_CHUNK_BYTES];
            let Some(count) = recv.read(&mut chunk).await.map_err(|error| {
                super::super::DaemonError::new(format!("read HTTP response body: {error}"))
            })?
            else {
                break;
            };
            if count == 0 {
                break;
            }
            if body.len().saturating_add(count) > MAX_RESPONSE_BODY_BYTES {
                return Err(super::super::DaemonError::new(
                    "HTTP response body exceeds client limit",
                ));
            }
            body.extend_from_slice(&chunk[..count]);
        }
    }
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

fn parse_status_line(line: &str) -> Result<u16, super::super::DaemonError> {
    let mut parts = line.splitn(3, ' ');
    let version = parts.next().unwrap_or_default();
    let code = parts.next().unwrap_or_default();
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return Err(super::super::DaemonError::new(
            "HTTP response has unsupported version",
        ));
    }
    code.parse::<u16>()
        .map_err(|_| super::super::DaemonError::new("HTTP response has invalid status code"))
}

fn response_content_length(
    headers: &[(String, String)],
) -> Result<Option<usize>, super::super::DaemonError> {
    let mut found = headers
        .iter()
        .filter(|(name, _)| name == "content-length")
        .map(|(_, value)| value.as_str());
    match (found.next(), found.next()) {
        (None, _) => Ok(None),
        (Some(value), None) => value
            .parse::<usize>()
            .map(Some)
            .map_err(|_| super::super::DaemonError::new("invalid Content-Length in response")),
        (Some(_), Some(_)) => Err(super::super::DaemonError::new(
            "duplicate Content-Length in response",
        )),
    }
}
